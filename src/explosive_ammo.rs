//! TraceBulletSegment's explosive upgrade and the default RadiusDamage pass.
//! Positions are in metres. Radius, falloff and force stay in Source units.
use bevy::prelude::*;
use crate::collision::{Collision, UNIT, EYE, HEIGHT, RADIUS, COMMON_HEIGHT, COMMON_RADIUS};
use crate::game::Enemy;
use crate::game::mind::{Mind, Posture, State};
use crate::game_state::{Match, Squad, Weapon};
use crate::campaign_settings::Difficulty;
use crate::game_ui::kill_feed::Killer;
use crate::l4d2r_cinematic::MapLogic;
use crate::studio_hitboxes::{CommonHit, OneShot, Victim};
use crate::upgrades::Kind::Explosive;
use l4d2r_game_core::trace::CONTENTS_WATER;

// Only volume contents may contribute liquid outside the BSP world.
// A movable model in the collision scene is not itself a water volume.
const LIQUID: u32 = CONTENTS_WATER | 0x10;
fn source(p: Vec3) -> [f32; 3] {
    (Vec3::new(p.x, -p.z, p.y) / UNIT).to_array()
}

struct Blast {
    center: Vec3,
    damage: f32,
    radius: f32,
    slope: f32,
    submerged: bool,
}

struct Hit {
    damage: f32,
    point: Vec3,
    direction: Vec3,
    traced: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Subject {
    Player,
    Bot(usize),
    Remote(usize),
    Infected(Entity),
    Map(usize),
}

/// Snapshot movement hulls before any splash damage can change posture
/// or kill a blocker. The inflictor is omitted from the blocker list.
#[derive(Clone, Copy)]
pub(crate) struct Hull {
    who: Subject,
    lo: Vec3,
    hi: Vec3,
    spot: Vec3,
    water: [Vec3; 3],
}

impl Hull {
    fn player(who: Subject, feet: Vec3, height: f32, eye: Vec3, incap: bool) -> Self {
        let waist = if incap { eye } else { feet + Vec3::Y * (height * 0.5) };
        Self {
            who, lo: feet - Vec3::new(RADIUS, 0., RADIUS),
            hi: feet + Vec3::new(RADIUS, height, RADIUS), spot: eye,
            water: [feet + Vec3::Y * UNIT, waist, eye],
        }
    }

    fn infected(id: Entity, feet: Vec3, player: bool, mind: Option<&Mind>, eyes: Option<Vec3>) -> Self {
        let who = Subject::Infected(id);
        if player { return Self::player(who, feet, HEIGHT, feet + Vec3::Y * EYE, false); }
        // ZombieBotBody keeps the previous actual posture until the
        // transition animation finishes, including the rise to standing.
        let posture = mind.filter(|m| matches!(m.state, State::Wander { .. } | State::Rising { .. }))
            .map(|m| m.posture);
        let height = match posture {
            Some(Posture::Sit) => 32. * UNIT,
            Some(Posture::Lie) => 16. * UNIT,
            _ => COMMON_HEIGHT,
        };
        let spot = feet + Vec3::Y * (height * 0.5);
        let eye_y = eyes.map_or(feet.y, |p| p.y);
        Self {
            who, lo: feet - Vec3::new(COMMON_RADIUS, 0., COMMON_RADIUS),
            hi: feet + Vec3::new(COMMON_RADIUS, height, COMMON_RADIUS), spot,
            water: [feet, spot, Vec3::new(feet.x, eye_y, feet.z)],
        }
    }

    fn map(id: usize, lo: Vec3, hi: Vec3, origin: Vec3) -> Self {
        let spot = (lo + hi) * 0.5;
        Self { who: Subject::Map(id), lo, hi, spot,
            water: [Vec3::new(spot.x, lo.y, spot.z), spot, Vec3::new(spot.x, origin.y, spot.z)] }
    }

    fn water_allows(&self, submerged: bool, mut wet: impl FnMut(Vec3) -> bool) -> bool {
        let [feet, waist, eyes] = self.water;
        if !wet(feet) { return !submerged; }
        submerged || !wet(waist) || !wet(eyes)
    }
}

pub(crate) fn infected_hulls<'a, F: bevy::ecs::query::QueryFilter>(
    enemies: &Query<(Entity, &mut Transform, &mut Enemy), F>,
    mind: impl Fn(Entity) -> Option<&'a Mind>,
    animation: Option<&crate::l4d2r_animation::AnimationLibrary>,
    playback: Option<&crate::l4d2r_animation::PlaybackState>,
) -> Vec<Hull> {
    enemies.iter().filter(|(_, _, e)| e.health > 0.).map(|(id, t, e)| {
        let player = Victim::of(&e.model).player();
        let eyes = animation.filter(|_| !player)
            .and_then(|a| a.attachment_position(&e.model, id, t, playback, "forward"));
        Hull::infected(id, t.translation, player, mind(id), eyes)
    }).collect()
}

pub(crate) fn bot_cover(hulls: &mut Vec<Hull>, shooter: usize, friends: &[(Vec3, Option<f32>)],
    player: Option<(Vec3, f32)>) {
    if let Some((feet, h)) = player {
        hulls.push(Hull::player(Subject::Player, feet, h, feet + Vec3::Y * EYE, false));
    }
    for (i, &(feet, height)) in friends.iter().enumerate() {
        if i == shooter { continue; }
        if let Some(h) = height {
            hulls.push(Hull::player(Subject::Bot(i), feet, h, feet + Vec3::Y * EYE, false));
        }
    }
    for (i, (_, feet, incap)) in crate::net_play::remote_survivors().into_iter().enumerate() {
        hulls.push(Hull::player(Subject::Remote(i), feet, if incap { 0.65 } else { HEIGHT },
            feet + Vec3::Y * EYE, incap));
    }
}

impl Blast {
    fn new(c: &Collision, point: Vec3, damage: f32, world: bool) -> Self {
        let radius = (if world { 64. } else { 32. }) + damage * 0.5;
        Self {
            center: point + Vec3::Y * UNIT,
            damage, radius, slope: damage / radius,
            submerged: c.source_point_contents(source(point), LIQUID) & LIQUID != 0,
        }
    }

    fn sample(&self, c: &Collision, map: Option<&MapLogic>, body: Hull, actors: &[Hull]) -> Option<Hit> {
        let Hull { lo, hi, spot, who, .. } = body;
        let owner = match who { Subject::Map(id) => Some(id), _ => None };
        let start = self.center;
        if start.distance_squared(start.clamp(lo, hi)) > (self.radius * UNIT).powi(2) { return None; }
        // WaterLevel 0 cannot receive an underwater blast. A dry blast
        // cannot reach a fully submerged target.
        if !body.water_allows(self.submerged, |p| c.world_water(p)) {
            return None;
        }
        let dir = (spot - start).normalize_or_zero();
        let mut distance = start.distance(spot);
        let (mut fraction, mut target) = c.radius_line(start, spot, map, false);
        // Infected live outside the map tracer. MASK_RADIUS_DAMAGE clips
        // their movement hull rather than their studio hitboxes.
        let mut actor_hit = false;
        if owner.is_none() && distance > 0. {
            if let Some(entry) = crate::ray_box(start, dir, lo, hi).filter(|d| *d < distance * fraction) {
                fraction = entry / distance;
                actor_hit = true;
                target = None;
            }
        }
        // RadiusDamage ignores the shooter, not the direct victim. A ray
        // leaving a hull it starts inside has no entry face on that hull.
        let covered = actors.iter().any(|other| {
            other.who != who && crate::ray_box(start, dir, other.lo, other.hi)
                .is_some_and(|d| d > 0. && d < distance * fraction)
        });
        let mut blocked = 0.;
        let traced = !covered && fraction < 1. && (actor_hit || owner.is_some() && target == owner);
        if covered {
            // StandardFilterRules excludes characters on the solid-only
            // retry. Default Terror players and NextBots have no VPhysics
            // shadow, so the nonphysics absorption fraction applies.
            if c.radius_line(start, spot, map, true).0 < 1. { return None; }
            blocked = 0.25;
            fraction = 1.;
        } else if fraction < 1. && !actor_hit {
            let blocker = target?;
            let logic = map?;
            let entity = logic.world.ents.get(blocker)?;
            if matches!(entity.me.classname.as_str(), "prop_door_rotating" | "func_door" | "func_door_rotating") {
                return None;
            }
            if Some(blocker) != owner {
                if c.radius_line(start, spot, map, true).0 < 1. { return None; }
                blocked = logic.physics.0.get(&blocker).map_or(0.25, |body| body.mass / 350.);
                if blocked >= 1. { return None; }
                fraction = 1.;
            }
        }
        distance *= fraction;
        let raw = self.damage - (distance / UNIT) * self.slope;
        if raw <= 0. { return None; }
        Some(Hit { damage: raw - raw * blocked, point: start + dir * distance, direction: dir, traced })
    }
}

pub(crate) fn boomer(model: &str) -> bool {
    model.eq_ignore_ascii_case(crate::special_infected::boomer::MODEL)
        || model.eq_ignore_ascii_case(crate::special_infected::boomer::FEMALE_MODEL)
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Impact {
    World,
    Map(usize),
    Infected(Entity),
    Survivor,
}

impl Impact {
    pub(crate) fn from_path(actor: Option<Entity>, contacts: &[(usize, f32)]) -> Self {
        if let Some(id) = actor { return Self::Infected(id); }
        contacts.first().map_or(Self::World, |c| Self::Map(c.0))
    }
}

/// Fuel barrels may only have a model hit volume in the map logic.
/// Select that contact before the squad veto or any damage dispatch.
pub(crate) fn clip_barrels<T>(path: &mut crate::bullet_penetration::Path<T>,
    map: &MapLogic, origin: Vec3, ray: Vec3, range: f32) {
    if let Some((id, distance)) = map.fuel_barrel_contact(origin, ray, range, path.end) {
        path.end = distance;
        path.contacts.clear();
        path.contacts.push((id, distance));
        path.hits.clear();
        path.marks.clear();
    }
}

fn friendly_damage(amount: f32, difficulty: Difficulty) -> f32 {
    let scale = match difficulty {
        Difficulty::Easy => 0.,
        Difficulty::Normal => 0.35 * 0.1,
        Difficulty::Advanced => 0.35 * 0.3,
        Difficulty::Expert => 0.5,
    };
    let adjusted = amount * scale;
    if adjusted > 0. { adjusted.max(1.) } else { 0. }
}

/// Friendly fire forgiveness uses the nearest point on the infinite
/// eye line, independently of the spread applied to the actual bullet.
fn aimed_at(eye: Vec3, aim: Vec3, feet: Vec3, height: f32) -> bool {
    let center = feet + Vec3::Y * (height * 0.5);
    let delta = eye + aim * (center - eye).dot(aim) - feet;
    (0.0..=height).contains(&delta.y) && delta.xz().length_squared() <= RADIUS * RADIUS
}

/// Resolve the first survivor before committing the penetration path.
/// A shot from an incapacitated player passes through teammates.
pub(crate) fn survivors(c: &Collision, map: Option<&MapLogic>, state: &mut Match,
    actors: &mut Vec<Hull>, squad: Option<&mut Squad>, feet: Vec3, height: f32, eye: Vec3, aim: Vec3, ray: Vec3,
    weapon: &Weapon, limit: f32, impact: Impact, difficulty: Difficulty) -> Option<f32> {
    if crate::xbox_link::joined_xbox() { return None; }
    let mut local = squad.filter(|_| !crate::net_play::guest());
    let remote = crate::net_play::remote_survivors();
    let first_friend = actors.len();
    for (i, m) in local.iter().flat_map(|q| q.0.iter().enumerate()).filter(|(_, m)| !m.state.dead) {
        let h = if m.state.incap { 0.65 } else { crate::special_infected::pinned_height(&m.state).unwrap_or(HEIGHT) };
        let offset = if m.state.incap { m.state.downed_eye() } else { EYE };
        actors.push(Hull::player(Subject::Bot(i), m.position, h, m.position + Vec3::Y * offset, m.state.incap));
    }
    for (i, &(_, p, incap)) in remote.iter().enumerate() {
        let h = if incap { 0.65 } else { HEIGHT };
        actors.push(Hull::player(Subject::Remote(i), p, h, p + Vec3::Y * if incap { 0.5 } else { EYE }, incap));
    }
    let mut direct = None;
    let mut distance = limit;
    if !state.incap {
        for body in &actors[first_friend..] {
            if let Some(d) = crate::ray_box(eye, ray, body.lo, body.hi).filter(|d| *d < distance) {
                distance = d;
                direct = Some(body.who);
            }
        }
    }
    if distance >= weapon.range { return None; }
    let raw = weapon.direct_damage(distance, Some(Explosive));
    let blast = Blast::new(c, eye + ray * distance, raw, direct.is_none() && impact == Impact::World);
    if aimed_at(eye, aim, feet, height) {
        let shooter = Hull::player(Subject::Player, feet, height, eye, state.incap);
        if let Some(hit) = blast.sample(c, map, shooter, actors) {
            state.damage(friendly_damage(hit.damage, difficulty));
        }
    }
    for &body in &actors[first_friend..] {
        let p = Vec3::new(body.spot.x, body.lo.y, body.spot.z);
        let h = body.hi.y - body.lo.y;
        if !aimed_at(eye, aim, p, h) { continue; }
        let damage = if Some(body.who) == direct { raw } else {
            let Some(hit) = blast.sample(c, map, body, actors) else { continue };
            hit.damage
        };
        let amount = friendly_damage(damage, difficulty);
        if amount <= 0. { continue; }
        match body.who {
            Subject::Remote(i) => crate::net_play::friendly_fire(&remote[i].0, amount),
            Subject::Bot(i) => if let Some(q) = local.as_mut() { q.0[i].state.damage(amount); },
            _ => unreachable!(),
        }
    }
    direct.map(|_| distance)
}

/// Called once after the squad fire veto and before direct damage.
pub(crate) fn detonate<F: bevy::ecs::query::QueryFilter>(
    c: &Collision, map: Option<&mut MapLogic>, round: Option<&crate::survival::Round>,
    enemies: &mut Query<(Entity, &mut Transform, &mut Enemy), F>,
    actors: &[Hull], weapon: &Weapon, shooter: Vec3, origin: Vec3, ray: Vec3, distance: f32,
    impact: Impact, killer: Killer, difficulty: Difficulty,
) {
    if distance >= weapon.range { return; }
    let damage = weapon.direct_damage(distance, Some(Explosive));
    if damage <= 0. { return; }
    // SetDamage combines slug pellets but leaves GetMaxDamage at the
    // original per-pellet value used by CTerrorPlayer's stagger test.
    let max_damage = weapon.damage_at(distance);
    let point = origin + ray * distance;
    let blast = Blast::new(c, point, damage, impact == Impact::World);
    let owner = match impact { Impact::Map(id) => Some(id), _ => None };
    for &body in actors {
        let Subject::Infected(id) = body.who else { continue };
        if impact == Impact::Infected(id) { continue; }
        let Some(hit) = blast.sample(c, map.as_deref(), body, actors) else { continue };
        let Ok((_, transform, mut enemy)) = enemies.get_mut(id) else { continue };
        if enemy.health <= 0. { continue; }
        let feet = transform.translation;
        let victim = Victim::of(&enemy.model);
        let amount = if boomer(&enemy.model) {
            hit.damage + enemy.health
        } else if victim.player() {
            crate::studio_hitboxes::player_hit_damage(hit.damage, None, weapon.buckshot(), true,
                victim == Victim::Tank, matches!(weapon.class.as_str(), "weapon_autoshotgun" | "weapon_shotgun_spas"))
        } else if hit.traced {
            crate::studio_hitboxes::common_hit_damage(hit.damage, CommonHit {
                head: false, melee: false, buckshot: weapon.buckshot(), range: feet.distance(shooter) / UNIT,
                one_shot: OneShot::of(&weapon.class), kind: crate::infected_population::Kind::model(&enemy.model),
                realism: crate::game_modes::realism(), witch: (victim == Victim::Witch).then(crate::game_modes::witch_shotgun_bonus),
            }, difficulty)
        } else { hit.damage };
        if amount <= 0. { continue; }
        crate::game_ui::kill_feed::hit(id, killer);
        enemy.health -= amount;
        enemy.reaction_serial = enemy.reaction_serial.wrapping_add(1);
        enemy.reaction = 1;
        if enemy.health <= 0. {
            enemy.record_death(crate::infected_death::Cause::Explosion, &transform, hit.direction, hit.point.y - feet.y);
        } else if victim == Victim::Special && amount / (max_damage + 0.001) > 0.5 {
            crate::special_infected::ai::blast_stagger(id, blast.center);
        }
    }
    let Some(logic) = map else { return };
    let Some(ammo) = weapon.ammo_definition() else { return };
    let (mut flags, force) = ammo.impact(ray, Some(Explosive));
    let mut magnitude = force.length() * blast.slope;
    if !logic.prop_round_active(round) || owner.and_then(|id| logic.physics.0.get(&id)).is_some_and(|b| b.mass > 400.) {
        flags |= 1 << 11;
        magnitude = 0.;
    }
    let mut ids: Vec<_> = logic.world.durability.keys().chain(logic.physics.0.keys())
        .chain(logic.break_surfaces.keys()).chain(logic.fuel_barrels.keys()).copied().collect();
    ids.sort_unstable();
    ids.dedup();
    for id in ids {
        if Some(id) == owner || !logic.world.ents.get(id).is_some_and(|e| e.alive) { continue; }
        let Some((lo, hi)) = logic.bounds(id) else { continue };
        let origin = Vec3::from_array(crate::binary::source_position(logic.world.world_matrix(id).w_axis.truncate().to_array()));
        let Some(hit) = blast.sample(c, Some(logic), Hull::map(id, lo, hi, origin), actors) else { continue };
        if logic.fuel_barrels.contains_key(&id) {
            logic.firearm_barrel_damage(id, hit.damage, weapon.buckshot(), shooter);
        } else {
            logic.firearm_damage(id, hit.point, blast.center, flags, hit.direction * magnitude,
                hit.damage, c, matches!(killer, Killer::Bot(_)));
        }
    }
    if let Some(id) = owner.filter(|id| logic.fuel_barrels.contains_key(id)) {
        logic.firearm_barrel_damage(id, damage, weapon.buckshot(), shooter);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use l4d2r_game_core::trace::{Collider, ColliderShape, Tracer, CONTENTS_SOLID, CONTENTS_MOVEABLE};
    use l4d2r_math::Vec3 as V;
    use std::sync::{Arc, Mutex};

    fn box_target(spot: Vec3) -> Hull {
        Hull { who: Subject::Player, lo: spot - Vec3::splat(5. * UNIT),
            hi: spot + Vec3::splat(5. * UNIT), spot, water: [spot; 3] }
    }

    #[test]
    fn characters_absorb_once_and_force_the_solid_only_retrace() {
        let c = Collision::default();
        let blast = Blast::new(&c, -Vec3::Y * UNIT, 128., false);
        let target = box_target(Vec3::X * (72. * UNIT));
        let front = Hull { who: Subject::Bot(0), ..box_target(Vec3::X * (20. * UNIT)) };
        let rear = Hull { who: Subject::Remote(0), ..box_target(Vec3::X * (46. * UNIT)) };
        let covered = blast.sample(&c, None, target, &[target, rear, front]).unwrap();
        // The retry reaches the body target at 72 inches, not the near
        // hull face at 67. Two blockers still only absorb one quarter.
        assert!(!covered.traced);
        assert!((covered.damage - 24.).abs() < 0.0001);
        assert!((covered.point - target.spot).length() < 1e-6);
        let behind = Hull { who: Subject::Bot(1), ..box_target(Vec3::X * (90. * UNIT)) };
        let clear = blast.sample(&c, None, target, &[target, behind]).unwrap();
        assert!(clear.traced);
        assert!((clear.damage - (128. - 67. * 128. / 96.)).abs() < 0.0001);
        let prop = Hull::map(42, target.lo, target.hi, target.spot);
        assert!((blast.sample(&c, None, prop, &[front]).unwrap().damage - 24.).abs() < 0.0001);
    }

    #[test]
    fn rising_common_keeps_its_short_hull_until_standing() {
        let c = Collision::default();
        let blast = Blast::new(&c, Vec3::Y * (44. * UNIT), 128., false);
        let target = box_target(Vec3::new(72., 45., 0.) * UNIT);
        let mut mind = Mind::wanderer(7, Some(Posture::Sit));
        let hull = |mind: &Mind| Hull::infected(Entity::PLACEHOLDER,
            Vec3::X * (36. * UNIT), false, Some(mind), None);
        for (posture, height) in [(Posture::Sit, 32.), (Posture::Lie, 16.)] {
            mind.state = State::Wander { notice: None };
            mind.posture = posture;
            assert_eq!(hull(&mind).hi.y, height * UNIT);
            assert_eq!(hull(&mind).spot.y, height * 0.5 * UNIT);
            mind.state = State::Rising { until: 1., toward: Vec3::ZERO };
            assert!(blast.sample(&c, None, target, &[hull(&mind)]).unwrap().traced);
        }
        mind.state = State::Attack;
        assert_eq!(hull(&mind).hi.y, 68. * UNIT);
        assert!(!blast.sample(&c, None, target, &[hull(&mind)]).unwrap().traced);
    }

    #[test]
    fn water_uses_feet_waist_and_actual_view_height() {
        let player = Hull::player(Subject::Player, Vec3::ZERO, HEIGHT, Vec3::Y * EYE, false);
        assert!(!player.water_allows(true, |p| p.y < UNIT));
        assert!(player.water_allows(true, |p| p.y <= UNIT));
        assert!(player.water_allows(false, |p| p.y < EYE));
        assert!(!player.water_allows(false, |p| p.y <= EYE));
        let down = Hull::player(Subject::Bot(1), Vec3::ZERO, 0.65, Vec3::Y * 0.5, true);
        assert_eq!(down.water[1], down.water[2]);
        let eye = Vec3::new(2., 54., 3.) * UNIT;
        let common = Hull::infected(Entity::PLACEHOLDER, Vec3::ZERO, false, None, Some(eye));
        assert_eq!(common.water[2], Vec3::Y * eye.y);
        assert!(common.water_allows(true, |p| p.y == 0.));
        assert!(!common.water_allows(false, |p| p.y <= eye.y));
    }

    #[test]
    fn bsp_water_separates_blast_origin_from_movement_and_eye_samples() {
        use l4d2_formats::bsp::{Brush, BrushSide, Bsp, Leaf, Model, Plane};
        use crate::player_movement::feet_in_water;
        let mut bytes = vec![0; 1036];
        bytes[..4].copy_from_slice(b"VBSP");
        bytes[4..8].copy_from_slice(&21u32.to_le_bytes());
        let mut bsp = Bsp::parse(bytes).unwrap();
        bsp.models.push(Model {
            mins: V::splat(-128.), maxs: V::splat(128.), origin: V::ZERO,
            head_node: -1, first_face: 0, num_faces: 0,
        });
        bsp.leafs.push(Leaf {
            mins: [-128; 3], maxs: [128; 3], contents: 0, cluster: 0,
            first_leaf_brush: 0, num_leaf_brushes: 1, first_leaf_face: 0, num_leaf_faces: 0,
        });
        bsp.leaf_brushes.push(0);
        bsp.brushes.push(Brush { first_side: 0, num_sides: 6, contents: CONTENTS_WATER as i32 });
        for (normal, dist) in [(V::NEG_X, 32.), (V::X, 32.), (V::Y, 32.),
            (V::NEG_Y, 32.), (V::Z, 63.), (V::NEG_Z, 4.)] {
            bsp.brush_sides.push(BrushSide { plane: bsp.planes.len() as u16, texinfo: -1, dispinfo: -1, bevel: 0 });
            bsp.planes.push(Plane { normal, dist, ty: 3 });
        }
        let tracer = Tracer::new(Arc::new(bsp));
        // A non-world water volume affects the blast point, never the
        // Terror movement probes. A movable prop must affect neither.
        tracer.set_owned_colliders([(60., CONTENTS_WATER), (90., CONTENTS_MOVEABLE)]
            .into_iter().enumerate().map(|(id, (x, contents))| (id, Collider {
                active: true, shape: ColliderShape::Box { contents,
                    mins: V::new(x - 4., -4., -4.), maxs: V::new(x + 4., 4., 8.) },
            })).collect());
        let c = Collision::test_native(Arc::new(Mutex::new(tracer)));
        let inside = Vec3::ZERO;
        let volume = Vec3::X * (60. * UNIT);
        let prop = Vec3::X * (90. * UNIT);
        assert!(feet_in_water(&c, inside));
        assert!(!feet_in_water(&c, volume));
        assert!(!feet_in_water(&c, prop));
        assert!(Blast::new(&c, volume, 200., false).submerged);
        assert!(!Blast::new(&c, prop, 200., false).submerged);
        let player = Hull::player(Subject::Player, inside, HEIGHT, Vec3::Y * EYE, false);
        let dry = Blast::new(&c, Vec3::Y * (75. * UNIT), 200., false);
        assert!(dry.sample(&c, None, player, &[]).is_none());
        let shallow = Vec3::Y * (3. * UNIT);
        let wader = Hull::player(Subject::Player, shallow, HEIGHT, shallow + Vec3::Y * EYE, false);
        assert!(dry.sample(&c, None, wader, &[]).is_some());
        let deep = Blast::new(&c, Vec3::Y * (62.5 * UNIT), 200., false);
        assert!(deep.submerged && !c.world_water(deep.center));
        assert!(deep.sample(&c, None, wader, &[]).is_some());
        let above = Vec3::Y * (64. * UNIT);
        assert!(deep.sample(&c, None, Hull::player(Subject::Player, above, HEIGHT,
            above + Vec3::Y * EYE, false), &[]).is_none());
    }

    #[test]
    fn squad_cover_excludes_shooter_and_dead_members() {
        let mut hulls = Vec::new();
        bot_cover(&mut hulls, 1, &[(Vec3::X, Some(HEIGHT)), (Vec3::Y, Some(HEIGHT)),
            (Vec3::Z, None)], Some((Vec3::ZERO, crate::collision::DUCK_HEIGHT)));
        assert_eq!(hulls.iter().filter(|h| matches!(h.who, Subject::Bot(_))).count(), 1);
        assert!(hulls.iter().any(|h| h.who == Subject::Bot(0)));
        assert_eq!(hulls[0].hi.y, crate::collision::DUCK_HEIGHT);
    }

    #[test]
    fn terrain_increases_radius_and_falloff_uses_entry_face() {
        let c = Collision::default();
        let point = -Vec3::Y * UNIT;
        let sample = |world| {
            let blast = Blast::new(&c, point, 64., world);
            assert_eq!(blast.center, Vec3::ZERO);
            blast.sample(&c, None, box_target(Vec3::X * (77. * UNIT)), &[])
        };
        assert!(sample(false).is_none());
        let hit = sample(true).unwrap();
        assert!(hit.traced);
        assert!((hit.damage - 16.).abs() < 1e-5);
        assert!((hit.point.x / UNIT - 72.).abs() < 1e-5);
    }

    #[test]
    fn intervening_body_absorbs_damage_by_mass_and_solid_cover_blocks_it() {
        let root = std::path::Path::new(r"C:\Program Files (x86)\Steam\steamapps\common\Left 4 Dead 2");
        let mut logic = MapLogic::load(root, &crate::test_lab::path(), false).unwrap();
        let mut original = Collision::default();
        original.enable_l4d2r(root, &logic).unwrap();
        let id = logic.world.spawn_from_keyvalues("prop_physics_override", vec![
            ("model".into(), "models/props_junk/wood_crate001a.mdl".into()),
            ("origin".into(), "10030 10000 500".into()),
        ]);
        assert!(logic.prepare_runtime_geometry());
        let bsp = l4d2_formats::bsp::Bsp::parse(std::fs::read(crate::test_lab::path()).unwrap()).unwrap();
        let tracer = Arc::new(Mutex::new(Tracer::new(Arc::new(bsp))));
        let c = Collision::test_native(tracer.clone());
        let start = Vec3::new(10000., 500., -10000.) * UNIT;
        let spot = start + Vec3::X * (100. * UNIT);
        let blast = Blast::new(&c, start - Vec3::Y * UNIT, 200., false);
        let sample = |map: &MapLogic, contents, wall| {
            let mut shapes = vec![(id, Collider {
                active: true, shape: ColliderShape::Box { contents,
                    mins: V::new(10025., 9995., 495.), maxs: V::new(10035., 10005., 505.) },
            })];
            if wall {
                shapes.push((usize::MAX, Collider {
                    active: true, shape: ColliderShape::Box { contents: CONTENTS_SOLID,
                        mins: V::new(10050., 9995., 495.), maxs: V::new(10055., 10005., 505.) },
                }));
            }
            tracer.lock().unwrap().set_owned_colliders(shapes);
            blast.sample(&c, Some(map), box_target(spot), &[])
        };
        logic.physics.0.get_mut(&id).unwrap().mass = 175.;
        let hit = sample(&logic, CONTENTS_MOVEABLE, false).unwrap();
        assert!(!hit.traced);
        let expected = (200. - (start.distance(spot) / UNIT) * (200. / 132.)) * 0.5;
        assert_eq!(hit.damage, expected);
        // A solid model is still a model. The solid-only retry ignores it
        // but must find an actual wall immediately behind it.
        assert_eq!(sample(&logic, CONTENTS_SOLID, false).unwrap().damage, expected);
        assert!(sample(&logic, CONTENTS_SOLID, true).is_none());
        let actor = Hull { who: Subject::Bot(0),
            ..box_target(start + Vec3::X * (15. * UNIT)) };
        assert!(blast.sample(&c, Some(&logic), box_target(spot), &[actor]).is_none());
        logic.physics.0.get_mut(&id).unwrap().mass = 350.;
        assert!(sample(&logic, CONTENTS_MOVEABLE, false).is_none());
    }

    #[test]
    fn survivor_forgiveness_checks_eye_line_and_difficulty() {
        let eye = Vec3::Y * EYE;
        assert!(aimed_at(eye, Vec3::NEG_Z, Vec3::NEG_Z * 2., HEIGHT));
        assert!(!aimed_at(eye, Vec3::NEG_Z, Vec3::new(1., 0., -2.), HEIGHT));
        assert!(!aimed_at(eye, Vec3::NEG_Z, Vec3::NEG_Z * 2., 0.65));
        assert_eq!(friendly_damage(100., Difficulty::Easy), 0.);
        assert_eq!(friendly_damage(10., Difficulty::Normal), 1.);
        assert_eq!(friendly_damage(100., Difficulty::Normal), 3.5);
        assert_eq!(friendly_damage(100., Difficulty::Expert), 50.);
    }
}
