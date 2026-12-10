//! Gun-owned laser/temporary-ammo upgrades and reusable floor packs.
use crate::game_state::{Gun, Match, Rules};
use bevy::prelude::*;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Incendiary,
    Explosive,
}
impl Kind {
    pub fn pack_class(self) -> &'static str {
        match self {
            Self::Incendiary => "weapon_upgradepack_incendiary",
            Self::Explosive => "weapon_upgradepack_explosive",
        }
    }
    pub fn floor_class(self) -> &'static str {
        match self {
            Self::Incendiary => "upgrade_ammo_incendiary",
            Self::Explosive => "upgrade_ammo_explosive",
        }
    }
    pub fn floor_model(self) -> &'static str {
        match self {
            Self::Incendiary => "models/props/terror/incendiary_ammo.mdl",
            Self::Explosive => "models/props/terror/exploding_ammo.mdl",
        }
    }
    fn fx(self) -> &'static str {
        match self {
            Self::Incendiary => "impact_incendiary_generic",
            Self::Explosive => "impact_explosive_ammo_small",
        }
    }
}
#[derive(Component, Default)]
pub struct Claims(pub [bool; 4]);
#[derive(Component)]
pub struct Burn(pub f32);
#[derive(Resource, Default)]
pub struct Effects {
    pub hits: Vec<(Kind, Vec3)>,
    clocks: Vec<(usize, f32)>,
    cursor: usize,
}
pub fn take_round(gun: &mut Gun) -> Option<Kind> {
    if gun.upgraded_rounds == 0 {
        gun.ammo_upgrade = None;
        return None;
    }
    let kind = gun.ammo_upgrade?;
    gun.upgraded_rounds -= 1;
    if gun.upgraded_rounds == 0 {
        gun.ammo_upgrade = None;
    }
    Some(kind)
}
pub fn claim(
    state: &mut Match,
    rules: &Rules,
    claims: &mut Claims,
    who: usize,
    kind: Kind,
) -> bool {
    if who >= 4 || claims.0[who] {
        return false;
    }
    let Some(gun) = state.primary.as_mut() else {
        return false;
    };
    let Some(weapon) = rules.weapons.get(&gun.class) else {
        return false;
    };
    if weapon.melee() {
        return false;
    }
    gun.ammo = weapon.clip;
    gun.upgraded_rounds = weapon.clip;
    gun.ammo_upgrade = Some(kind);
    claims.0[who] = true;
    state.reload = 0.;
    state.reload_phase = 0;
    state.burst_left = 0;
    true
}
pub fn prepare(world: &mut l4d2r_game_core::entities::EntityWorld) {
    use l4d2r_game_core::{
        entities::{Ent, Kind as K},
        mapents::MapEnt,
    };
    for kind in [Kind::Incendiary, Kind::Explosive] {
        for slot in 0..8 {
            let name = format!("__upgrade_{}_{slot}", kind.floor_class());
            if !world.find(&name).is_empty() {
                continue;
            }
            let index = world.ents.len();
            world.add_runtime_entity(Ent {
                me: MapEnt {
                    index,
                    classname: "info_particle_system".into(),
                    targetname: name.clone(),
                    origin: l4d2r_math::Vec3::ZERO,
                    angles: l4d2r_math::Vec3::ZERO,
                    mdl: None,
                    brush: None,
                    ent: l4d2_formats::bsp::Entity(vec![
                        ("classname".into(), "info_particle_system".into()),
                        ("targetname".into(), name),
                        ("effect_name".into(), kind.fx().into()),
                    ]),
                },
                conns: vec![],
                kind: K::Particle {
                    active: false,
                    started: 0.,
                },
                alive: true,
                templated: false,
                parent: None,
            });
        }
    }
}
#[derive(Component)]
pub struct Beam;
#[derive(Component)]
pub struct Dot;
/// Retail first-person laser sight: C_TerrorPlayer::SimulateLaserSight
/// driving particles/weapon_fx.pcf "weapon_laser_sight_FP" (a view model
/// effect). Its rope runs 16 points from CP1 (the view model's "flashlight"
/// attachment) to CP3 (32 units along the attachment's forward), red, radius
/// 0.3, alpha remapped 1 -> 0 over those 32 units (beam_smoke_01, additive).
/// The child "weapon_laser_sight_dot_FP" is one red sprite at CP2, radius 4,
/// alpha 0 within 1 unit of CP1 (the "hidden" position) rising to 1 at 4
/// (particle_glow_05_additive_noz_minmaxsize: additive, $ignorez, $color
/// .5, radius clamped to 0.005..0.015 x eye distance).
mod fp {
    pub const BEAM_LENGTH: f32 = 32.;
    pub const BEAM_RADIUS: f32 = 0.3;
    pub const BEAM_POINTS: usize = 16;
    pub const BEAM_TEXEL: f32 = 0.0005;
    pub const BEAM_MATERIAL: &str = "particle\\beam_smoke_01.vmt";
    pub const DOT_RADIUS: f32 = 4.;
    pub const DOT_MATERIAL: &str = "particle\\particle_glow_05_additive_noz_minmaxsize.vmt";
    pub const DOT_COLOR: f32 = 0.5;
    pub const DOT_MIN_SIZE: f32 = 0.005;
    pub const DOT_MAX_SIZE: f32 = 0.015;
    /// laserSightRange.
    pub const RANGE: f32 = 200000.;
}
fn sprite_material(
    assets: &mut crate::source_assets::SourceAssets,
    images: &mut Assets<Image>,
    sprites: &mut Assets<crate::particle_sprite::SpriteMaterial>,
    path: &str,
    ignorez: bool,
) -> Option<Handle<crate::particle_sprite::SpriteMaterial>> {
    use bevy::{asset::RenderAssetUsages, render::render_resource::{Extent3d, TextureDimension, TextureFormat}};
    let material = crate::material::load(assets, path).ok()?;
    let bytes = assets.read(material.base.as_deref()?).ok()?;
    let texture = crate::vtf::decode(&bytes, 2048).ok()?;
    let image = Image::new(
        Extent3d { width: texture.width, height: texture.height, depth_or_array_layers: 1 },
        TextureDimension::D2,
        texture.rgba,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    let (settings, add_self, dual, sizes) = crate::material::sprite_settings(assets, path).ok()?;
    Some(sprites.add(crate::particle_sprite::SpriteMaterial {
        texture: images.add(image),
        settings: Vec4::from_array(settings),
        add_self,
        dual: Vec4::from_array(dual),
        additive: material.alpha == 3,
        sizes: Vec4::from_array(sizes),
        ignorez,
    }))
}
/// One quad strip (or quad) in the SpriteCard vertex layout.
fn strip_mesh(positions: Vec<[f32; 3]>, uvs: Vec<[f32; 2]>, colors: Vec<[f32; 4]>) -> Mesh {
    use bevy::{asset::RenderAssetUsages, mesh::{Indices, PrimitiveTopology}};
    let count = positions.len();
    let mut indices = vec![];
    for i in (0..count.saturating_sub(2)).step_by(2) {
        let i = i as u32;
        indices.extend([i, i + 1, i + 2, i + 1, i + 3, i + 2]);
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs.clone())
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, uvs)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
        .with_inserted_attribute(crate::particle_sprite::FRAME_BLEND, vec![[0f32, 0., 1.]; count])
        .with_inserted_attribute(crate::particle_sprite::SECOND_UV, vec![[0f32; 4]; count])
        .with_inserted_indices(Indices::U32(indices))
}
pub fn setup(
    mut commands: Commands,
    source: Option<Res<crate::game_ui::HudSource>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut sprites: ResMut<Assets<crate::particle_sprite::SpriteMaterial>>,
    existing: Query<Entity, Or<(With<Beam>, With<Dot>, With<ThirdPersonLaser>)>>,
) {
    for e in &existing {
        commands.entity(e).despawn();
    }
    commands.insert_resource(Effects::default());
    commands.insert_resource(LaserNoise(
        source.as_ref().and_then(|s| crate::source_noise::Noise::load(&s.0).ok()),
    ));
    let Some(mut assets) = source.and_then(|s| crate::source_assets::SourceAssets::new(&s.0, vec![]).ok()) else {
        return;
    };
    let beam = sprite_material(&mut assets, &mut images, &mut sprites, fp::BEAM_MATERIAL, false);
    let dot = sprite_material(&mut assets, &mut images, &mut sprites, fp::DOT_MATERIAL, true);
    let tp_dot = sprite_material(&mut assets, &mut images, &mut sprites, tp::DOT_MATERIAL, true);
    let (Some(beam), Some(dot), Some(tp_dot)) = (beam, dot, tp_dot) else {
        eprintln!("Laser sight: weapon_fx materials unavailable; no laser drawn");
        return;
    };
    commands.insert_resource(LaserMaterials { beam: beam.clone(), dot: tp_dot });
    let empty = || strip_mesh(vec![[0.; 3]; 4], vec![[0.; 2]; 4], vec![[0.; 4]; 4]);
    for (material, is_dot) in [(beam, false), (dot, true)] {
        let mut entity = commands.spawn((
            Mesh3d(meshes.add(empty())),
            MeshMaterial3d(material),
            Transform::default(),
            Visibility::Hidden,
            bevy::camera::visibility::NoFrustumCulling,
            bevy::light::NotShadowCaster,
        ));
        if is_dot {
            entity.insert(Dot);
        } else {
            // A view model effect: drawn in the view model pass, with its FOV.
            entity.insert((Beam, bevy::camera::visibility::RenderLayers::layer(2)));
        }
    }
}
/// The dot's "Noise Scalar" (C_OP_Noise): alpha 0.75 + 0.25 x
/// NoiseSIMD(position x 0.1), position in Source units.
#[derive(Resource)]
pub struct LaserNoise(Option<crate::source_noise::Noise>);
/// Retail third-person laser sight (other survivors and bots):
/// SimulateLaserSight's else-branch driving weapon_fx.pcf
/// "weapon_laser_sight": a 32-point rope from the world model's "flashlight"
/// attachment (CP0/CP1) along the attachment's up axis to a MASK_SHOT hit up
/// to 10000 units away (CP2), radius 0.5, red, beam_smoke_01 scrolling 0.025
/// per second. Alpha: Noise Scalar 0.5 + 0.5 x noise(pos x 0.1), then within
/// 12 units of CP0 or of CP2 it is replaced by distance / 12. The child
/// "weapon_laser_sight_dot" is one red sprite at CP2 (radius 2,
/// particle_glow_05_additive_noz_minsize: $minsize 0.0075, $color .5), alpha
/// 0.75 + 0.25 x noise, behind a visibility proxy of radius 2 at CP2.
mod tp {
    pub const RANGE: f32 = 10000.;
    pub const POINTS: usize = 32;
    pub const RADIUS: f32 = 0.5;
    pub const TEXEL: f32 = 0.0001;
    pub const SCROLL: f32 = 0.025;
    pub const FADE: f32 = 12.;
    pub const DOT_RADIUS: f32 = 2.;
    pub const DOT_MIN_SIZE: f32 = 0.0075;
    pub const DOT_MAX_SIZE: f32 = 20.;
    pub const DOT_MATERIAL: &str = "particle\\particle_glow_05_additive_noz_minsize.vmt";
}
#[derive(Resource)]
pub struct LaserMaterials {
    beam: Handle<crate::particle_sprite::SpriteMaterial>,
    dot: Handle<crate::particle_sprite::SpriteMaterial>,
}
/// One survivor's third-person laser part (rope or dot).
#[derive(Component)]
pub struct ThirdPersonLaser {
    actor: Entity,
    dot: bool,
}
/// The rope's per-point alpha: noise, replaced near either end.
pub(crate) fn third_person_beam_alpha(from_start: f32, from_end: f32, noise: f32) -> f32 {
    let mut alpha = 0.5 + 0.5 * noise;
    if from_start <= tp::FADE {
        alpha = from_start / tp::FADE;
    }
    if from_end <= tp::FADE {
        alpha = from_end / tp::FADE;
    }
    alpha
}
#[allow(clippy::too_many_arguments)]
pub fn third_person_lasers(
    mut commands: Commands,
    squad: Res<crate::game_state::Squad>,
    frontend: Res<crate::game_menu::Frontend>,
    collision: Res<crate::collision::Collision>,
    library: Res<crate::l4d2r_animation::AnimationLibrary>,
    playback: Res<crate::l4d2r_animation::PlaybackState>,
    (time, noise, materials): (Res<Time>, Option<Res<LaserNoise>>, Option<Res<LaserMaterials>>),
    camera: Single<&GlobalTransform, With<crate::viewer::GameCamera>>,
    actors: Query<(Entity, &crate::game::CompanionActor, &GlobalTransform)>,
    guns: Query<(&crate::game::CompanionGun, &crate::l4d2r_animation::AnimatedDraw, &ChildOf)>,
    mut lasers: Query<(Entity, &ThirdPersonLaser, &Mesh3d, &mut Visibility)>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    use crate::collision::UNIT;
    let Some(materials) = materials else {
        return;
    };
    let sample = |p: Vec3| {
        noise.as_ref().and_then(|n| n.0.as_ref()).map_or(0., |n| n.sample((source(p) * 0.1).to_array()))
    };
    let eye = camera.translation();
    let mut drawn = vec![];
    for (actor, index, root) in &actors {
        let Some(member) = squad.0.get(index.0) else {
            continue;
        };
        let s = &member.state;
        // Primary slot with the laser upgrade, not reloading or shoving.
        if !frontend.playing() || s.dead || s.slot != 1 || !s.gun().laser || s.reload > 0. || s.shove > 0. {
            continue;
        }
        let Some((_, draw, _)) = guns.iter().find(|(g, _, parent)| parent.parent() == actor && g.0 == s.gun().class) else {
            continue;
        };
        let Some((origin, _, up)) =
            library.merged_attachment_frame(&member.model, &draw.model, actor, root, &playback, "flashlight")
        else {
            continue;
        };
        let hit = collision.trace(origin, origin + up * tp::RANGE * UNIT, Vec3::ZERO);
        let end = origin + up * tp::RANGE * UNIT * hit.fraction;
        drawn.push(actor);
        let length = (end - origin).length() / UNIT;
        let mut positions = vec![];
        let mut uvs = vec![];
        let mut colors = vec![];
        for i in 0..tp::POINTS {
            let f = i as f32 / (tp::POINTS - 1) as f32;
            let p = origin.lerp(end, f);
            let side = up.cross(eye - p).normalize_or_zero() * tp::RADIUS * UNIT;
            let v = f * length * tp::TEXEL + time.elapsed_secs() * tp::SCROLL;
            positions.push((p - side).to_array());
            positions.push((p + side).to_array());
            uvs.extend([[0., v], [1., v]]);
            let alpha = third_person_beam_alpha(f * length, (1. - f) * length, sample(p));
            colors.extend([[1., 0., 0., alpha]; 2]);
        }
        let beam = strip_mesh(positions, uvs, colors);
        // Visibility proxy: the dot shows when the camera sees its point
        // (retail measures the visible fraction of a radius-2 sprite).
        let toward = (eye - end).normalize_or_zero() * tp::DOT_RADIUS * UNIT;
        let seen = hit.fraction < 1. && collision.trace(end + toward, eye, Vec3::ZERO).fraction >= 1.;
        let distance = (end - eye).length() / UNIT;
        let radius = tp::DOT_RADIUS.clamp(tp::DOT_MIN_SIZE * distance, tp::DOT_MAX_SIZE * distance.max(1.)) * UNIT;
        let right = camera.right().as_vec3() * radius;
        let upv = camera.up().as_vec3() * radius;
        let alpha = 0.75 + 0.25 * sample(end);
        let dot = strip_mesh(
            [end - right - upv, end + right - upv, end - right + upv, end + right + upv].iter().map(|p| p.to_array()).collect(),
            vec![[0., 1.], [1., 1.], [0., 0.], [1., 0.]],
            vec![[0.5, 0., 0., alpha]; 4],
        );
        let mut found = [false; 2];
        for (_, laser, mesh, mut visibility) in lasers.iter_mut().filter(|l| l.1.actor == actor) {
            found[laser.dot as usize] = true;
            if let Some(mut m) = meshes.get_mut(&mesh.0) {
                *m = if laser.dot { dot.clone() } else { beam.clone() };
            }
            *visibility = if laser.dot && !seen { Visibility::Hidden } else { Visibility::Inherited };
        }
        for (is_dot, mesh) in [(false, beam), (true, dot)] {
            if found[is_dot as usize] {
                continue;
            }
            commands.spawn((
                ThirdPersonLaser { actor, dot: is_dot },
                Mesh3d(meshes.add(mesh)),
                MeshMaterial3d(if is_dot { materials.dot.clone() } else { materials.beam.clone() }),
                Transform::default(),
                if is_dot && !seen { Visibility::Hidden } else { Visibility::Inherited },
                bevy::camera::visibility::NoFrustumCulling,
                bevy::light::NotShadowCaster,
            ));
        }
    }
    for (entity, laser, ..) in &lasers {
        if !drawn.contains(&laser.actor) {
            commands.entity(entity).despawn();
        }
    }
}
/// SimulateLaserSight's per-shot kick: (shot serial, kickMod).
#[derive(Default)]
pub struct LaserKick(u64, f32, u64);
/// Source vector helpers: Bevy is Y-up metres, Source Z-up units.
fn source(v: Vec3) -> Vec3 {
    Vec3::new(v.x, -v.z, v.y) / crate::collision::UNIT
}
fn bevy_point(v: Vec3) -> Vec3 {
    Vec3::new(v.x, v.z, -v.y) * crate::collision::UNIT
}
/// The dot's aim: (trace start, trace end, dot hidden) in Source units,
/// after the eye blend, the shot kick and the aim-error wobble. A gun more
/// than the 0.03 epsilon off the eye hides the dot and keeps eyeRatio 1.
pub(crate) fn laser_aim(
    eye: Vec3,
    eye_forward: Vec3,
    origin: Vec3,
    forward: Vec3,
    kick_mod: f32,
    aim_error: f32,
    time: f32,
) -> (Vec3, Vec3, bool) {
    let off = forward.dot(eye_forward);
    const EPSILON: f32 = 0.03;
    const MAX_OFF_RATIO: f32 = 0.5;
    let hide = off + EPSILON < 1.;
    let ratio = if hide { 1. } else { (1.15 * (1. - MAX_OFF_RATIO * ((1. - off) / EPSILON))).min(1.) };
    let start = eye * ratio + origin * (1. - ratio);
    let mut end = start + (eye_forward * ratio + forward * (1. - ratio)) * fp::RANGE;
    let expected = start + eye_forward * fp::RANGE;
    let mut kick = expected - end;
    kick.z = 0.;
    end += kick * kick_mod;
    let x = (3.98 * time).sin();
    let y = 0.5 * ((2.18 * time).sin() + (3.33 * time).cos());
    let z = (4.43 * time).cos();
    let scale = 0.001 * (end - start).length();
    end += Vec3::new(x, y, z) * aim_error * scale;
    (start, end, hide)
}
pub fn laser(
    state: Res<Match>,
    rules: Res<Rules>,
    frontend: Res<crate::game_menu::Frontend>,
    logic: Res<crate::l4d2r_cinematic::MapLogic>,
    collision: Res<crate::collision::Collision>,
    library: Res<crate::l4d2r_animation::AnimationLibrary>,
    playback: Res<crate::l4d2r_animation::PlaybackState>,
    roots: Query<(Entity, &crate::game::HeldWeapon, &GlobalTransform)>,
    body: Single<&crate::game::Body>,
    cameras: (
        Single<(&GlobalTransform, &Projection), With<crate::viewer::GameCamera>>,
        Single<&Projection, With<crate::game::ViewCamera>>,
    ),
    (time, mut meshes, mut kick, noise): (Res<Time>, ResMut<Assets<Mesh>>, Local<LaserKick>, Option<Res<LaserNoise>>),
    mut beam: Query<(&Mesh3d, &mut Visibility), (With<Beam>, Without<Dot>)>,
    mut dot: Query<(&Mesh3d, &mut Visibility), (With<Dot>, Without<Beam>)>,
) {
    use crate::collision::UNIT;
    let Some((beam_mesh, mut bv)) = beam.iter_mut().next() else {
        return;
    };
    let Some((dot_mesh, mut dv)) = dot.iter_mut().next() else {
        return;
    };
    *bv = Visibility::Hidden;
    *dv = Visibility::Hidden;
    // A new shot: kickMod = RandomFloat(0, 2), else it decays by the frame
    // time (tracked even while hidden, like the static in retail).
    let dt = time.delta_secs();
    if kick.0 != state.shot_serial {
        kick.0 = state.shot_serial;
        // Deterministic stand-in for the client's random stream.
        kick.2 = kick.2.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        kick.1 = ((kick.2 >> 33) as f32 / (1u64 << 31) as f32) * 2.;
    } else {
        kick.1 *= 1. - dt;
    }
    let enabled = frontend.playing()
        && !logic.active
        && !state.dead
        && !state.infected
        && !state.survivor_third_person()
        && state.slot == 1
        && state.gun().laser;
    if !enabled {
        return;
    }
    let w = rules.weapons.get(state.held_class()).unwrap_or(&rules.pistol);
    let Some((id, _, root)) = roots.iter().find(|(_, h, _)| h.0 == w.class) else {
        return;
    };
    let Some((origin, forward, _)) = library
        .attachment_frame(&w.view_model, id, root, &playback, "flashlight")
        .or_else(|| library.muzzle(&w.view_model, id, root, &playback, false))
    else {
        return;
    };
    // View model effect: drawn with the view model's FOV. The world camera
    // reproduces it by scaling camera-space x and y by tan(world/2) /
    // tan(view/2) (FormatViewModelAttachment's factor).
    let (camera, world_projection) = *cameras.0;
    let ratio = match (world_projection, &*cameras.1) {
        (Projection::Perspective(world), Projection::Perspective(view)) => (world.fov * 0.5).tan() / (view.fov * 0.5).tan(),
        _ => 1.,
    };
    let to_view = camera.affine().inverse();
    let squash = |p: Vec3| {
        let mut local = to_view.transform_point3(p);
        local.x *= ratio;
        local.y *= ratio;
        camera.transform_point(local)
    };
    let eye_point = camera.translation();
    // The dot: the eye-blended trace along the bullet path (MASK_SHOT).
    let eye = body.feet + Vec3::Y * body.stance.eye();
    let eye_forward = crate::ballistics::punched(
        Quat::from_euler(EulerRot::YXZ, body.yaw, body.pitch, 0.) * Vec3::NEG_Z,
        state.view_punch,
    );
    let aim_error = state.accuracy_bloom + 0.2 * w.scatter.length();
    let (start, finish, mut hide_dot) = laser_aim(
        source(eye),
        source(eye_forward).normalize_or_zero(),
        source(squash(origin)),
        source(forward).normalize_or_zero(),
        kick.1,
        aim_error,
        time.elapsed_secs(),
    );
    let (start, finish) = (bevy_point(start), bevy_point(finish));
    let hit = collision.trace(start, finish, Vec3::ZERO);
    let mut beam_length = fp::BEAM_LENGTH;
    // A short trace while running up a steep slope hides the dot.
    let ground = collision.trace(body.feet + Vec3::Y * 32. * UNIT, body.feet - Vec3::Y * 32. * UNIT, Vec3::ZERO);
    let speed = (body.velocity * Vec3::new(1., 0., 1.)).length() / UNIT;
    if ground.fraction < 1. && ground.normal.y < 0.85 && speed > 1.05 * 150. && hit.fraction * fp::RANGE < 196. {
        hide_dot = true;
    } else {
        if hit.start_solid {
            // CP3 = the start: no beam at all.
            hide_dot = true;
            beam_length = 0.;
        }
        // !tr.DidHit() || tr.surface.flags & SURF_SKY (0x4).
        let sky = hit.fraction < 1.
            && collision
                .source_ray(source(start).to_array(), source(finish).to_array(), l4d2r_game_core::trace::MASK_SHOT, true)
                .and_then(|(_, _, texinfo, _)| texinfo)
                .and_then(|id| logic.world.bsp.texinfo.get(id))
                .is_some_and(|info| info.flags & 0x4 != 0);
        if hit.fraction >= 1. || sky {
            hide_dot = true;
        }
    }
    // Beam: CP1 -> CP3, 16 path points with alpha 1 - d / 32, at the view
    // model attachment as drawn in the view model pass.
    if beam_length > 0. {
        let end = origin + forward * beam_length * UNIT;
        let mut positions = vec![];
        let mut uvs = vec![];
        let mut colors = vec![];
        for i in 0..fp::BEAM_POINTS {
            let f = i as f32 / (fp::BEAM_POINTS - 1) as f32;
            let p = origin.lerp(end, f);
            let side = forward.cross(eye_point - p).normalize_or_zero() * fp::BEAM_RADIUS * UNIT;
            let v = f * beam_length * fp::BEAM_TEXEL;
            positions.push((p - side).to_array());
            positions.push((p + side).to_array());
            uvs.extend([[0., v], [1., v]]);
            colors.extend([[1., 0., 0., 1. - f]; 2]);
        }
        if let Some(mut mesh) = meshes.get_mut(&beam_mesh.0) {
            *mesh = strip_mesh(positions, uvs, colors);
        }
        *bv = Visibility::Inherited;
    }
    // A hidden dot sits on CP1, where its distance remap (1..4 units) makes
    // it transparent.
    if hide_dot {
        return;
    }
    let point = start + (finish - start) * hit.fraction;
    let alpha = noise
        .as_ref()
        .and_then(|n| n.0.as_ref())
        .map_or(1., |n| 0.75 + 0.25 * n.sample((source(point) * 0.1).to_array()));
    // SpriteCard: radius clamped to [min, max] x the eye distance; drawn with
    // the view model FOV like the rest of the effect.
    let distance = (point - eye_point).length() / UNIT;
    let radius = fp::DOT_RADIUS.clamp(fp::DOT_MIN_SIZE * distance, fp::DOT_MAX_SIZE * distance) * UNIT;
    let right = camera.right().as_vec3() * radius;
    let up = camera.up().as_vec3() * radius;
    let center = squash(point);
    let corners = [center - right - up, center + right - up, center - right + up, center + right + up];
    let c = fp::DOT_COLOR;
    if let Some(mut mesh) = meshes.get_mut(&dot_mesh.0) {
        *mesh = strip_mesh(corners.iter().map(|p| p.to_array()).collect(), vec![[0., 1.], [1., 1.], [0., 0.], [1., 0.]], vec![[c, 0., 0., alpha]; 4]);
    }
    *dv = Visibility::Inherited;
}
pub fn update(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut state: ResMut<Match>,
    mut input: ResMut<crate::game::Input>,
    body: Single<&crate::game::Body>,
    rules: Res<Rules>,
    collision: Res<crate::collision::Collision>,
    models: Option<Res<crate::viewer::RenderModels>>,
    meshes: Option<Res<Assets<Mesh>>>,
    mut squad: ResMut<crate::game_state::Squad>,
    mut packs: Query<(Entity, &crate::game::Pickup, &mut Claims), Without<crate::game::Taken>>,
    mut enemies: Query<(
        Entity,
        &Transform,
        &mut crate::game::Enemy,
        Option<&mut Burn>,
    )>,
    mut fx: ResMut<Effects>,
    mut logic: Option<ResMut<crate::l4d2r_cinematic::MapLogic>>,
) {
    if state.paused || logic.as_ref().is_some_and(|l| l.active) {
        return;
    }
    let dt = time.delta_secs();
    for (id, t, mut enemy, burn) in &mut enemies {
        let Some(mut burn) = burn else {
            continue;
        };
        if enemy.health > 0. && burn.0 > 0. {
            if !crate::special_infected::tank::burns_by_duration(&enemy.model) {
                enemy.health -= 80. * dt;
            }
            enemy.burning = burn.0;
            if enemy.health <= 0. {
                enemy.record_death(crate::infected_death::Cause::Fire, t, Vec3::ZERO, 1.);
                enemy.corpse_time = 12.;
                state.kills += 1;
            }
        }
        burn.0 -= dt;
        if burn.0 <= 0. || enemy.health <= 0. {
            commands.entity(id).remove::<Burn>();
        }
    }
    for (entity, pickup, mut claims) in &mut packs {
        let kind = if pickup.class.ends_with("incendiary") {
            Kind::Incendiary
        } else {
            Kind::Explosive
        };
        for (i, member) in squad.0.iter_mut().enumerate().take(3) {
            if !member.state.dead
                && !member.state.incap
                && member.position.distance(pickup.origin) < 2.
                && collision
                    .sight_trace(member.position + Vec3::Y, pickup.origin + Vec3::Y * 0.12)
                    .fraction
                    > 0.98
            {
                claim(&mut member.state, &rules, &mut claims, i + 1, kind);
            }
        }
        if claims.0.iter().all(|v| *v) {
            commands
                .entity(entity)
                .insert((crate::game::Taken, Visibility::Hidden));
        }
    }
    if !state.dead && !state.incap && !state.infected && !state.pinned && state.slot == 4 {
        if let Some(kind) = state.upgrade_pack {
            state.hint = "Hold left mouse to deploy special ammunition".into();
            if input.fire
                || input.fire_held
                || std::env::args().any(|a| a == "--capture-deploy-upgrade")
            {
                input.fire = false;
                if state.medical_kind != 9 {
                    state.medical_kind = 9;
                    state.action = 1.9;
                    state.action_total = 1.9;
                    state.item_use_serial = state.item_use_serial.wrapping_add(1);
                }
                state.action -= dt;
                if state.action <= 0. {
                    let direction = Quat::from_rotation_y(body.yaw) * Vec3::NEG_Z;
                    let p = body.feet + direction * 0.6;
                    let entity = crate::loot::drop_item(
                        &mut commands,
                        models.as_deref(),
                        meshes.as_deref(),
                        &rules,
                        &collision,
                        kind.floor_class(),
                        p,
                        None,
                    );
                    commands.entity(entity).insert(Claims::default());
                    state.upgrade_pack = None;
                    state.medical_kind = 0;
                    state.slot = if state.primary.is_some() { 1 } else { 2 };
                }
            } else {
                state.action = 0.;
                state.medical_kind = 0;
            }
            if state.upgrade_pack.is_none() {
                input.fire_held = false;
            }
        }
    } else if state.medical_kind == 9 {
        state.action = 0.;
        state.medical_kind = 0;
    }
    let hits = std::mem::take(&mut fx.hits);
    for (kind, position) in hits.iter().filter(|(kind, _)| *kind == Kind::Explosive) {
        let _ = kind;
        for (_, t, mut enemy, _) in &mut enemies {
            let center = t.translation + Vec3::Y * 0.9;
            let distance = center.distance(*position);
            if enemy.health > 0.
                && distance < 1.5
                && collision
                    .sight_trace(*position + Vec3::Y * 0.03, center)
                    .fraction
                    >= 0.98
            {
                enemy.health -= 20. * (1. - distance / 1.5);
                enemy.reaction = 1;
                enemy.attack = 0.4;
                if enemy.health <= 0. {
                    enemy.record_death(
                        crate::infected_death::Cause::Explosion,
                        t,
                        center - *position,
                        1.,
                    );
                    enemy.corpse_time = 12.;
                    state.kills += 1;
                }
            }
        }
    }
    if let Some(logic) = logic.as_mut() {
        let now = logic.world.time;
        fx.clocks.retain(|(id, until)| {
            if now >= *until {
                if let Some(e) = logic.world.ents.get_mut(*id) {
                    e.kind = l4d2r_game_core::entities::Kind::Particle {
                        active: false,
                        started: now,
                    };
                }
                false
            } else {
                true
            }
        });
        for (kind, position) in hits.into_iter().take(32) {
            let slot = fx.cursor % 8;
            fx.cursor += 1;
            if let Some(&id) = logic
                .world
                .find(&format!("__upgrade_{}_{slot}", kind.floor_class()))
                .first()
            {
                logic.world.ents[id].me.origin =
                    l4d2r_math::Vec3::new(position.x, -position.z, position.y) / 0.0254;
                logic.world.ents[id].kind = l4d2r_game_core::entities::Kind::Particle {
                    active: true,
                    started: now,
                };
                fx.clocks.retain(|(old, _)| *old != id);
                fx.clocks.push((id, now + 0.1));
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn third_person_laser_fades_within_twelve_units_of_each_end() {
        assert_eq!(third_person_beam_alpha(0., 500., 0.4), 0.);
        assert_eq!(third_person_beam_alpha(6., 500., 0.4), 0.5);
        assert_eq!(third_person_beam_alpha(250., 250., 0.4), 0.7);
        assert_eq!(third_person_beam_alpha(497., 3., 0.4), 0.25);
    }
    #[test]
    fn laser_dot_follows_simulate_laser_sight_eye_blend() {
        let eye = Vec3::new(0., 0., 64.);
        let forward = Vec3::X;
        // Gun aligned with the eye: ratio = min(1.15, 1) = 1, so the dot
        // trace starts at the eye and runs 200000 units along the view.
        let (start, end, hidden) = laser_aim(eye, forward, Vec3::new(10., -5., 58.), forward, 0., 0., 0.);
        assert!(!hidden);
        assert!(start.distance(eye) < 1e-3);
        assert!(end.distance(eye + forward * 200000.) < 1.);
        // More than the 0.03 epsilon off the eye hides only the dot; the
        // trace keeps eyeRatio 1 (straight from the eye).
        let off = Vec3::new(0.95, 0.312, 0.).normalize();
        let (start, end, hidden) = laser_aim(eye, forward, Vec3::ZERO, off, 0., 0., 0.);
        assert!(hidden && start.distance(eye) < 1e-3 && end.distance(eye + forward * 200000.) < 1.);
        // Halfway into the epsilon: ratio = 1.15 x (1 - 0.5 x 0.5) = 0.8625.
        let half = Vec3::new(0.985, (1. - 0.985f32 * 0.985).sqrt(), 0.);
        let gun = Vec3::new(0., -20., 64.);
        let (start, _, _) = laser_aim(eye, forward, gun, half, 0., 0., 0.);
        let ratio = 1.15 * (1. - 0.5 * ((1. - half.dot(forward)) / 0.03));
        assert!(start.distance(eye * ratio + gun * (1. - ratio)) < 1e-2);
        // Aim error wobble: (spread) x 0.001 x length, phase from time.
        let (_, wobbled, _) = laser_aim(eye, forward, eye, forward, 0., 2., 1.);
        let w = Vec3::new(3.98f32.sin(), 0.5 * (2.18f32.sin() + 3.33f32.cos()), 4.43f32.cos());
        assert!(wobbled.distance(eye + forward * 200000. + w * 2. * 200.) < 1.);
    }
    #[test]
    fn restart_keeps_pooled_upgrade_emitters_and_clears_their_activity() {
        let root =
            std::path::Path::new("C:/Program Files (x86)/Steam/steamapps/common/Left 4 Dead 2");
        if !root.exists() {
            return;
        }
        let path = std::path::Path::new("maps/rewrite_lab.bsp");
        let mut logic = crate::l4d2r_cinematic::MapLogic::load(root, path, true).unwrap();
        prepare(&mut logic.world);
        let name = "__upgrade_upgrade_ammo_explosive_0";
        let id = logic.world.find(name)[0];
        logic.world.ents[id].kind = l4d2r_game_core::entities::Kind::Particle {
            active: true,
            started: 1.,
        };
        logic.restart();
        assert_eq!(logic.world.find(name)[0], id);
        assert!(matches!(
            logic.world.ents[id].kind,
            l4d2r_game_core::entities::Kind::Particle { active: false, .. }
        ));
    }
    #[test]
    fn one_magazine_then_normal_rounds_and_laser_persists() {
        let w = crate::game_state::tests_weapon();
        let mut rules = Rules {
            pistol: w.clone(),
            weapons: Default::default(),
        };
        let mut primary = w.clone();
        primary.class = "weapon_rifle".into();
        primary.clip = 50;
        rules.weapons.insert(primary.class.clone(), primary);
        let mut state = Match::new(&w);
        state.primary = Some(Gun {
            class: "weapon_rifle".into(),
            ammo: 7,
            reserve: 200,
            laser: true,
            ammo_upgrade: None,
            upgraded_rounds: 0,
        });
        for kind in [Kind::Incendiary, Kind::Explosive] {
            let mut claims = Claims::default();
            assert!(claim(&mut state, &rules, &mut claims, 0, kind));
            assert!(!claim(&mut state, &rules, &mut claims, 0, kind));
            let gun = state.primary.as_mut().unwrap();
            for _ in 0..50 {
                assert_eq!(take_round(gun), Some(kind));
            }
            assert_eq!(take_round(gun), None);
            assert!(gun.laser);
            assert_eq!(gun.reserve, 200);
        }
    }
}
