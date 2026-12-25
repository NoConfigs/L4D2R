//! Map `env_sprite` glows (lamp halos, signal lights).
//!
//! 631 env_sprites across 26 retail maps, nearly all render mode 9 (world
//! space glow), were not drawn at all. Each is a camera-facing additive quad
//! of its sprite material's base texture, sized texture width x `scale`
//! units (CSprite), tinted by rendercolor x renderamt x HDRColorScale.
//! Retail world glows skip the depth test and fade with a pixel-visibility
//! query; here the quad is pulled toward the camera so the lamp it sits in
//! does not clip it, and a sight trace from the eye fades it out when a wall
//! is in the way. Map inputs (ShowSprite, Color, Alpha, SetScale...) act on
//! named sprites, and parented ones follow their parent. Not reproduced:
//! animated frames, screen-space glow sizing (render mode 3).
use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::{NoFrustumCulling, RenderLayers},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use std::collections::HashMap;

const UNIT: f32 = crate::collision::UNIT;
/// Seconds for a glow to fade fully in or out as its sight line changes.
const FADE: f32 = 0.1;

#[derive(Component)]
struct SpriteDraw;

struct Glow {
    entity: Entity,
    /// Map entity index and whether it is named (so inputs can change it).
    id: usize,
    named: bool,
    /// Texture width in texels: the quad is this times the scale.
    width: f32,
    /// rendercolor, renderamt and scale last used.
    look: (String, f32, f32),
    hdr: f32,
    material: Handle<StandardMaterial>,
    position: Vec3,
    color: Vec3,
    /// GlowProxySize (metres): how far toward the eye the sight line starts.
    proxy: f32,
    /// Drawn at all (`EntityWorld::sprite_shown`).
    shown: bool,
    /// 0..1, eased toward `target`.
    visible: f32,
    /// The last sight-line result.
    target: f32,
    /// Eye position and time of that result.
    seen: Option<(Vec3, f32)>,
}
/// A sight line is still good while the eye is in place; it is repeated now
/// and then because doors and other brushes move.
fn stale(seen: Option<(Vec3, f32)>, eye: Vec3, now: f32) -> bool {
    const REPEAT: f32 = 0.5;
    seen.is_none_or(|(from, at)| from.distance_squared(eye) > 1e-4 || now - at >= REPEAT || now < at)
}

#[derive(Default)]
struct State {
    map: usize,
    glows: Vec<Glow>,
    /// Round-robin position of the sight-line checks.
    cursor: usize,
}
/// Sight-line checks per frame: a long brush trace costs ~0.4 ms on big
/// maps, and c2m1's 150 glows traced every frame cost ~60 ms.
const TRACES_PER_FRAME: usize = 12;
/// Time for those checks; at least one is always made, so all get their turn.
const TRACE_BUDGET: std::time::Duration = std::time::Duration::from_micros(1500);

/// Calibrated against live retail's `r_drawsprites 0` difference on c2m2's
/// Whispering Oaks marquee (19 Nov): every letter's bulbs glow, with small
/// halos, and the start-room lamp glow above the ceiling stays hidden.
/// `L4D2R_NO_SPRITES=1` turns them off.
pub fn install(app: &mut App) {
    if std::env::var_os("L4D2R_NO_SPRITES").is_none() {
        app.add_systems(Update, update.after(crate::l4d2r_cinematic::presentation));
    }
}

/// Overall glow brightness fitted to live retail (c2m2 marquee, 19 Nov,
/// `r_drawsprites 0` difference): the unscaled glows added ~4x retail's
/// light per bulb. Stands in for StandardGlowBlend's partial pixel
/// visibility and distance fade, which are not reproduced exactly.
const GLOW_GAIN: f32 = 0.25;
/// rendercolor x renderamt x HDRColorScale, in linear light.
fn glow_color(rendercolor: &str, amount: f32, hdr: f32) -> Vec3 {
    let mut rgb = [255f32; 3];
    for (c, v) in rgb.iter_mut().zip(rendercolor.split_whitespace()) {
        *c = v.parse().unwrap_or(255.);
    }
    let color = Color::srgb(rgb[0] / 255., rgb[1] / 255., rgb[2] / 255.).to_linear();
    Vec3::new(color.red, color.green, color.blue) * (amount.clamp(0., 255.) / 255.) * hdr * GLOW_GAIN
}
/// The sprites of a map: (origin, model, colour, scale, proxy size, entity
/// index). Named ones are kept whatever their state: inputs may show them
/// later (`EntityWorld::sprite_shown`).
pub(crate) fn sprites(entities: &[std::collections::BTreeMap<String, String>]) -> Vec<(Vec3, String, Vec3, f32, f32, usize)> {
    entities
        .iter()
        .enumerate()
        .filter(|(_, e)| e.get("classname").is_some_and(|c| c == "env_sprite"))
        .filter_map(|(id, e)| {
            let named = e.get("targetname").is_some_and(|n| !n.is_empty());
            let model = e.get("model")?.replace('\\', "/").to_ascii_lowercase();
            let numbers = |key: &str, default: &[f32]| -> Vec<f32> {
                let v: Vec<f32> = e
                    .get(key)
                    .map(|s| s.split_whitespace().filter_map(|x| x.parse().ok()).collect())
                    .unwrap_or_default();
                if v.len() >= default.len() { v } else { default.to_vec() }
            };
            let origin = numbers("origin", &[0., 0., 0.]);
            let amount = numbers("renderamt", &[255.])[0].clamp(0., 255.);
            let hdr = numbers("HDRColorScale", &[0.7])[0].max(0.);
            let scale = numbers("scale", &[1.])[0].max(0.);
            let proxy = numbers("GlowProxySize", &[2.])[0].clamp(0., 64.) * UNIT;
            if !named && (amount <= 0. || scale <= 0.) {
                return None;
            }
            Some((
                Vec3::from_array(crate::binary::source_position([origin[0], origin[1], origin[2]])),
                model,
                glow_color(e.get("rendercolor").map_or("", |s| s.as_str()), amount, hdr),
                scale,
                proxy,
                id,
            ))
        })
        .collect()
}

/// Brings a glow up to date with its map entity.
fn sync(
    glow: &mut Glow,
    logic: &crate::l4d2r_cinematic::MapLogic,
    alpha: f32,
    transforms: &mut Query<(&mut Transform, &mut Visibility), With<SpriteDraw>>,
) {
    let world = &logic.world;
    let was = glow.shown;
    glow.shown = world.sprite_shown(glow.id);
    if !glow.shown {
        return;
    }
    if !was {
        // Traced again before it lights up.
        (glow.seen, glow.target) = (None, 0.);
    }
    if world.ents[glow.id].parent.is_some() || world.changed_parent(glow.id) {
        let at = world.world_matrix(glow.id).w_axis;
        let at = logic.elevator_visual_pose(glow.id, alpha).map_or_else(
            || Vec3::from_array(crate::binary::source_position([at.x, at.y, at.z])),
            |pose| pose.translation,
        );
        if at != glow.position {
            glow.position = at;
            glow.seen = None;
        }
    }
    if !glow.named {
        return;
    }
    let me = &world.ents[glow.id].me;
    let rgb = me.kv("rendercolor").unwrap_or("");
    let amount = me.kv_f32("renderamt").unwrap_or(255.);
    let scale = me.kv_f32("scale").unwrap_or(1.).max(0.);
    if glow.look.0 != rgb || glow.look.1 != amount || glow.look.2 != scale {
        glow.look = (rgb.to_string(), amount, scale);
        glow.color = glow_color(rgb, amount, glow.hdr);
        if let Ok((mut transform, _)) = transforms.get_mut(glow.entity) {
            transform.scale = Vec3::splat(glow.width * scale * UNIT);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn update(
    mut commands: Commands,
    map: Option<Res<crate::viewer::Map>>,
    source: Option<Res<crate::game_ui::HudSource>>,
    collision: Option<Res<crate::collision::Collision>>,
    camera: Query<&Transform, (With<crate::viewer::GameCamera>, Without<SpriteDraw>)>,
    logic: Option<Res<crate::l4d2r_cinematic::MapLogic>>,
    time: Res<Time>,
    fixed: Option<Res<Time<Fixed>>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut transforms: Query<(&mut Transform, &mut Visibility), With<SpriteDraw>>,
    mut state: Local<State>,
) {
    let _timing = crate::performance::scope("env_sprites::update");
    let Some(map) = map else { return };
    let world = &map.0.world;
    let id = world.entities.as_ptr() as usize ^ world.entities.len();
    if state.map != id {
        state.map = id;
        for glow in state.glows.drain(..) {
            commands.entity(glow.entity).try_despawn();
        }
        let Some(source) = source.as_deref() else { return };
        let Ok(mut assets) = crate::source_assets::SourceAssets::new(&source.0, vec![]) else { return };
        // Texture per sprite material: (image, width in texels).
        let mut textures: HashMap<String, Option<(Handle<Image>, f32)>> = HashMap::new();
        let quad = meshes.add(Rectangle::new(1., 1.));
        for (position, model, color, scale, proxy, id) in sprites(&world.entities) {
            let texture = textures
                .entry(model.clone())
                .or_insert_with(|| {
                    let name = model.trim_end_matches(".vmt").trim_end_matches(".spr");
                    let material = crate::material::load(&mut assets, name).ok()?;
                    let t = crate::vtf::decode(&assets.read(material.base.as_ref()?).ok()?, 512).ok()?;
                    let width = t.width as f32;
                    let image = images.add(Image::new(
                        Extent3d { width: t.width, height: t.height, depth_or_array_layers: 1 },
                        TextureDimension::D2,
                        t.rgba,
                        TextureFormat::Rgba8UnormSrgb,
                        RenderAssetUsages::default(),
                    ));
                    Some((image, width))
                })
                .clone();
            let Some((image, width)) = texture else { continue };
            let size = width * scale * UNIT;
            let material = materials.add(StandardMaterial {
                base_color: Color::linear_rgb(0., 0., 0.),
                base_color_texture: Some(image),
                unlit: true,
                alpha_mode: AlphaMode::Add,
                cull_mode: None,
                // Additive glows fade to black in fog, not toward its colour.
                fog_enabled: false,
                ..default()
            });
            let entity = commands
                .spawn((
                    SpriteDraw,
                    Mesh3d(quad.clone()),
                    MeshMaterial3d(material.clone()),
                    Transform::from_translation(position).with_scale(Vec3::splat(size)),
                    Visibility::Hidden,
                    NoFrustumCulling,
                    RenderLayers::layer(1),
                    bevy::light::NotShadowCaster,
                ))
                .id();
            let key = |k: &str| world.entities[id].get(k).filter(|v| !v.is_empty());
            let number = |k: &str, default: f32| key(k).and_then(|v| v.trim().parse().ok()).unwrap_or(default);
            state.glows.push(Glow {
                id,
                named: key("targetname").is_some(),
                width,
                look: (key("rendercolor").cloned().unwrap_or_default(), number("renderamt", 255.), scale),
                hdr: number("HDRColorScale", 0.7).max(0.),
                entity, material, position, color, proxy, shown: true, visible: 0., target: 0., seen: None });
        }
        if !state.glows.is_empty() {
            println!("Map sprites: {}", state.glows.len());
        }
        return;
    }
    if state.glows.is_empty() {
        return;
    }
    // What the map logic did to them since the last frame.
    if let Some(logic) = logic.as_deref() {
        for glow in &mut state.glows {
            sync(glow, logic, fixed.as_ref().map_or(1., |t| t.overstep_fraction()), &mut transforms);
        }
    }
    let Some((eye, forward)) = camera.iter().next().map(|c| (c.translation, c.forward().as_vec3())) else { return };
    let step = (time.delta_secs() / FADE).min(1.);
    let count = state.glows.len();
    let first = state.cursor % count;
    let now = time.elapsed_secs();
    let started = std::time::Instant::now();
    let mut traced = 0;
    for offset in 0..count {
        let index = (first + offset) % count;
        let glow = &mut state.glows[index];
        let to_eye = eye - glow.position;
        let distance = to_eye.length();
        // Behind the camera: not drawn, nothing to trace.
        if glow.shown && forward.dot(-to_eye) > 0. && stale(glow.seen, eye, now) {
            if traced >= TRACES_PER_FRAME || traced > 0 && started.elapsed() >= TRACE_BUDGET {
                break;
            }
            traced += 1;
            state.cursor = (index + 1) % count;
            let glow = &mut state.glows[index];
            glow.seen = Some((eye, now));
            glow.target = match collision.as_deref() {
            // A short way out of the lamp model so its own brush does not
            // block the line.
            // Retail tests a GlowProxySize quad around the sprite: start the
            // line that far toward the eye, so a bulb set into its sign
            // (c2m2's OAKS letters) is not hidden by the sign itself.
            Some(c) if distance > glow.proxy + 0.05 => {
                let start = glow.position + to_eye / distance * (glow.proxy + 0.05);
                // World brushes only, solid/opaque contents: retail's depth
                // test sees glows through chain-link (c2m2's OAKS letters
                // stand behind fence002) and windows, and lamp props.
                let source = |p: Vec3| [p.x / UNIT, -p.z / UNIT, p.y / UNIT];
                match c.source_ray(source(eye), source(start), 0x1 | 0x80, false) {
                    Some((fraction, _, _, solid)) if fraction < 0.99 || solid => 0.,
                    _ => 1.,
                }
            }
            _ => 1.,
            };
        }
    }
    for glow in &mut state.glows {
        let to_eye = eye - glow.position;
        let distance = to_eye.length();
        // Off at once, as EF_NODRAW: hidden, killed, or waiting in a
        // point_template (the Scavenge generator's lamps outside Scavenge).
        if !glow.shown {
            glow.visible = 0.;
        }
        let target = if glow.shown && forward.dot(-to_eye) > 0. { glow.target } else { 0. };
        glow.visible += (target - glow.visible).clamp(-step, step);
        let Ok((mut transform, mut visibility)) = transforms.get_mut(glow.entity) else { continue };
        // A fully faded glow adds nothing: no draw, no move.
        let shown = if glow.visible > 0. { Visibility::Inherited } else { Visibility::Hidden };
        visibility.set_if_neq(shown);
        if glow.visible <= 0. {
            continue;
        }
        {
            let half = transform.scale.x * 0.5;
            // Face the camera, pulled toward it so nearby geometry does not
            // cut the glow (retail draws world glows without a depth test).
            let pull = half.min(distance * 0.5);
            let at = if distance > 1e-3 { glow.position + to_eye / distance * pull } else { glow.position };
            let looking = Transform::from_translation(at).looking_at(eye, Vec3::Y);
            transform.translation = at;
            transform.rotation = looking.rotation;
        }
        // `get_mut` marks the asset changed (a re-upload) even when nothing
        // differs; with ~150 glows that cost c2m1 ~50 ms a frame.
        let c = glow.color * glow.visible;
        let color = Color::linear_rgb(c.x, c.y, c.z);
        if materials.get(&glow.material).is_some_and(|m| m.base_color != color) {
            if let Some(mut material) = materials.get_mut(&glow.material) {
                material.base_color = color;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn entity(pairs: &[(&str, &str)]) -> std::collections::BTreeMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }
    #[test]
    fn a_sight_line_is_kept_while_the_eye_is_still() {
        let eye = Vec3::new(3., 1., 2.);
        assert!(stale(None, eye, 1.), "never traced");
        assert!(!stale(Some((eye, 1.)), eye, 1.2));
        assert!(stale(Some((eye, 1.)), eye, 1.5), "doors move");
        assert!(stale(Some((eye, 1.)), eye + Vec3::X * 0.02, 1.01), "the eye moved");
        assert!(stale(Some((eye, 9.)), eye, 1.), "the clock restarted");
    }
    /// Installed maps: the Scavenge generator's lamps exist in Scavenge only.
    #[test]
    fn scavenge_generator_lamps_show_only_in_scavenge() {
        use crate::bsp::MapMode;
        let root = std::path::Path::new(r"C:\Program Files (x86)\Steam\steamapps\common\Left 4 Dead 2");
        let path = root.join("left4dead2/maps/c2m1_highway.bsp");
        if !path.exists() {
            return;
        }
        for mode in [MapMode::Campaign, MapMode::Versus, MapMode::Survival, MapMode::Scavenge] {
            let bytes = crate::bsp::load_bytes_for_mode(&path, root, mode).unwrap();
            let bsp = std::sync::Arc::new(l4d2_formats::bsp::Bsp::parse(bytes).unwrap());
            let entities = crate::bsp::load_file_mode(&path, root, mode).unwrap().entities;
            let mut world = l4d2r_game_core::entities::EntityWorld::new(bsp.clone(), l4d2r_game_core::mapents::collect(&bsp), 1);
            world.map_spawn(mode.output());
            world.tick(1.);
            let lamps: Vec<usize> = sprites(&entities)
                .into_iter()
                .map(|s| s.5)
                .filter(|&id| entities[id].get("targetname").is_some_and(|n| n.starts_with("sprite_scvng_gen")))
                .collect();
            for id in &lamps {
                assert!(world.ents[*id].me.targetname.starts_with("sprite_scvng_gen"), "indices line up");
                assert_eq!(world.sprite_shown(*id), mode == MapMode::Scavenge, "{:?}", mode.output());
            }
            assert!(mode != MapMode::Scavenge || !lamps.is_empty());
        }
    }
    #[test]
    fn sprites_follow_start_on_and_render_settings() {
        let list = sprites(&[
            entity(&[("classname", "env_sprite"), ("origin", "100 0 0"), ("model", "sprites/glow06.vmt"),
                ("rendermode", "9"), ("rendercolor", "255 255 255"), ("renderamt", "255"), ("scale", "0.5")]),
            // Named without "Start on": spawns off.
            entity(&[("classname", "env_sprite"), ("targetname", "lamp"), ("spawnflags", "0"), ("model", "sprites/glow06.vmt")]),
            entity(&[("classname", "env_sprite"), ("targetname", "lamp2"), ("spawnflags", "1"), ("model", "sprites/glow06.vmt"),
                ("renderamt", "0")]),
            entity(&[("classname", "env_sprite"), ("targetname", "lamp3"), ("spawnflags", "1"), ("model", "Sprites\\Glow06.vmt"),
                ("renderamt", "127"), ("HDRColorScale", "1")]),
        ]);
        // The two named ones that start off or transparent stay in the list:
        // inputs can show them.
        assert_eq!(list.iter().map(|s| s.5).collect::<Vec<_>>(), [0, 1, 2, 3], "map entity indices");
        assert!((list[0].0.x - 100. * UNIT).abs() < 1e-5);
        assert!((list[0].2.x - 0.7 * GLOW_GAIN).abs() < 1e-5, "default HDRColorScale 0.7");
        assert!((list[0].4 - 2. * UNIT).abs() < 1e-6, "default GlowProxySize 2");
        assert_eq!(list[3].1, "sprites/glow06.vmt");
        assert_eq!(list[2].2, Vec3::ZERO);
        assert!((list[3].2.x - 127. / 255. * GLOW_GAIN).abs() < 1e-5);
    }
}

/// L4D2R_TRANSFORM_DEBUG: once a second, how many entities changed their
/// Transform this frame, grouped by name prefix (transform propagation cost).
pub fn install_transform_debug(app: &mut App) {
    if std::env::var_os("L4D2R_TRANSFORM_DEBUG").is_some() {
        app.add_systems(PostUpdate, transform_debug);
    }
}
fn transform_debug(
    changed: Query<(Option<&Name>, Option<&ChildOf>, Has<Mesh3d>, Has<Children>), Changed<Transform>>,
    names: Query<&Name>,
    mut tick: Local<u32>,
) {
    *tick += 1;
    if *tick % 60 != 0 {
        return;
    }
    let mut counts: HashMap<String, usize> = HashMap::new();
    for (name, parent, mesh, children) in &changed {
        let label = name
            .map(|n| n.as_str().to_string())
            .or_else(|| parent.and_then(|p| names.get(p.parent()).ok()).map(|n| format!("child of {}", n.as_str())))
            .unwrap_or_else(|| format!("<unnamed mesh={mesh} children={children} parented={}>", parent.is_some()));
        let key: String = label.split(['/', '#', ' ']).take(2).collect::<Vec<_>>().join(" ");
        *counts.entry(key).or_default() += 1;
    }
    let mut top: Vec<_> = counts.into_iter().collect();
    top.sort_by(|a, b| b.1.cmp(&a.1));
    println!("L4D2R changed transforms: {}: {:?}", top.iter().map(|t| t.1).sum::<usize>(), &top[..top.len().min(8)]);
}
