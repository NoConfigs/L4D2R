//! Source developer console behaviour: the `developer` level, the top-left
//! notify area, `-dev` / `-console` / `+command` launch arguments, and the
//! `ent_text` / `ent_fire` entity commands.
//!
//! - `developer 1`: console text also prints at the top left for
//!   `con_notifytime` (8) seconds, as retail's notify area does.
//! - `developer 2`: also entity I/O traces, in retail's formats
//!   (CBaseEntityOutput::FireOutput / CEventQueue::ServiceEvents), from
//!   `l4d2r_game_core::entities::dev_msg`.
//! - `ent_text [name|classname]`: CBaseEntity::DrawDebugTextOverlays' text
//!   above each matching entity (no argument: the one under the crosshair).
//! - `ent_fire <target> <input> [parameter] [delay]`.
use bevy::prelude::*;
use l4d2r_game_core::entities::{DEVELOPER, DEV_LOG};
use std::sync::atomic::Ordering;

const NOTIFY_TIME: f32 = 8.;
const NOTIFY_LINES: usize = 8;

enum Request {
    Fire { target: String, input: String, param: String, delay: f32 },
    Text(Option<String>),
    /// ent_create / prop_*_create: classname, model, keyvalues.
    Create { class: String, model: Option<String>, keys: Vec<(String, String)> },
    KeyValue { target: String, pairs: Vec<(String, String)> },
    RemoveAll(String),
}
static REQUESTS: std::sync::Mutex<Vec<Request>> = std::sync::Mutex::new(Vec::new());
static STARTUP: std::sync::Mutex<Option<std::collections::VecDeque<String>>> = std::sync::Mutex::new(None);

/// Source launch arguments: `-dev` (developer 1), `+cmd args...` queued as
/// console commands in order. `-console` is applied by game_console.
fn startup_commands() -> std::collections::VecDeque<String> {
    let mut out = std::collections::VecDeque::new();
    let mut current: Option<String> = None;
    for arg in std::env::args().skip(1) {
        if let Some(cmd) = arg.strip_prefix('+').filter(|c| !c.is_empty()) {
            out.extend(current.take());
            current = Some(cmd.to_string());
        } else if arg.starts_with('-') && arg.len() > 1 && arg.parse::<f32>().is_err() {
            out.extend(current.take());
        } else if let Some(c) = current.as_mut() {
            c.push(' ');
            c.push_str(&arg);
        }
    }
    out.extend(current);
    if std::env::args().any(|a| a.eq_ignore_ascii_case("-dev")) {
        out.push_front("developer 1".into());
    }
    // Source runs autoexec.cfg at startup (retail testscript setups put
    // `alias d+ test_wait .05` there).
    let game = std::fs::read_to_string("runtime/game-dir.txt").ok().map(|s| s.trim().to_string());
    if game.is_some_and(|g| std::path::Path::new(&g).join("left4dead2/cfg/autoexec.cfg").is_file()) {
        out.push_front("exec autoexec".into());
    }
    out
}

/// The next `+command` from the launch arguments, one per frame.
pub fn next_startup_command() -> Option<String> {
    let mut queue = STARTUP.lock().ok()?;
    queue.get_or_insert_with(startup_commands).pop_front()
}

pub fn developer() -> u32 {
    DEVELOPER.load(Ordering::Relaxed)
}

/// Console commands handled here; None for anything else.
pub fn command(text: &str) -> Option<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let name = words.first()?.to_ascii_lowercase();
    match name.as_str() {
        "developer" => Some(match words.get(1) {
            None => format!("\"developer\" = \"{}\" ( def. \"0\" )\n - Set developer message level", developer()),
            Some(value) => match value.parse::<f32>() {
                Ok(v) => {
                    DEVELOPER.store(v.max(0.) as u32, Ordering::Relaxed);
                    String::new()
                }
                Err(_) => format!("\"developer\" = \"{}\" ( def. \"0\" )", developer()),
            },
        }),
        "ent_fire" => {
            // Quoted values stay one argument: addoutput "HammerId 9768024".
            let (_, rest) = crate::source_commands::name_and_rest(text);
            let a = crate::source_commands::args(rest);
            Some(match a.as_slice() {
                [target, input, more @ ..] => {
                    let param = more.first().cloned().unwrap_or_default();
                    let delay = more.get(1).and_then(|d| d.parse().ok()).unwrap_or(0.);
                    REQUESTS.lock().unwrap().push(Request::Fire { target: target.clone(), input: input.clone(), param, delay });
                    String::new()
                }
                _ => "Usage:\n   ent_fire <target> [action] [value] [delay]".into(),
            })
        }
        "ent_text" => {
            REQUESTS.lock().unwrap().push(Request::Text(words.get(1).map(|s| s.to_string())));
            Some(String::new())
        }
        "ent_create" | "prop_dynamic_create" | "prop_physics_create" => {
            let (_, rest) = crate::source_commands::name_and_rest(text);
            let a = crate::source_commands::args(rest);
            let Some(first) = a.first() else {
                return Some(format!("Usage: {name} <{}>", if name == "ent_create" { "entity name" } else { "model name" }));
            };
            let (class, model, keys) = if name == "ent_create" {
                // Retail ent_create ignores extra keyvalues; so does this,
                // so a script that works here works there.
                (first.to_ascii_lowercase(), None, vec![])
            } else {
                // Source prefixes models/ and appends .mdl.
                if a.len() != 1 { return Some(String::new()); }
                let path = first.trim().replace('\\', "/").to_ascii_lowercase();
                let path = path.strip_prefix("models/").unwrap_or(&path).trim_end_matches(".mdl").to_string();
                let model = format!("models/{path}.mdl");
                let class = if name == "prop_dynamic_create" { "prop_dynamic" } else { "prop_physics" };
                (class.to_string(), Some(model.clone()), vec![("model".to_string(), model), ("solid".to_string(), "6".to_string())])
            };
            REQUESTS.lock().unwrap().push(Request::Create { class, model, keys });
            Some(String::new())
        }
        "ent_keyvalue" => {
            let (_, rest) = crate::source_commands::name_and_rest(text);
            let a = crate::source_commands::args(rest);
            if a.len() < 3 {
                return Some("Format: ent_keyvalue <entity id> \"key1\"=\"value1\" \"key2\" \"value2\" ... \"keyN\" \"valueN\"".into());
            }
            let pairs = a[1..].chunks(2).filter(|c| c.len() == 2).map(|c| (c[0].clone(), c[1].clone())).collect();
            REQUESTS.lock().unwrap().push(Request::KeyValue { target: a[0].clone(), pairs });
            Some(String::new())
        }
        "ent_remove_all" => {
            let (_, rest) = crate::source_commands::name_and_rest(text);
            match crate::source_commands::args(rest).first() {
                Some(t) => {
                    REQUESTS.lock().unwrap().push(Request::RemoveAll(t.clone()));
                    Some(String::new())
                }
                None => Some("Usage: ent_remove_all <entity name or class name>".into()),
            }
        }
        "say" => {
            let (_, rest) = crate::source_commands::name_and_rest(text);
            Some(format!("Console: {}", rest.trim().trim_matches('"')))
        }
        _ => None,
    }
}

#[derive(Resource, Default)]
pub struct DevState {
    /// (line, time printed) for the notify area.
    notify: Vec<(String, f32)>,
    /// Console lines already mirrored to the notify area.
    seen: usize,
    /// Entities with ent_text on.
    text: Vec<usize>,
}
#[derive(Component)]
struct Notify;
#[derive(Component)]
struct EntText(usize);

pub fn install(app: &mut App) {
    app.init_resource::<DevState>()
        .add_systems(Update, (requests, notify).after(crate::game_menu::update));
}

fn requests(
    mut state: ResMut<DevState>,
    mut logic: Option<ResMut<crate::l4d2r_cinematic::MapLogic>>,
    camera: Query<&GlobalTransform, With<crate::viewer::GameCamera>>,
    collision: Option<Res<crate::collision::Collision>>,
    source: Option<Res<crate::game_ui::HudSource>>,
) {
    let pending = std::mem::take(&mut *REQUESTS.lock().unwrap());
    let Some(logic) = logic.as_mut() else { return };
    let mut assets = None;
    let mut changed = false;
    crate::source_commands::GAME_TIME.store(logic.world.time.to_bits(), std::sync::atomic::Ordering::Relaxed);
    for request in pending {
        match request {
            Request::Fire { target, input, param, delay } => {
                logic.world.queue_input(&target, &input, &param, delay, None);
            }
            Request::Create { class, model, mut keys } => {
                let Some(c) = camera.iter().next() else { continue };
                let eye = c.translation() / crate::collision::UNIT;
                let forward = c.forward().as_vec3();
                let start = [eye.x, -eye.z, eye.y];
                let direction = [forward.x, -forward.z, forward.y];
                let prop = model.is_some() && matches!(class.as_str(), "prop_dynamic" | "prop_physics");
                let distance = if prop {
                    (1.732050807569_f64 * 32768.) as f32
                } else { 200. / crate::collision::UNIT };
                let end = std::array::from_fn(|i| start[i] + direction[i] * distance);
                // DispatchSpawn completes before the next command traces.
                if let Some(col) = collision.as_deref() {
                    if logic.prepare_runtime_geometry() || changed { col.sync_entities(logic); }
                    changed = false;
                }
                let physics = class == "prop_physics" && prop;
                let mut hull = None;
                if let Some(path) = model.as_ref().filter(|_| prop) {
                    let Some(source) = source.as_ref() else { continue };
                    let Some(assets) = assets.get_or_insert_with(||
                        crate::source_assets::SourceAssets::new(&source.0, vec![]).ok()).as_mut()
                        else { continue };
                    let map = &mut **logic;
                    let data = map.runtime_geometry.entry(path.clone())
                        .or_insert_with(|| crate::runtime_props::ModelGeometry::load(assets, path, &map.prop_bases));
                    let Some(bounds) = data.hull else { continue };
                    keys.extend([("fademindist", "-1"), ("fademaxdist", "0"), ("fadescale", "1")]
                        .map(|(k, v)| (k.into(), v.into())));
                    if physics {
                        if !data.has_collision() { continue; }
                        hull = Some(bounds);
                        keys.extend([("inertiaScale", "1.0"), ("physdamagescale", "0.1")]
                            .map(|(k, v)| (k.into(), v.into())));
                    } else {
                        if let Some((_, value)) = keys.iter_mut().find(|(k, _)| k == "solid") {
                            *value = if data.has_collision() { "6" } else { "2" }.into();
                        }
                        keys.extend([("MinAnimTime", "5"), ("MaxAnimTime", "10")]
                            .map(|(k, v)| (k.into(), v.into())));
                        if crate::source_breakables::model_health(assets, path) > 0. {
                            l4d2r_game_core::entities::dev_msg(0, format!("prop_dynamic has a health specified in model '{path}'. Use prop_physics or prop_dynamic instead."));
                            continue;
                        }
                    }
                }
                let mask = if prop { l4d2r_game_core::trace::MASK_NPCSOLID } else { 0x1 | 0x2 | 0x8 };
                let (at, angles) = if let Some((mins, maxs)) = hull {
                    let Some(hit) = collision.as_ref().and_then(|col| col.source_hull(start, end, mins, maxs, mask))
                        else { continue };
                    if hit.all_solid || hit.fraction == 1. { continue; }
                    (hit.end_pos + hit.normal, l4d2r_math::Vec3::ZERO)
                } else {
                    let hit = collision.as_ref().and_then(|col| col.source_ray_normal(start, end, mask));
                    let Some((at, normal)) = creation_surface(prop, hit, end) else { continue };
                    (l4d2r_math::Vec3::from_array(at), l4d2r_math::Vec3::from_array(surface_angles(normal)))
                };
                logic.world.create_entity(&class, &keys, at, angles, model);
            }
            Request::KeyValue { target, pairs } => {
                // A number is a HammerId (retail testscripts), else a name
                // or classname.
                let mut ids = if target.chars().all(|c| c.is_ascii_digit()) { logic.world.find_hammer_id(&target) } else { vec![] };
                if ids.is_empty() {
                    ids = logic.world.find(&target);
                }
                if ids.is_empty() {
                    ids = logic.world.ents.iter().enumerate().filter(|(_, e)| e.alive && l4d2r_game_core::entities::EntityWorld::target_class(e).eq_ignore_ascii_case(&target)).map(|(i, _)| i).collect();
                }
                for id in ids {
                    for (k, v) in &pairs {
                        logic.world.set_keyvalue(id, k, v);
                        changed |= matches!(k.to_ascii_lowercase().as_str(), "origin" | "angles" | "solid" | "modelscale");
                    }
                }
            }
            Request::RemoveAll(target) => {
                let ids: Vec<usize> = logic.world.ents.iter().enumerate()
                    .filter(|(_, e)| e.alive && (l4d2r_game_core::entities::EntityWorld::target_class(e).eq_ignore_ascii_case(&target) || e.me.targetname.eq_ignore_ascii_case(&target)))
                    .map(|(i, _)| i).collect();
                for id in ids {
                    logic.world.input(id, "Kill", "", None, None);
                    changed = true;
                }
            }
            Request::Text(name) => {
                let ids: Vec<usize> = match name.as_deref() {
                    Some(n) if !n.eq_ignore_ascii_case("!picker") => {
                        let mut ids = logic.world.find(n);
                        if ids.is_empty() {
                            ids = logic.world.ents.iter().enumerate()
                                .filter(|(_, e)| e.alive && e.me.classname.eq_ignore_ascii_case(n))
                                .map(|(i, _)| i).collect();
                        }
                        ids
                    }
                    // The entity nearest the crosshair ray (Source traces
                    // for the entity under the crosshair).
                    _ => camera.iter().next().and_then(|c| {
                        let (eye, forward) = (c.translation(), c.forward().as_vec3());
                        logic.world.ents.iter().enumerate()
                            .filter(|(_, e)| e.alive && !e.me.classname.starts_with("info_") && !e.me.targetname.starts_with("__rewrite_"))
                            .filter_map(|(i, e)| {
                                let o = e.me.origin;
                                let p = Vec3::new(o.x, o.z, -o.y) * crate::collision::UNIT;
                                let to = p - eye;
                                let along = to.dot(forward);
                                (along > 0. && along < 40.).then(|| (i, (to - forward * along).length() / along))
                            })
                            .filter(|(_, off)| *off < 0.15)
                            .min_by(|a, b| a.1.total_cmp(&b.1))
                            .map(|(i, _)| vec![i])
                    }).unwrap_or_default(),
                };
                for id in ids {
                    // Toggle, as retail's ent_text does.
                    if let Some(i) = state.text.iter().position(|&t| t == id) {
                        state.text.remove(i);
                    } else {
                        state.text.push(id);
                    }
                }
            }
        }
    }
    if let Some(collision) = collision.as_deref() {
        if logic.prepare_runtime_geometry() || changed { collision.sync_entities(logic); }
    }
}

#[allow(clippy::too_many_arguments)]
fn notify(
    mut commands: Commands,
    mut state: ResMut<DevState>,
    mut console: ResMut<crate::game_console::Console>,
    time: Res<Time>,
    logic: Option<Res<crate::l4d2r_cinematic::MapLogic>>,
    cameras: Query<(&Camera, &GlobalTransform), With<crate::viewer::GameCamera>>,
    hud: Query<Entity, With<crate::game::ViewCamera>>,
    mut panel: Query<(Entity, &mut Text, &mut Node), (With<Notify>, Without<EntText>)>,
    mut labels: Query<(Entity, &EntText, &mut Text, &mut Node), Without<Notify>>,
) {
    let now = time.elapsed_secs();
    // DevMsg lines from map I/O join the console log.
    let dev: Vec<String> = std::mem::take(&mut *DEV_LOG.lock().unwrap());
    if std::env::args().any(|a| a == "--capture-game") {
        for line in &dev {
            println!("Capture dev: {line}");
        }
    }
    console.push_lines(dev);
    let lines = console.lines();
    if state.seen > lines.len() {
        state.seen = lines.len();
    }
    let fresh: Vec<String> = lines[state.seen..].to_vec();
    state.seen = lines.len();
    if developer() >= 1 {
        for line in fresh {
            for part in line.lines().filter(|l| !l.trim().is_empty()) {
                state.notify.push((part.to_string(), now));
            }
        }
    }
    state.notify.retain(|(_, at)| now - at < NOTIFY_TIME);
    let excess = state.notify.len().saturating_sub(NOTIFY_LINES);
    state.notify.drain(..excess);
    let Some(hud) = hud.iter().next() else { return };
    let text = state.notify.iter().map(|(l, _)| l.as_str()).collect::<Vec<_>>().join("\n");
    match panel.iter_mut().next() {
        Some((_, mut t, _)) => {
            if t.0 != text {
                t.0 = text;
            }
        }
        None => {
            commands.spawn((
                Text::new(text),
                TextFont { font_size: FontSize::Px(12.), ..default() },
                TextColor(Color::srgb(0.9, 0.9, 0.9)),
                Node { position_type: PositionType::Absolute, left: px(4.), top: px(2.), ..default() },
                GlobalZIndex(140),
                UiTargetCamera(hud),
                Notify,
            ));
        }
    }
    // ent_text overlays.
    let Some(logic) = logic else { return };
    state.text.retain(|&id| logic.world.ents.get(id).is_some_and(|e| e.alive));
    let Some((camera, view)) = cameras.iter().next() else { return };
    for (entity, label, mut text, mut node) in &mut labels {
        let Some(e) = state.text.contains(&label.0).then(|| &logic.world.ents[label.0]) else {
            commands.entity(entity).despawn();
            continue;
        };
        let o = e.me.origin;
        let world = Vec3::new(o.x, o.z, -o.y) * crate::collision::UNIT;
        match camera.world_to_viewport(view, world) {
            Ok(at) => {
                node.display = Display::Flex;
                node.left = px(at.x);
                node.top = px(at.y);
                let body = ent_text(label.0, e);
                if text.0 != body {
                    text.0 = body;
                }
            }
            Err(_) => node.display = Display::None,
        }
    }
    let shown: Vec<usize> = labels.iter().map(|(_, l, _, _)| l.0).collect();
    for &id in state.text.iter().filter(|id| !shown.contains(id)) {
        commands.spawn((
            Text::new(ent_text(id, &logic.world.ents[id])),
            TextFont { font_size: FontSize::Px(12.), ..default() },
            TextColor(Color::WHITE),
            Node { position_type: PositionType::Absolute, ..default() },
            GlobalZIndex(139),
            UiTargetCamera(hud),
            EntText(id),
        ));
    }
}

/// CBaseEntity::DrawDebugTextOverlays' OVERLAY_TEXT_BIT lines.
fn ent_text(index: usize, e: &l4d2r_game_core::entities::Ent) -> String {
    let name = if e.me.targetname.is_empty() { &e.me.classname } else { &e.me.targetname };
    let o = e.me.origin;
    let mut s = format!("({index}) Name: {name} ({})\nPosition: {:.1}, {:.1}, {:.1}", e.me.classname, o.x, o.y, o.z);
    if let Some(model) = e.me.kv("model").filter(|m| !m.is_empty()) {
        s.push_str(&format!("\nModel:{model}"));
    }
    if let Some(filter) = e.me.kv("damagefilter").filter(|m| !m.is_empty()) {
        s.push_str(&format!("\nDAMAGE FILTER:{filter}"));
    }
    s
}

fn creation_surface(
    dynamic: bool,
    hit: Option<(f32, [f32; 3], [f32; 3])>,
    end: [f32; 3],
) -> Option<([f32; 3], [f32; 3])> {
    match hit {
        Some((fraction, point, normal)) if !dynamic || fraction < 1. => Some((point, normal)),
        _ if dynamic => None,
        _ => Some((end, [0., 0., 1.])),
    }
}

/// CC_Prop_Dynamic_Create projects world X onto the hit plane, switching
/// to world Z when the surface normal is nearly parallel to X.
fn surface_angles(n: [f32; 3]) -> [f32; 3] {
    use l4d2r_math::{Mat4, Vec3, Vec4};
    let up = Vec3::from_array(n);
    if up == Vec3::ZERO { return [0.; 3]; }
    let mut left = up.cross(Vec3::X);
    if left.length() < 0.001 { left = up.cross(Vec3::Z); }
    left = left.normalize();
    let forward = left.cross(up).normalize();
    l4d2r_game_core::mapents::matrix_angles(Mat4::from_cols(
        forward.extend(0.), left.extend(0.), up.extend(0.), Vec4::W,
    )).to_array()
}

#[cfg(test)]
mod surface_angle_tests {
    #[test]
    fn dynamic_slopes_match_the_projected_basis_and_x_axis_fallback() {
        use l4d2r_math::Vec3;
        for (normal, axis) in [
            (Vec3::new(2., -3., 4.).normalize(), Vec3::X),
            (Vec3::new(-4., 3., -2.).normalize(), Vec3::X),
            (Vec3::new(1., 0.0005, 0.).normalize(), Vec3::Z),
            (Vec3::new(1., 0.002, 0.).normalize(), Vec3::X),
        ] {
            let angles = Vec3::from_array(super::surface_angles(normal.to_array()));
            let basis = l4d2r_game_core::mapents::angle_matrix(angles);
            let projected = (axis - normal * normal.dot(axis)).normalize();
            assert!((basis.z_axis.truncate() - normal).length() < 0.00001, "{normal:?} {angles:?}");
            assert!((basis.x_axis.truncate() - projected).length() < 0.0001, "{normal:?} {angles:?}");
        }
    }

    #[test]
    fn consecutive_physics_commands_sweep_the_hull_against_the_previous_spawn() {
        use bevy::{ecs::system::RunSystemOnce, prelude::*};
        use crate::{collision::{Collision, UNIT}, l4d2r_cinematic::MapLogic};
        use l4d2r_math::Vec3 as SourceVec;
        let root = std::path::Path::new(r"C:\Program Files (x86)\Steam\steamapps\common\Left 4 Dead 2");
        let mut logic = MapLogic::load(root, &crate::test_lab::path(), false).unwrap();
        let mut collision = Collision::default();
        collision.enable_l4d2r(root, &logic).unwrap();
        let eye = SourceVec::new(10000., 10000., 300.);
        let wall = logic.world.create_entity("prop_dynamic", &[("solid".into(), "2".into())],
            eye + SourceVec::Y * 256., SourceVec::ZERO, Some("models/test.mdl".into()));
        logic.world.cine.pending_geometry.retain(|&id| id != wall);
        let extent = SourceVec::new(128., 8., 128.);
        logic.prop_bounds.insert(wall, (-extent, extent));
        collision.sync_entities(&logic);
        let first = logic.world.ents.len();
        let mut world = World::new();
        world.insert_resource(logic);
        world.insert_resource(collision);
        world.insert_resource(crate::game_ui::HudSource(root.to_path_buf()));
        world.init_resource::<super::DevState>();
        world.spawn((crate::viewer::GameCamera, GlobalTransform::from_translation(
            Vec3::new(eye.x, eye.z, -eye.y) * UNIT)));
        for _ in 0..2 {
            super::command("prop_physics_create props_junk/wood_crate001a").unwrap();
        }
        world.run_system_once(super::requests).unwrap();
        let logic = world.resource::<MapLogic>();
        assert_eq!(logic.world.ents.len(), first + 2);
        assert!(logic.physics.0.contains_key(&first));
        assert!(logic.physics.0.contains_key(&(first + 1)));
        let a = &logic.world.ents[first].me;
        let b = &logic.world.ents[first + 1].me;
        let (_, hi) = logic.runtime_geometry["models/props_junk/wood_crate001a.mdl"].hull.unwrap();
        assert!((a.origin.y - (eye.y + 248. - hi[1] - 1.)).abs() < 0.05, "{:?}", a.origin);
        assert!(b.origin.y < a.origin.y - hi[1], "first {:?}, second {:?}", a.origin, b.origin);
        assert_eq!(a.angles, SourceVec::ZERO);
        assert_eq!(b.angles, SourceVec::ZERO);
        assert_eq!(a.kv_f32("physdamagescale"), Some(0.1));
        assert_eq!(b.kv_f32("inertiascale"), Some(1.));
        assert!(logic.world.cine.pending_draws.contains(&first));
    }

    #[test]
    fn dynamic_create_requires_a_surface_before_the_end_of_the_trace() {
        let point = [3., 4., 5.];
        let normal = [0., -1., 0.];
        let end = [100., 0., 0.];
        assert_eq!(super::creation_surface(true, None, end), None);
        assert_eq!(super::creation_surface(true, Some((1., end, normal)), end), None);
        assert_eq!(super::creation_surface(true, Some((0.5, point, normal)), end), Some((point, normal)));
        assert_eq!(super::creation_surface(false, None, end), Some((end, [0., 0., 1.])));
    }

    #[test]
    fn prop_create_angles_match_retail_surface_alignment() {
        let close = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.01);
        assert!(close(super::surface_angles([0., 0., 1.]), [0., 0., 0.]));
        assert!(close(super::surface_angles([0., -1., 0.]), [0., 0., 90.]));
        assert!(close(super::surface_angles([0., 1., 0.]), [0., 0., -90.]));
        assert!(close(super::surface_angles([-1., 0., 0.]), [-90., 0., 0.]));
    }
}
