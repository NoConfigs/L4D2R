//! Retail bullet penetration (server.dll).
//!
//! CTerrorPlayer::FireBullet (103c7470) gives every bullet the weapon's
//! PenetrationNumLayers, PenetrationPower, PenetrationMaxDistance and
//! CharacterPenetrationMaxDistance (weapon info 0xc48..0xc54, parsed at
//! 103f2fb0). The trace loop (103c6bf0) walks the hits along the ray in
//! order, and the per-hit handler (103c4b50) decides for each one:
//! - Every hit takes the bullet's damage (distance falloff only: the
//!   material damage modifier is computed but never used).
//! - A Tank (zombie class 8) stops the bullet.
//! - Beyond PenetrationMaxDistance (when non-zero) the bullet stops.
//! - A character within CharacterPenetrationMaxDistance (when non-zero) is
//!   passed through without using a layer: shotgun pellets within 300
//!   units, sniper rounds within 8192.
//! - Otherwise each hit uses a layer, and on the last layer the bullet
//!   stops. BSP exits use 12, 24 and 36 unit probes. Entity exits clip
//!   the reverse ray to that owner and require less than 24 units
//!   except for windows. Ordinary thickness is limited to
//!   PenetrationPower x the entry material's modifier (1024b680), doubled
//!   when both faces are the same wood or metal.
//! - The loop also ends once the exit point is past the weapon's range.
//! Characters are thinner than any PenetrationPower in the shipped
//! scripts (30 or 50), so a body never stops a bullet by its thickness.
use bevy::prelude::*;
use std::sync::RwLock;

use crate::collision::UNIT;

/// A weapon's penetration values, distances in rewrite units.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Penetration {
    pub explosive: bool,
    pub layers: u32,
    pub power: f32,
    pub max_distance: f32,
    pub character_distance: f32,
}
impl Penetration {
    /// From the weapon script keys (Source units).
    pub fn from_script(number: impl Fn(&str, f32) -> f32) -> Self {
        Self {
            explosive: false,
            layers: number("PenetrationNumLayers", 1.).max(0.) as u32,
            power: number("PenetrationPower", 0.).max(0.) * UNIT,
            max_distance: number("PenetrationMaxDistance", 0.).max(0.) * UNIT,
            character_distance: number("CharacterPenetrationMaxDistance", 0.).max(0.) * UNIT,
        }
    }
}

/// Penetration modifier of a game material (server 1024b680).
pub fn modifier(material: u8) -> f32 {
    match material {
        b'C' | b'P' => 0.4,
        b'D' | b'M' | b'V' => 0.5,
        b'T' => 0.65,
        _ => 1.,
    }
}

/// A world surface on the bullet's path.
#[derive(Clone, Copy, Debug)]
pub struct Wall {
    pub owner: Option<usize>,
    /// Both faces must have CONTENTS_WINDOW and glass material.
    pub window: bool,
    pub mark_entry: bool,
    pub mark_exit: bool,
    /// Distance from the muzzle to the entry face.
    pub entry: f32,
    pub normal: Vec3,
    /// Distance from the muzzle to the exit face, if found.
    pub exit: Option<f32>,
    pub material: u8,
    pub exit_material: u8,
}

/// A character the ray touches.
#[derive(Clone, Copy, Debug)]
pub struct Target<T> {
    pub distance: f32,
    /// Zombie class 8: the bullet stops here.
    pub tank: bool,
    /// Armour that absorbs the hit (riot infected from the front).
    pub absorbs: bool,
    pub value: Character<T>,
}

#[derive(Clone, Copy, Debug)]
pub enum Character<T> {
    Infected(T),
    Survivor { index: usize, shooter_incap: bool, group: i32 },
}

/// What one bullet hit.
#[derive(Debug)]
pub struct Path<T> {
    /// Index into this shot's survivor snapshot and distance from muzzle.
    /// Squad snapshot index, trace distance and survivor hitgroup.
    pub friendly: Option<(usize, f32, i32)>,
    /// Map contacts in travel order, including the stopping face.
    pub contacts: Vec<(usize, f32)>,
    /// Characters hit, nearest first, with their distances.
    pub hits: Vec<(f32, T)>,
    /// Wall faces the bullet struck or left: (distance, normal, game
    /// material).
    pub marks: Vec<(f32, Vec3, u8)>,
    /// Where the bullet stopped.
    pub end: f32,
}

const STEP: f32 = 12.;
const PROBE: f32 = 24.;

/// Walks one bullet: `targets` are every character on the ray (any order);
/// `wall(from)` finds the next world surface past distance `from`.
pub fn walk<T>(
    pen: Penetration,
    range: f32,
    mut targets: Vec<Target<T>>,
    mut wall: impl FnMut(f32) -> Option<Wall>,
) -> Path<T> {
    targets.retain(|t| t.distance <= range);
    targets.sort_by(|a, b| a.distance.total_cmp(&b.distance));
    let mut targets = targets.into_iter().peekable();
    let mut layers = pen.layers.max(1);
    let mut from = 0.;
    let mut path = Path { friendly: None, contacts: Vec::new(), hits: Vec::new(), marks: Vec::new(), end: range };
    let mut hit_character = false;
    let mut through_wall = false;
    // Retail stops the multi-trace after 16 traces.
    for _ in 0..15 {
        let next = wall(from).filter(|w| w.entry < range);
        let limit = next.map_or(range, |w| w.entry);
        while let Some(t) = targets.next_if(|t| t.distance < limit) {
            let d = t.distance;
            let (tank, absorbs) = (t.tank, t.absorbs);
            match t.value {
                Character::Infected(value) => path.hits.push((d, value)),
                Character::Survivor { index, shooter_incap, group } => {
                    // TraceBulletSegment checks both gates before the
                    // incapacitated-shooter exception. A free character
                    // pass still sets m_bHasHitAnyCombatCharacter.
                    if through_wall || hit_character {
                        path.end = d;
                        return path;
                    }
                    if shooter_incap {
                        hit_character = true;
                        continue;
                    }
                    path.friendly = Some((index, d, group));
                }
            }
            hit_character = true;
            if pen.explosive || tank || absorbs || (pen.max_distance > 0. && d > pen.max_distance) {
                path.end = d;
                return path;
            }
            if pen.character_distance > 0. && d <= pen.character_distance {
                continue;
            }
            // A body is thinner than any shipped PenetrationPower, but
            // upgraded rounds have none (103c7470) and stop in it.
            if layers <= 1 || pen.power <= 0. {
                path.end = d;
                return path;
            }
            layers -= 1;
        }
        let Some(w) = next else {
            return path;
        };
        if let Some(id) = w.owner {
            path.contacts.push((id, w.entry));
        }
        if w.mark_entry {
            path.marks.push((w.entry, w.normal, w.material));
        }
        path.end = w.entry;
        if pen.explosive || (layers <= 1 && !w.window) || (pen.max_distance > 0. && w.entry > pen.max_distance) {
            return path;
        }
        let Some(exit) = w.exit else {
            return path;
        };
        let mut allowed = pen.power * modifier(w.material);
        if w.material == w.exit_material && matches!(w.material, b'W' | b'M') {
            allowed *= 2.;
        }
        if (!w.window && exit - w.entry > allowed) || exit >= range {
            return path;
        }
        if !w.window {
            layers -= 1;
            through_wall = true;
        }
        if !w.window && w.mark_exit {
            path.marks.push((exit, -w.normal, w.exit_material));
        }
        // Skip any characters inside the wall.
        while targets.next_if(|t| t.distance < exit).is_some() {}
        from = exit + 0.01 * UNIT;
        path.end = range;
    }
    path
}

/// The next world surface on a ray, using the native shot tracer.
pub fn world_wall(
    collision: &crate::collision::Collision,
    origin: Vec3,
    ray: Vec3,
    range: f32,
) -> impl FnMut(f32) -> Option<Wall> + '_ {
    move |from| {
        let start = origin + ray * from;
        let end = origin + ray * range;
        let (t, face) = collision.trace_with_surface(start, end, Vec3::ZERO);
        let owner = face.owner;
        let surface = face.texture;
        if t.fraction >= 1. {
            return None;
        }
        let entry = from + t.fraction * (range - from);
        let hit = origin + ray * entry;
        let (material, mark_entry) = impact_surface(surface);
        if surface.is_some_and(|(_, flags)| flags & 0x6 != 0) {
            return Some(Wall { owner, window: false, entry, normal: t.normal, exit: None, material, exit_material: 0, mark_entry: false, mark_exit: false });
        }
        let mut exit = None;
        let (mut exit_material, mut mark_exit) = (0, true);
        let glass = |bits: u32, mat| bits & l4d2r_game_core::trace::CONTENTS_WINDOW != 0 && mat == b'Y';
        let mut window = glass(face.contents, material);
        if owner.is_some() {
            if let Some((fraction, back_surface, back_contents)) = collision.shot_exit(owner, end, hit) {
                let thickness = (range - entry) * (1. - fraction);
                if window || thickness < PROBE * UNIT {
                    exit = Some(entry + thickness);
                }
                (exit_material, mark_exit) = impact_surface(back_surface);
                window &= glass(back_contents, exit_material);
            }
        } else {
            // TraceToExit tests distance <= 24 *before* advancing by 12.
            // Unowned static shapes still use the scene trace fallback.
            let mut step = 0.;
            while step <= PROBE {
                step += STEP;
                let probe = hit + ray * step * UNIT;
                let reverse = if face.world_brush {
                    collision.shot_exit(None, probe, hit)
                } else {
                    if step > PROBE { break; }
                    let (back, other) = collision.trace_with_surface(probe, hit, Vec3::ZERO);
                    (!back.start_solid && back.fraction < 1.).then_some((back.fraction, other.texture, other.contents))
                };
                if let Some((fraction, back_surface, back_contents)) = reverse {
                    exit = Some(entry + step * UNIT * (1. - fraction));
                    (exit_material, mark_exit) = impact_surface(back_surface);
                    window &= glass(back_contents, exit_material);
                    break;
                }
            }
        }
        Some(Wall { owner, window, entry, normal: t.normal, exit, material, exit_material, mark_entry, mark_exit })
    }
}

// Sky ceilings, NODRAW and NODECALS still stop the trace; they do not
// receive the floating concrete fallback from the visible impact system.
fn receives_decal(flags: i32) -> bool {
    flags & (0x2 | 0x4 | 0x80 | 0x2000) == 0
}

fn impact_surface(surface: Option<(usize, i32)>) -> (u8, bool) {
    surface.map_or((0, true), |(id, flags)| (world_material(id), receives_decal(flags)))
}

/// Game material (surfaceproperties "gamematerial") of each surface name.
pub fn game_materials(assets: &mut crate::source_assets::SourceAssets, names: &[String]) -> Vec<u8> {
    let Ok(registry) = crate::ivp_surface_registry::Registry::load(assets) else {
        return vec![0; names.len()];
    };
    names
        .iter()
        .map(|name| {
            registry
                .get(name)
                .or_else(|| registry.get("default"))
                .map_or(0, |r| (r.words[19] & 0xff) as u8)
        })
        .collect()
}

static WORLD: RwLock<Vec<u8>> = RwLock::new(Vec::new());

/// Records the game material of each BSP texinfo for the loaded map.
pub fn set_world_materials(materials: Vec<u8>) {
    if let Ok(mut world) = WORLD.write() {
        *world = materials;
    }
}

pub(crate) fn world_material(texinfo: usize) -> u8 {
    WORLD.read().ok().and_then(|w| w.get(texinfo).copied()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rifle() -> Penetration {
        Penetration { explosive: false, layers: 2, power: 50. * UNIT, max_distance: 0., character_distance: 0. }
    }
    fn target(d: f32, id: u32) -> Target<u32> {
        Target { distance: d * UNIT, tank: false, absorbs: false, value: Character::Infected(id) }
    }
    fn no_wall(_: f32) -> Option<Wall> {
        None
    }
    fn ids(p: &Path<u32>) -> Vec<u32> {
        p.hits.iter().map(|h| h.1).collect()
    }
    fn teammate(d: f32, index: usize, shooter_incap: bool) -> Target<u32> {
        Target { distance: d * UNIT, tank: false, absorbs: false,
            value: Character::Survivor { index, shooter_incap, group: 2 } }
    }

    #[test]
    fn friendly_fire_is_ordered_with_characters_and_spends_layers() {
        let range = 500. * UNIT;
        let hit = walk(rifle(), range, vec![target(300., 3), teammate(100., 4, false),
            target(200., 2)], no_wall);
        assert_eq!(hit.friendly, Some((4, 100. * UNIT, 2)));
        assert_eq!(ids(&hit), [2]);
        assert_eq!(hit.end, 200. * UNIT);
        let free = Penetration { character_distance: range, ..rifle() };
        let protected = walk(free, range, vec![target(100., 1), teammate(200., 4, false),
            target(300., 3)], no_wall);
        assert_eq!(protected.friendly, None);
        assert_eq!(ids(&protected), [1]);
        assert_eq!(protected.end, 200. * UNIT);
        let second = walk(free, range, vec![teammate(200., 3, false), teammate(100., 4, false)], no_wall);
        assert_eq!(second.friendly, Some((4, 100. * UNIT, 2)));
        assert_eq!(second.end, 200. * UNIT);
        let incap = walk(rifle(), range, vec![teammate(100., 3, true), target(200., 2), target(300., 1)], no_wall);
        assert_eq!(incap.friendly, None);
        assert_eq!(ids(&incap), [2, 1]);
    }

    #[test]
    fn friendly_fire_stops_after_a_wall_but_free_window_passage_is_preserved() {
        let shot = |window| walk(rifle(), 500. * UNIT, vec![teammate(100., 4, false), target(200., 1)],
            |from| (from < 50. * UNIT).then_some(Wall { owner: Some(5), window,
                entry: 50. * UNIT, exit: Some(52. * UNIT), normal: Vec3::NEG_X,
                material: b'Y', exit_material: b'Y', mark_entry: false, mark_exit: false }));
        let wall = shot(false);
        assert_eq!(wall.contacts, [(5, 50. * UNIT)]);
        assert!(wall.friendly.is_none() && wall.hits.is_empty());
        assert_eq!(wall.end, 100. * UNIT);
        let glass = shot(true);
        assert_eq!(glass.friendly, Some((4, 100. * UNIT, 2)));
        assert_eq!(ids(&glass), [1]);
    }

    #[test]
    fn rifle_passes_one_common_and_stops_in_the_second() {
        let p = walk(rifle(), 3000. * UNIT, vec![target(300., 3), target(100., 1), target(200., 2)], no_wall);
        assert_eq!(ids(&p), vec![1, 2]);
        assert!((p.end - 200. * UNIT).abs() < 1e-4);
    }

    #[test]
    fn sniper_passes_every_common_but_stops_at_a_tank() {
        let pen = Penetration { character_distance: 8192. * UNIT, ..rifle() };
        let mut t = vec![target(100., 1), target(200., 2), target(300., 3), target(400., 4)];
        let p = walk(pen, 8192. * UNIT, t.clone(), no_wall);
        assert_eq!(ids(&p), vec![1, 2, 3, 4]);
        t[1].tank = true;
        assert_eq!(ids(&walk(pen, 8192. * UNIT, t, no_wall)), vec![1, 2]);
    }

    #[test]
    fn shotgun_pellets_pass_commons_only_up_close() {
        let pen = Penetration { explosive: false, layers: 2, power: 30. * UNIT, max_distance: 500. * UNIT, character_distance: 300. * UNIT };
        let near = walk(pen, 3000. * UNIT, vec![target(50., 1), target(100., 2), target(150., 3)], no_wall);
        assert_eq!(ids(&near), vec![1, 2, 3]);
        let far = walk(pen, 3000. * UNIT, vec![target(600., 1), target(650., 2)], no_wall);
        assert_eq!(ids(&far), vec![1]);
        let middle = walk(pen, 3000. * UNIT, vec![target(350., 1), target(400., 2), target(450., 3)], no_wall);
        assert_eq!(ids(&middle), vec![1, 2]);
    }

    #[test]
    fn world_exit_probes_thirty_six_inches_without_swallowing_the_adjacent_owner() {
        use l4d2_formats::bsp::{Brush, BrushSide, Bsp, Leaf, Model, Plane};
        use l4d2r_game_core::trace::{Collider, ColliderShape, CONTENTS_SOLID, Tracer};
        use l4d2r_math::Vec3 as V;
        use std::sync::{Arc, Mutex};
        let mut bytes = vec![0; 1036];
        bytes[..4].copy_from_slice(b"VBSP");
        bytes[4..8].copy_from_slice(&21u32.to_le_bytes());
        let mut bsp = Bsp::parse(bytes).unwrap();
        bsp.models.push(Model {
            mins: V::splat(-100.), maxs: V::splat(100.), origin: V::ZERO,
            head_node: -1, first_face: 0, num_faces: 0,
        });
        bsp.leafs.push(Leaf {
            mins: [-100; 3], maxs: [100; 3], contents: 1, cluster: 0,
            first_leaf_brush: 0, num_leaf_brushes: 1, first_leaf_face: 0, num_leaf_faces: 0,
        });
        bsp.leaf_brushes.push(0);
        bsp.brushes.push(Brush { first_side: 0, num_sides: 6, contents: 1 });
        for (normal, dist) in [(V::NEG_X, -10.), (V::X, 40.), (V::Y, 5.),
            (V::NEG_Y, 5.), (V::Z, 5.), (V::NEG_Z, 5.)] {
            bsp.brush_sides.push(BrushSide { plane: bsp.planes.len() as u16, texinfo: -1, dispinfo: -1, bevel: 0 });
            bsp.planes.push(Plane { normal, dist, ty: 3 });
        }
        let tracer = Tracer::new(Arc::new(bsp));
        // The 36-inch probe lands inside the prop. World-only tracing
        // must find the BSP exit anyway. The 30-inch prop cannot be passed.
        tracer.set_owned_colliders(vec![(7, Collider { active: true, shape: ColliderShape::Box {
            mins: V::new(42., -5., -5.), maxs: V::new(72., 5., 5.), contents: CONTENTS_SOLID,
        }})]);
        let c = crate::collision::Collision::test_native(Arc::new(Mutex::new(tracer)));
        let range = 100. * UNIT;
        let pen = Penetration { layers: 3, ..rifle() };
        let path = walk(pen, range, vec![target(90., 3)], world_wall(&c, Vec3::ZERO, Vec3::X, range));
        assert_eq!(path.contacts, [(7, path.end)]);
        assert!((path.end / UNIT - 41.96875).abs() < 0.0001);
        assert!(path.hits.is_empty());
    }
    #[test]
    fn glass_preserves_the_final_layer_but_explosive_rounds_stop_at_first_contact() {
        let pane = |from: f32| (from < 100. * UNIT).then_some(Wall {
            owner: Some(9), window: true, entry: 100. * UNIT, exit: Some(101. * UNIT),
            normal: Vec3::NEG_X, material: b'Y', exit_material: b'Y', mark_entry: false, mark_exit: false,
        });
        let pen = Penetration { layers: 1, power: 0., character_distance: 300. * UNIT, ..rifle() };
        let shot = |explosive, targets| walk(Penetration { explosive, ..pen }, 500. * UNIT, targets, pane);
        let through = shot(false, vec![target(200., 4)]);
        assert_eq!(through.contacts, vec![(9, 100. * UNIT)]);
        assert_eq!(ids(&through), [4]);
        let blocked = shot(true, vec![target(200., 4)]);
        assert!(blocked.hits.is_empty());
        assert_eq!(blocked.end, 100. * UNIT);
        let close = shot(true, vec![target(50., 3)]);
        assert_eq!(ids(&close), [3]);
        assert!(close.contacts.is_empty());
    }
    #[test]
    fn sky_keeps_blocking_shots_without_leaving_an_impact_mark() {
        assert!(!receives_decal(0x2));
        assert!(!receives_decal(0x4));
        assert!(!receives_decal(0x80));
        assert!(!receives_decal(0x2000));
        assert!(receives_decal(0x800));
        let path = walk(rifle(), 500. * UNIT, vec![target(200., 1)], |_| Some(Wall {
            owner: None, window: false,
            entry: 100. * UNIT, normal: Vec3::NEG_Y, material: b'C', exit: None,
            exit_material: 0, mark_entry: receives_decal(0x4), mark_exit: false,
        }));
        assert!(path.hits.is_empty() && path.marks.is_empty());
        assert_eq!(path.end, 100. * UNIT);
    }

    #[test]
    fn walls_pass_by_thickness_and_material() {
        let wall = |thick: f32, material: u8| {
            move |from: f32| {
                (from < 100. * UNIT).then_some(Wall {
                    owner: None, window: false,
                    mark_entry: true, mark_exit: true,
                    entry: 100. * UNIT,
                    normal: Vec3::X,
                    exit: Some((100. + thick) * UNIT),
                    material,
                    exit_material: material,
                })
            }
        };
        let behind = || vec![target(200., 7)];
        // 16-unit concrete: 50 x 0.4 = 20.
        assert_eq!(ids(&walk(rifle(), 3000. * UNIT, behind(), wall(16., b'C'))), vec![7]);
        assert!(walk(rifle(), 3000. * UNIT, behind(), wall(22., b'C')).hits.is_empty());
        // Wood both sides doubles: 50 x 1 x 2.
        assert_eq!(ids(&walk(rifle(), 3000. * UNIT, behind(), wall(24., b'W'))), vec![7]);
        // A pistol (30) through 16-unit concrete (12) does not.
        let pistol = Penetration { power: 30. * UNIT, ..rifle() };
        assert!(walk(pistol, 2500. * UNIT, behind(), wall(16., b'C')).hits.is_empty());
        // No far side within 24 units: blocked.
        let thick = |from: f32| {
            (from < 100. * UNIT).then_some(Wall { owner: None, window: false, mark_entry: true, mark_exit: true, entry: 100. * UNIT, normal: Vec3::X, exit: None, material: b'W', exit_material: 0 })
        };
        assert!(walk(rifle(), 3000. * UNIT, behind(), thick).hits.is_empty());
    }

    #[test]
    fn a_common_then_a_wall_uses_both_layers() {
        let wall = |from: f32| {
            (from < 150. * UNIT).then_some(Wall { owner: None, window: false, mark_entry: true, mark_exit: true, entry: 150. * UNIT, normal: Vec3::X, exit: Some(152. * UNIT), material: b'W', exit_material: b'W' })
        };
        let p = walk(rifle(), 3000. * UNIT, vec![target(100., 1), target(200., 2)], wall);
        assert_eq!(ids(&p), vec![1]);
        assert!((p.end - 150. * UNIT).abs() < 1e-4);
    }

    #[test]
    fn modifiers_match_server() {
        assert_eq!(modifier(b'C'), 0.4);
        assert_eq!(modifier(b'D'), 0.5);
        assert_eq!(modifier(b'M'), 0.5);
        assert_eq!(modifier(b'P'), 0.4);
        assert_eq!(modifier(b'T'), 0.65);
        assert_eq!(modifier(b'V'), 0.5);
        assert_eq!(modifier(b'W'), 1.);
        assert_eq!(modifier(b'F'), 1.);
    }

    #[test]
    fn retail_scripts_and_surfaces_load() {
        let root = std::path::Path::new(r"C:\Program Files (x86)\Steam\steamapps\common\Left 4 Dead 2");
        assert!(root.exists(), "missing installed weapon and surface fixtures at {}", root.display());
        let mut assets = crate::source_assets::SourceAssets::new(root, vec![]).unwrap();
        let p = |assets: &mut _, class| crate::game_state::Weapon::load(assets, class).unwrap().penetration;
        assert_eq!(p(&mut assets, "weapon_rifle"), Penetration { explosive: false, layers: 2, power: 50. * UNIT, max_distance: 0., character_distance: 0. });
        assert_eq!(p(&mut assets, "weapon_pumpshotgun"), Penetration { explosive: false, layers: 2, power: 30. * UNIT, max_distance: 500. * UNIT, character_distance: 300. * UNIT });
        assert_eq!(p(&mut assets, "weapon_sniper_military").character_distance, 8192. * UNIT);
        let names = ["concrete", "wood", "metal", "tile", "dirt", "flesh", "plaster", "metalvent"].map(String::from);
        let m = game_materials(&mut assets, &names);
        assert_eq!(&m[..6], b"CWMTDF");
        eprintln!("plaster {} metalvent {}", m[6] as char, m[7] as char);
    }
}
