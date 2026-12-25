//! Throwable lifecycle over native models, PCF effects, sounds and collision.
//! Ballistics/contact response are local approximations, not IVP/VPhysics parity.
use crate::{
    campaign_settings::{Difficulty, SessionSettings},
    collision::{Collision, EYE, UNIT},
    game::{Body, Enemy, Input},
    game_state::{Match, Rules},
    l4d2r_animation::AnimationLibrary,
    viewer::RenderModels,
};
use bevy::{camera::visibility::RenderLayers, prelude::*};
use l4d2r_game_core::{
    entities::{DamageKind, Ent, EntityWorld, Kind as EntityKind},
    mapents::MapEnt,
};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Molotov,
    Pipe,
    Bile,
    Launcher,
}
impl Kind {
    pub fn parse(class: &str) -> Option<Self> {
        match class {
            "weapon_molotov" => Some(Self::Molotov),
            "weapon_pipe_bomb" => Some(Self::Pipe),
            "weapon_vomitjar" => Some(Self::Bile),
            _ => None,
        }
    }
    fn index(self) -> usize {
        match self {
            Self::Molotov => 0,
            Self::Pipe => 1,
            Self::Bile => 2,
            Self::Launcher => 3,
        }
    }
}
const FX: [&str; 9] = [
    "molotov_groundfire_low",
    "weapon_pipebomb",
    "vomit_jar",
    "weapon_grenadelauncher",
    "weapon_grenadelauncher_dirt",
    "weapon_grenadelauncher_water",
    "weapon_grenadelauncher_water_splash",
    "weapon_grenadelauncher_trail",
    // C_EntityFlame::CreateEffect (not the cheap gib effect).
    "burning_character",
];
const FX_ENTITY_FLAME: usize = 8;
const FX_LAUNCHER_DIRT: usize = 4;
const FX_LAUNCHER_WATER: usize = 5;
const FX_LAUNCHER_SPLASH: usize = 6;
const FX_LAUNCHER_TRAIL: usize = 7;
pub(crate) const LAUNCHER_TRAIL_PREFIX: &str = "__rewrite_launcher_trail_";
const SURF_SKY: i32 = 0x4;

fn launcher_kicks_up_dirt(material: u8) -> bool {
    // L4D game material codes: dirt, mud, leaves (not metal or vent).
    matches!(material, b'D' | b'K' | b'O')
}
fn launcher_self_damage(distance: f32, difficulty: Difficulty, versus: bool) -> f32 {
    let friendly = match difficulty {
        Difficulty::Easy => 0.,
        Difficulty::Normal => 0.1,
        Difficulty::Advanced => 0.3,
        Difficulty::Expert => 0.5,
    };
    let self_scale = if versus { 0.65 } else { 0.12 };
    (400. * (1. - distance / LAUNCHER_RADIUS).clamp(0., 1.) * friendly * self_scale).floor()
}

// The particle origin can sit on the ground or water surface, independently
// from the projectile origin used for damage and positional audio.
fn launcher_effects(
    collision: &Collision, position: Vec3,
) -> [(usize, Vec3); 2] {
    use l4d2r_game_core::trace::{CONTENTS_GRATE, CONTENTS_HITBOX, MASK_SHOT};
    const LIQUID: u32 = 0x10 | 0x20; // CONTENTS_SLIME | CONTENTS_WATER
    let start = (Vec3::new(position.x, -position.z, position.y) / UNIT).to_array();
    let mut bottom = start;
    bottom[2] -= 128.;
    let floor = collision.source_ray(start, bottom, (MASK_SHOT & !CONTENTS_HITBOX) | CONTENTS_GRATE, true);
    let render_pos = |p: [f32; 3]| Vec3::new(p[0], p[2], -p[1]) * UNIT;
    let floor_pos = floor.map_or(bottom, |(_, p, _, _)| p);
    if collision.source_point_contents(floor_pos, LIQUID) != 0 {
        let mut top = start;
        top[2] += 512.;
        if let Some((fraction, surface, _, false)) =
            collision.source_ray(top, floor_pos, LIQUID, false)
            && fraction < 1.
        {
            let p = render_pos(surface);
            return [(FX_LAUNCHER_WATER, p), (FX_LAUNCHER_SPLASH, p)];
        }
        return [(FX_LAUNCHER_WATER, render_pos(floor_pos)), (usize::MAX, position)];
    }
    let mut result = (Kind::Launcher.index(), position);
    if let Some((fraction, p, Some(texinfo), false)) = floor
        && fraction < 1.
    {
        let material = crate::bullet_penetration::world_material(texinfo);
        if material != 0 {
            result.1 = render_pos(p);
            if launcher_kicks_up_dirt(material) {
                result.0 = FX_LAUNCHER_DIRT;
            }
        }
    }
    [result, (usize::MAX, position)]
}

pub(crate) const LAUNCHER_ROUND_MODEL: &str = "models/w_models/weapons/w_he_grenade.mdl";
// Bound leaked or out-of-map rounds by the Source entity coordinate range,
// not by elapsed flight time: retail can fly past the base grenade timer.
const LAUNCHER_WORLD_LIMIT: f32 = 16_384. * UNIT;
const LAUNCHER_HULL: f32 = 1.25 * UNIT;
const LAUNCHER_RADIUS: f32 = 180. * UNIT;
const LAUNCHER_STUMBLE: f32 = 250. * UNIT;
const POOL: usize = 8;
fn fx_target(slot: usize, effect: usize) -> String {
    if effect == FX_LAUNCHER_TRAIL {
        format!("{LAUNCHER_TRAIL_PREFIX}{slot}")
    } else {
        format!("__rewrite_throw_fx_{slot}_{effect}")
    }
}
pub fn prepare(world: &mut EntityWorld) {
    for slot in 0..POOL {
        for (kind, fx) in FX.iter().enumerate() {
            let name = fx_target(slot, kind);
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
                        ("effect_name".into(), fx.to_string()),
                    ]),
                },
                conns: vec![],
                kind: EntityKind::Particle {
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
// Retail gameplay presentation: the virtual pipe bomb's siren begins on spawn
// and progressively accelerates. Use absolute simulation deadlines so fixed
// update rounding never accumulates into a slower cadence.
#[derive(Default)]
struct PipeBeepClock {
    count: u32,
    next: f64,
}
impl PipeBeepClock {
    fn due(&mut self, age: f32) -> bool {
        if age + 0.0001 >= PIPE_FUSE || f64::from(age) + 0.0001 < self.next {
            return false;
        }
        self.count += 1;
        self.next += (0.5 - f64::from(self.count) * 0.025).max(0.1);
        true
    }
}
const PIPE_FUSE: f32 = 6.;

#[derive(Component)]
pub struct Projectile {
    pub kind: Kind,
    pub velocity: Vec3,
    pub age: f32,
    beep: PipeBeepClock,
    upgrade: Option<crate::upgrades::Kind>,
    trail: Option<usize>,
}
struct Patch {
    kind: Kind,
    position: Vec3,
    left: f32,
    fx: usize,
    /// CInferno's 0.2 s damage timer.
    burn_clock: f32,
}
#[derive(Resource, Default)]
pub struct Projectiles {
    patches: Vec<Patch>,
    /// Burning fuel barrel -> its entity flame's particle slot.
    flames: Vec<(usize, usize)>,
    pub(crate) biled: Vec<(Entity, Vec3, f32)>,
    pipes: Vec<Vec3>,
    epoch: f32,
    pub thrown: u32,
    pub impacts: u32,
}
impl Projectiles {
    /// CDirector::IsActivePipeBombInPlay.
    pub fn pipe_bomb_active(&self) -> bool {
        !self.pipes.is_empty()
    }
    pub fn attraction(
        &self,
        position: Vec3,
        self_id: Entity,
        ignore_pipe: bool,
        ignore_bile: bool,
    ) -> Option<(Vec3, Option<Entity>)> {
        self.pipes
            .iter()
            .filter(|_| !ignore_pipe)
            .copied()
            .map(|p| (p, None))
            .chain(
                self.patches
                    .iter()
                    .filter(|p| p.kind == Kind::Bile && !ignore_bile)
                    .map(|p| (p.position, None)),
            )
            .chain(
                self.biled
                    .iter()
                    .filter(|(id, _, _)| *id != self_id && !ignore_bile)
                    .map(|(id, p, _)| (*p, Some(*id))),
            )
            .filter(|(p, _)| p.distance(position) < 30.)
            .min_by(|a, b| {
                a.0.distance_squared(position)
                    .total_cmp(&b.0.distance_squared(position))
            })
    }
}
pub fn controls(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut state: ResMut<Match>,
    input: Res<Input>,
    body: Single<&Body>,
    rules: Res<Rules>,
    models: Res<RenderModels>,
    animations: Res<AnimationLibrary>,
    collision: Res<Collision>,
    mut data: ResMut<Projectiles>,
    mut sounds: ResMut<crate::game_audio::Queue>,
) {
    if state.infected || state.paused || state.dead || state.incap {
        return;
    }
    // A pinned survivor cannot throw; a pull in progress is dropped.
    if state.pinned {
        state.throw_stage = 0;
        state.throw_class = None;
        return;
    }
    if state.slot != 3 {
        state.throw_stage = 0;
        state.throw_class = None;
        return;
    }
    let auto = std::env::args().any(|a| a == "--lab-capture-throw");
    let held = if auto {
        state.elapsed > 0.7 && state.elapsed < 1.7
    } else {
        input.throw_held
    };
    let class = state.held_class().to_string();
    let Some(kind) = Kind::parse(&class) else {
        return;
    };
    let Some(weapon) = rules.weapons.get(&class) else {
        return;
    };
    if state.throw_stage == 0 && held {
        state.throw_stage = 1;
        state.throw_clock = animations.duration(&weapon.view_model, &["ACT_VM_PULLPIN"]);
    } else if state.throw_stage == 1 {
        state.throw_clock -= time.delta_secs();
        if state.throw_clock <= 0. {
            state.throw_stage = 2;
        }
    }
    if state.throw_stage == 2 && !held {
        if let Some(class) = state.throwable.take() {
            state.throw_class = Some(class);
            state.throw_stage = 3;
            state.throw_clock = animations.duration(&weapon.view_model, &["ACT_VM_THROW"]);
            let rotation = Quat::from_euler(EulerRot::YXZ, body.yaw, body.pitch, 0.);
            let forward = rotation * Vec3::NEG_Z;
            let eye = body.feet + Vec3::Y * EYE;
            let end = eye + forward * 0.4;
            let hit = collision.physics_trace(eye, end, Vec3::splat(0.055));
            let position = eye + (end - eye) * hit.fraction;
            let root = commands
                .spawn((
                    Transform::from_translation(position),
                    Visibility::Inherited,
                    Projectile {
                        kind,
                        velocity: forward * (750. * UNIT) + Vec3::Y * (200. * UNIT) + body.velocity,
                        age: 0.,
                        beep: PipeBeepClock::default(),
                        upgrade: None,
                        trail: None,
                    },
                ))
                .id();
            if let Some(handles) = models.0.get(&(weapon.model.clone(), 0, 0)) {
                for (mesh, material) in handles {
                    commands.spawn((
                        Mesh3d(mesh.clone()),
                        MeshMaterial3d(material.clone()),
                        crate::viewer::DynamicModelLighting::default(),
                        Transform::default(),
                        RenderLayers::layer(1),
                        ChildOf(root),
                    ));
                }
            }
            if kind == Kind::Molotov {
                sounds.play("Molotov.Throw", None);
            }
            data.thrown += 1;
            println!("Throwable released: {kind:?}; count={}", data.thrown);
        }
    } else if state.throw_stage == 3 {
        state.throw_clock -= time.delta_secs();
        if state.throw_clock <= 0. {
            state.throw_stage = 0;
            state.throw_class = None;
            state.slot = 2;
        }
    }
}
/// Native-game launch parameters. Shot-serial spread is deterministic but
/// does not reproduce the Source random stream.
pub(crate) fn launch_grenade(
    commands: &mut Commands,
    collision: &Collision,
    models: Option<&RenderModels>,
    eye: Vec3,
    rotation: Quat,
    serial: u64,
    upgrade: Option<crate::upgrades::Kind>,
) {
    let (forward, right, up) = (
        rotation * Vec3::NEG_Z,
        rotation * Vec3::X,
        rotation * Vec3::Y,
    );
    let muzzle = eye + (forward * 16. + right * 4.) * UNIT;
    let trace = collision.trace(eye, muzzle, Vec3::splat(8. * UNIT));
    if trace.start_solid {
        return;
    }
    let variance = |seed: u64| {
        let hash = seed.wrapping_add(1).wrapping_mul(0x9E3779B97F4A7C15);
        ((hash >> 48) as f32 / 65535. * 20.) - 10.
    };
    let root = commands
        .spawn((
            Transform::from_translation(eye.lerp(muzzle, trace.fraction)).with_rotation(rotation),
            Visibility::Hidden,
            Projectile {
                kind: Kind::Launcher,
                velocity: (forward * 1200.
                    + up * (100. + variance(serial ^ 313))
                    + right * variance(serial))
                    * UNIT,
                age: 0.,
                beep: PipeBeepClock::default(),
                upgrade,
                trail: None,
            },
        ))
        .id();
    if let Some(handles) = models.and_then(|m| m.0.get(&(LAUNCHER_ROUND_MODEL.to_owned(), 0, 0))) {
        for (mesh, material) in handles {
            commands.spawn((
                Mesh3d(mesh.clone()),
                MeshMaterial3d(material.clone()),
                crate::viewer::DynamicModelLighting::default(),
                Transform::default(),
                RenderLayers::layer(1),
                ChildOf(root),
            ));
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LauncherFlight {
    Flying,
    Impact,
    Remove,
}

fn launcher_flight(position: Vec3, hit: bool, sky: bool) -> LauncherFlight {
    if !position.is_finite()
        || position.abs().max_element() >= LAUNCHER_WORLD_LIMIT
        || (hit && sky)
    {
        LauncherFlight::Remove
    } else if hit {
        LauncherFlight::Impact
    } else {
        LauncherFlight::Flying
    }
}

fn launcher_step(
    collision: &Collision,
    position: Vec3,
    velocity: &mut Vec3,
    dt: f32,
    actors: impl Iterator<Item = (Entity, Vec3)>,
) -> (Vec3, bool, Option<Entity>, Option<usize>) {
    let old_velocity = *velocity;
    velocity.y -= 800. * 0.4 * UNIT * dt;
    let travel = (old_velocity + *velocity) * (0.5 * dt);
    let (trace, surface) = collision.projectile_contact(position, position + travel, Vec3::splat(LAUNCHER_HULL));
    if !trace.start_solid {
        let actor = actors
            .filter_map(|(id, feet)| {
                let half = Vec3::new(0.31, 0., 0.31) + Vec3::splat(LAUNCHER_HULL);
                let fraction =
                    crate::ray_box(position, travel, feet - half, feet + Vec3::Y * 1.72 + half)?;
                (fraction <= trace.fraction).then_some((id, fraction))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((id, fraction)) = actor {
            return (position + travel * fraction, true, Some(id), None);
        }
    }
    let hit = trace.start_solid || trace.fraction < 1.;
    let offset = if hit {
        trace.normal * (0.6 * UNIT)
    } else {
        Vec3::ZERO
    };
    (position + travel * trace.fraction + offset, hit, None, surface)
}

/// Swept, bounded contact steps with Source-unit gravity. Restitution/friction
/// remain explicit provisional values until compared against native trajectories.
pub fn flight(
    collision: &Collision,
    position: &mut Vec3,
    velocity: &mut Vec3,
    dt: f32,
    bounce: bool,
) -> bool {
    let count = (dt / (1. / 120.)).ceil().max(1.) as usize;
    let step = dt / count as f32;
    let mut collided = false;
    for _ in 0..count.min(16) {
        let before = *velocity;
        velocity.y -= 800. * UNIT * step;
        let travel = (before + *velocity) * 0.5 * step;
        let trace = collision.physics_trace(*position, *position + travel, Vec3::splat(0.055));
        *position += travel * trace.fraction;
        if trace.start_solid || trace.fraction < 1. {
            collided = true;
            if !bounce {
                return true;
            }
            let speed = velocity.dot(trace.normal);
            if speed < 0. {
                *velocity -= trace.normal * speed * 1.45;
            }
            *position += trace.normal * 0.002;
            *velocity *= 0.8;
            if trace.normal.y > 0.6 && velocity.length() < 0.35 {
                *velocity = Vec3::ZERO;
            }
        }
    }
    collided
}
// One control point per round. Keep emitting while in flight; on removal
// leave the existing particles alone so their authored lifetimes run out.
fn launcher_trail(
    world: &mut EntityWorld,
    trail: &mut Option<usize>,
    position: Option<Vec3>,
    has_particles: impl Fn(usize) -> bool,
) {
    let Some(position) = position else {
        if let Some(id) = trail.take()
            && let Some(e) = world.ents.get_mut(id)
            && let EntityKind::Particle { active, .. } = &mut e.kind
        {
            *active = false;
        }
        return;
    };
    let id = match *trail {
        Some(id) => id,
        None => {
            let Some(id) = (0..POOL)
                .filter_map(|slot| world.find(&fx_target(slot, FX_LAUNCHER_TRAIL)).first().copied())
                .find(|&id| matches!(world.ents[id].kind, EntityKind::Particle { active: false, .. })
                    && !has_particles(id))
            else { return };
            world.ents[id].kind = EntityKind::Particle { active: true, started: world.time };
            *trail = Some(id);
            id
        }
    };
    world.ents[id].me.origin =
        l4d2r_math::Vec3::new(position.x, -position.z, position.y) / UNIT;
}

/// Deferred map-prop reaction, consumed once by normal impact presentation.
#[derive(Component)]
pub(crate) struct PropReaction(pub Kind, pub Vec3);

pub fn tick(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut state: ResMut<Match>,
    body: Single<&Body>,
    collision: Res<Collision>,
    session: Option<Res<SessionSettings>>,
    mut data: ResMut<Projectiles>,
    mut logic: ResMut<crate::l4d2r_cinematic::MapLogic>,
    mut sounds: ResMut<crate::game_audio::Queue>,
    mut shots: Query<(Entity, &mut Transform, &mut Projectile, &mut Visibility), Without<Enemy>>,
    mut enemies: Query<(Entity, &Transform, &mut Enemy), Without<Projectile>>,
    mut impacts: Option<ResMut<crate::bullet_impacts::Impacts>>,
    reactions: Query<(Entity, &PropReaction)>,
    particles: Option<Res<crate::source_particles::Effects>>,
    mut squad: Option<ResMut<crate::game_state::Squad>>,
) {
    if state.paused || state.dead {
        return;
    }
    let dt = time.delta_secs();
    if state.elapsed < data.epoch {
        for (id, _, mut shot, _) in &mut shots {
            launcher_trail(&mut logic.world, &mut shot.trail, None, |_| false);
            commands.entity(id).despawn();
        }
        data.patches.clear();
        data.flames.clear();
        data.biled.clear();
        data.pipes.clear();
        data.thrown = 0;
        data.impacts = 0;
    }
    data.epoch = state.elapsed;
    data.pipes.clear();
    for patch in &mut data.patches {
        patch.left -= dt;
        if patch.left <= 0. {
            if let Some(e) = logic.world.ents.get_mut(patch.fx) {
                e.kind = EntityKind::Particle {
                    active: false,
                    started: 0.,
                };
            }
        }
    }
    data.patches.retain(|p| p.left > 0.);
    // CInferno damage ticks on prop_fuel_barrel (DMG_BURN), ramped over the
    // first 2 s; the rewrite's molotov patch reaches 3.5 m as for infected.
    for patch in data.patches.iter_mut().filter(|p| p.kind == Kind::Molotov) {
        patch.burn_clock += dt;
        while patch.burn_clock + 1e-6 >= crate::fuel_barrel::FLAME_INTERVAL {
            patch.burn_clock -= crate::fuel_barrel::FLAME_INTERVAL;
            let age = 15. - patch.left;
            logic.burn_fuel_barrels(patch.position, 3.5, crate::fuel_barrel::inferno_tick_damage(age));
        }
    }
    logic.tick_fuel_barrels(dt);
    // CEntityFlame on each burning barrel: burning_character at the
    // barrel's abs origin; the flame goes when the barrel is gone or the
    // flame's lifetime ends.
    let wanted: Vec<usize> = logic
        .fuel_barrels
        .iter()
        .filter(|(id, b)| b.on_fire() && logic.world.ents.get(**id).is_some_and(|e| e.alive))
        .map(|(id, _)| *id)
        .collect();
    let world = &mut logic.world;
    data.flames.retain(|&(barrel, fx)| {
        let keep = wanted.contains(&barrel);
        if !keep {
            // Only a flame slot (a new map may reuse the index).
            if let Some(e) = world.ents.get_mut(fx).filter(|e| e.me.targetname.ends_with(&format!("_{FX_ENTITY_FLAME}"))) {
                if let EntityKind::Particle { active, .. } = &mut e.kind {
                    *active = false;
                }
            }
        }
        keep
    });
    for barrel in wanted {
        if data.flames.iter().any(|f| f.0 == barrel) {
            continue;
        }
        let Some(fx) = (0..POOL)
            .flat_map(|slot| world.find(&fx_target(slot, FX_ENTITY_FLAME)))
            .find(|id| !data.flames.iter().any(|f| f.1 == *id))
        else {
            break;
        };
        let started = world.time;
        let origin = world.ents[barrel].me.origin;
        let e = &mut world.ents[fx];
        e.me.origin = origin;
        e.kind = EntityKind::Particle { active: true, started };
        data.flames.push((barrel, fx));
    }
    for b in &mut data.biled {
        b.2 -= dt;
    }
    data.biled.retain(|b| b.2 > 0.);
    let mut detonations = Vec::new();
    for (id, reaction) in &reactions {
        commands.entity(id).despawn();
        detonations.push((reaction.0, reaction.1, None, true, None));
    }
    for (entity, mut transform, mut shot, mut visibility) in &mut shots {
        if shot.kind == Kind::Launcher {
            shot.age += dt;
            let (position, hit, victim, surface) = launcher_step(
                &collision,
                transform.translation,
                &mut shot.velocity,
                dt,
                enemies
                    .iter()
                    .filter(|(_, _, enemy)| enemy.health > 0.)
                    .map(|(id, t, _)| (id, t.translation)),
            );
            let sky = surface
                .and_then(|id| logic.world.bsp.texinfo.get(id))
                .is_some_and(|info| info.flags & SURF_SKY != 0);
            let flight = launcher_flight(position, hit, sky);
            if flight != LauncherFlight::Flying {
                launcher_trail(&mut logic.world, &mut shot.trail, None, |_| false);
                commands.entity(entity).despawn();
                if flight == LauncherFlight::Impact {
                    data.impacts += 1;
                    detonations.push((shot.kind, position, victim, false, shot.upgrade));
                }
            } else {
                launcher_trail(&mut logic.world, &mut shot.trail, Some(position), |id| {
                    particles.as_ref().is_some_and(|effects| effects.owner_has_particles(id))
                });
                transform.translation = position;
                transform.rotation =
                    Quat::from_rotation_arc(Vec3::NEG_Z, shot.velocity.normalize_or_zero());
                if shot.age >= 0.15 {
                    *visibility = Visibility::Inherited;
                }
            }
            continue;
        }
        shot.age += dt;
        let mut position = transform.translation;
        let mut velocity = shot.velocity;
        let incoming_motion = velocity.length_squared() >= 0.35_f32.powi(2);
        let touched = flight(
            &collision,
            &mut position,
            &mut velocity,
            dt,
            shot.kind == Kind::Pipe,
        );
        shot.velocity = velocity;
        transform.translation = position;
        transform.rotate_local_z(3. * dt);
        let victim = enemies
            .iter()
            .filter(|(_, _, e)| e.health > 0.)
            .find(|(_, t, _)| (t.translation + Vec3::Y).distance(position) < 0.65)
            .map(|(id, _, _)| id);
        let impact = if shot.kind == Kind::Pipe {
            shot.age + 0.0001 >= PIPE_FUSE
        } else {
            touched || victim.is_some() || shot.age >= 12.
        };
        if shot.kind == Kind::Pipe && !impact {
            data.pipes.push(position);
            // The existing flight approximation reports ground contact even
            // while resting. Avoid repeated bounce audio for settled objects.
            if touched && incoming_motion {
                sounds.play("PipeBomb.Bounce", Some(position));
            }
            let age = shot.age;
            if shot.beep.due(age) {
                sounds.play("PipeBomb.TimerBeep", Some(position));
            }
        }
        if !impact {
            continue;
        }
        commands.entity(entity).despawn();
        data.impacts += 1;
        println!(
            "Throwable impact: {:?}; age={:.2}; impacts={}",
            shot.kind, shot.age, data.impacts
        );
        detonations.push((shot.kind, position, victim, false, None));
    }
    // CFuelBarrelProp::Detonate.
    for barrel in crate::fuel_barrel::take() {
        let center = barrel.center;
        let (amplitude, frequency, duration, radius) = crate::fuel_barrel::SHAKE;
        crate::screen_shake::start(center, amplitude, frequency, duration, radius);
        // DetonateParticles (weapon_pipebomb on every retail barrel).
        let fx = (0..POOL)
            .flat_map(|slot| logic.world.find(&format!("__rewrite_throw_fx_{slot}_{}", Kind::Pipe.index())))
            .find(|id| !data.patches.iter().any(|p| p.fx == *id));
        if let Some(fx) = fx {
            let started = logic.world.time;
            let e = &mut logic.world.ents[fx];
            e.me.origin = l4d2r_math::Vec3::new(center.x, -center.z, center.y) / UNIT;
            e.kind = EntityKind::Particle { active: true, started };
            data.patches.push(Patch { kind: Kind::Pipe, position: center, left: 2., fx, burn_clock: 0. });
        }
        sounds.play("BaseGrenade.Explode", Some(center));
        // RadiusDamage(25, 400, DMG_BLAST) from WorldSpaceCenter + 1 unit.
        let source = center + Vec3::Y * UNIT;
        let radius = crate::fuel_barrel::BLAST_RADIUS * UNIT;
        let blast = |spot: Vec3| {
            let d = spot.distance(source);
            (d <= radius && collision.trace(source, spot, Vec3::ZERO).fraction >= 1.)
                .then(|| crate::fuel_barrel::radius_damage(crate::fuel_barrel::BLAST_DAMAGE, radius, d))
        };
        for (id, t, mut enemy) in &mut enemies {
            if enemy.health <= 0. {
                continue;
            }
            let Some(damage) = blast(t.translation + Vec3::Y * crate::collision::HEIGHT * 0.5).filter(|d| *d > 0.) else { continue };
            // OnTakeDamageInternal: a survivor's non-lethal DMG_BLAST over
            // half its max damage staggers a player infected (AI specials
            // here; commons have no blast reaction).
            if crate::fuel_barrel::blast_staggers(damage, enemy.health) {
                crate::special_infected::ai::blast_stagger(id, center);
            }
            // WitchBehavior::OnInjured has no lethality check.
            if damage / (crate::fuel_barrel::BLAST_DAMAGE + 0.001) > 0.5 {
                crate::special_infected::witch::blast(id, center);
            }
            enemy.health -= damage;
            crate::game_ui::kill_feed::hit(id, crate::game_ui::kill_feed::Killer::Player);
            if enemy.health <= 0. {
                enemy.record_death(crate::infected_death::Cause::Explosion, t, t.translation - center, 1.);
                enemy.corpse_time = 12.;
                state.kills += 1;
            }
        }
        // The shooter takes it in full (no reduction when attacker == victim);
        // other survivors take survivor_friendly_fire_factor_<difficulty>.
        if !state.infected {
            if let Some(damage) = blast(body.feet + Vec3::Y * crate::collision::HEIGHT * 0.5) {
                if !state.incap && crate::fuel_barrel::blast_staggers(damage, state.health + state.temporary) {
                    state.stagger = crate::special_infected::boomer::STAGGER_DURATION;
                    state.stagger_dir = ((body.feet - center) * Vec3::new(1., 0., 1.)).normalize_or_zero();
                }
                state.damage(damage);
            }
        }
        let factor = match session.as_ref().map_or(Difficulty::Normal, |s| s.difficulty) {
            Difficulty::Easy => 0.,
            Difficulty::Normal => 0.1,
            Difficulty::Advanced => 0.3,
            Difficulty::Expert => 0.5,
        };
        if let Some(squad) = squad.as_mut().filter(|_| factor > 0.) {
            for m in squad.0.iter_mut().filter(|m| !m.state.dead) {
                if let Some(damage) = blast(m.position + Vec3::Y * crate::collision::HEIGHT * 0.5) {
                    // The stagger ratio uses the friendly-fire scaled damage,
                    // so below Expert's 0.5 factor this never stumbles.
                    if !m.state.incap && crate::fuel_barrel::blast_staggers(damage * factor, m.state.health + m.state.temporary) {
                        m.state.stagger = crate::special_infected::boomer::STAGGER_DURATION;
                        m.state.stagger_dir = ((m.position - center) * Vec3::new(1., 0., 1.)).normalize_or_zero();
                    }
                    m.state.damage(damage * factor);
                }
            }
        }
        // The inferno (fuel_barrel_flame_instances 8) burns where the barrel
        // stood; the rewrite's molotov fire patch stands in for it.
        detonations.push((Kind::Molotov, center, None, true, None));
        let _ = barrel.id;
    }
    for (kind, mut position, victim, prop, upgraded_round) in detonations {
        if prop && kind == Kind::Molotov {
            let start = position + Vec3::Y * (10. * UNIT);
            let end = position - Vec3::Y * 1024.;
            let trace = collision.trace(start, end, Vec3::ZERO);
            if trace.start_solid || trace.fraction >= 1. {
                continue;
            }
            position = start.lerp(end, trace.fraction);
        }
        let effects = if kind == Kind::Launcher {
            launcher_effects(&collision, position)
        } else {
            [(kind.index(), position), (usize::MAX, position)]
        };
        for (effect, fx_pos) in effects.into_iter().filter(|(effect, _)| *effect != usize::MAX) {
            let fx = (0..POOL)
                .flat_map(|slot| {
                    logic
                        .world
                        .find(&format!("__rewrite_throw_fx_{slot}_{}", effect))
                })
                .find(|id| !data.patches.iter().any(|p| p.fx == *id));
            if let Some(fx) = fx {
                let started = logic.world.time;
                let e = &mut logic.world.ents[fx];
                e.me.origin = l4d2r_math::Vec3::new(fx_pos.x, -fx_pos.z, fx_pos.y) / UNIT;
                e.kind = EntityKind::Particle {
                    active: true,
                    started,
                };
                data.patches.push(Patch {
                    kind: kind,
                    position,
                    left: match kind {
                        Kind::Molotov => 15.,
                        Kind::Pipe => 2.,
                        Kind::Bile => 20.,
                        Kind::Launcher => 2.,
                    },
                    fx,
                    burn_clock: 0.,
                });
            }
        }
        if prop && kind == Kind::Pipe {
            sounds.play("PropaneTank.Burst", Some(position));
        }
        if !prop || kind != Kind::Molotov {
            sounds.play(
                match kind {
                    Kind::Molotov => "GlassBottle.ImpactHard",
                    Kind::Pipe => "BaseGrenade.Explode",
                    Kind::Bile => "CedaJar.Explode",
                    Kind::Launcher => "GrenadeLauncher.Explode",
                },
                Some(position),
            );
        }
        if kind == Kind::Bile {
            if let Some(id) = victim {
                if enemies.get(id).is_ok_and(|(_, _, e)| {
                    crate::infected_population::Kind::model(&e.model)
                        != crate::infected_population::Kind::Jimmy
                }) {
                    data.biled.push((id, position, 20.));
                }
            }
        }
        if matches!(kind, Kind::Pipe | Kind::Launcher) {
            let launcher = kind == Kind::Launcher;
            let radius = if launcher { LAUNCHER_RADIUS } else { 8.9 };
            let stumble = if launcher { LAUNCHER_STUMBLE } else { radius };
            let peak = if launcher { 400. } else { 250. };
            // The same blast reaches prop_fuel_barrel (DMG_BLAST).
            logic.blast_fuel_barrels(position, peak, radius, false, &collision);
            for (id, t, mut enemy) in &mut enemies {
                let distance = t.translation.distance(position);
                if enemy.health > 0.
                    && distance < stumble
                    && collision
                        .trace(
                            position + Vec3::Y * 0.15,
                            t.translation + Vec3::Y,
                            Vec3::ZERO,
                        )
                        .fraction
                        >= 0.99
                {
                    // GetAdjustedDamage (RadiusDamage dispatches TraceAttack):
                    // a Tank takes z_tank_grenade_launcher_dmg_scale (3) from
                    // the launcher's blast.
                    let tank_scale = if launcher
                        && crate::studio_hitboxes::Victim::of(&enemy.model) == crate::studio_hitboxes::Victim::Tank
                    {
                        crate::studio_hitboxes::TANK_GRENADE_LAUNCHER_SCALE
                    } else {
                        1.
                    };
                    // WitchBehavior::OnInjured: damage / max damage (the
                    // peak) over 0.5, i.e. inside half the blast radius.
                    if distance < radius * 0.5 {
                        crate::special_infected::witch::blast(id, position);
                    }
                    enemy.health -= tank_scale
                        * (peak * (1. - distance / radius).max(0.)
                            + if launcher {
                                (1. - distance / stumble).max(0.)
                            } else {
                                0.
                            });
                    if launcher && upgraded_round == Some(crate::upgrades::Kind::Incendiary) {
                        commands.entity(id).insert(crate::upgrades::Burn(4.));
                    }
                    // Only the player throws (bots carry no grenades yet).
                    crate::game_ui::kill_feed::hit(id, crate::game_ui::kill_feed::Killer::Player);
                    enemy.reaction = 2;
                    enemy.attack = 0.2;
                    if enemy.health <= 0. {
                        enemy.record_death(
                            crate::infected_death::Cause::Explosion,
                            t,
                            t.translation - position,
                            1.,
                        );
                        enemy.corpse_time = 12.;
                        state.kills += 1;
                        if let Some(impacts) = impacts.as_mut() {
                            impacts.gore.push(crate::infected_gore::Hit {
                                damage_force_source: None,
                                entity: id,
                                position: t.translation + Vec3::Y,
                                direction: (t.translation - position).normalize_or_zero(),
                                box_index: 0,
                                cause: crate::infected_death::Cause::Explosion,
                                distance,
                                damage_type: crate::infected_gore::DMG_BLAST,
                                sniper: false,
                                swing: None,
                                back: false,
                                decapitates: false,
                                seed: id.to_bits(),
                            });
                        }
                    }
                }
            }
            let ids = logic.world.durability.keys().copied().collect::<Vec<_>>();
            for id in ids {
                if let Some((lo, hi)) = logic.bounds(id) {
                    let d = ((lo + hi) * 0.5).distance(position);
                    if d < radius
                        && (!launcher
                            || collision
                                // The breakable being damaged is not its own
                                // blast cover. Other solids still block the ray.
                                .prop_trace(id, position + Vec3::Y * 0.15, (lo + hi) * 0.5, Vec3::ZERO)
                                .fraction
                                >= 0.99)
                    {
                        logic
                            .world
                            .damage_entity(id, peak * (1. - d / radius), DamageKind::Blast);
                    }
                }
            }
            let d = body.feet.distance(position);
            if d < radius
                && (!launcher
                    || collision
                        .trace(position + Vec3::Y * 0.15, body.feet + Vec3::Y, Vec3::ZERO)
                        .fraction
                        >= 0.99)
            {
                let damage = if launcher {
                    launcher_self_damage(
                        d,
                        session.as_ref().map_or(Difficulty::Normal, |s| s.difficulty),
                        matches!(logic.mode, crate::bsp::MapMode::Versus | crate::bsp::MapMode::Scavenge),
                    )
                } else {
                    50. * (1. - d / radius)
                };
                state.damage(damage);
            }
        }
    }
    for patch in data.patches.iter().filter(|p| p.kind == Kind::Molotov) {
        for (id, t, mut enemy) in &mut enemies {
            if enemy.health > 0.
                && t.translation.distance(patch.position) < 3.5
                && collision
                    .trace(
                        patch.position + Vec3::Y * 0.1,
                        t.translation + Vec3::Y,
                        Vec3::ZERO,
                    )
                    .fraction
                    >= 0.99
            {
                if crate::infected_population::Kind::model(&enemy.model).fireproof() {
                    continue;
                }
                enemy.burning = 1.;
                if !crate::special_infected::tank::burns_by_duration(&enemy.model) {
                    enemy.health -= 80. * dt;
                }
                crate::game_ui::kill_feed::hit(id, crate::game_ui::kill_feed::Killer::Player);
                if enemy.health <= 0. {
                    enemy.record_death(
                        crate::infected_death::Cause::Fire,
                        t,
                        t.translation - patch.position,
                        1.,
                    );
                    enemy.corpse_time = 12.;
                    state.kills += 1;
                }
            }
        }
        if body.feet.distance(patch.position) < 3.5 {
            state.damage(10. * dt);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pipe_beeps_accelerate_until_fuse_and_never_drift() {
        let expected = [0., 0.475, 0.925, 1.35, 1.75, 2.125, 2.475, 2.8,
            3.1, 3.375, 3.625, 3.85, 4.05, 4.225, 4.375, 4.5, 4.6];
        for rate in [30, 60, 120] {
            let mut clock = PipeBeepClock::default();
            let mut heard = Vec::new();
            for tick in 0..=rate * 6 {
                let age = tick as f32 / rate as f32;
                if clock.due(age) {
                    heard.push(age);
                }
            }
            assert_eq!(heard.len(), 30);
            for (actual, expected) in heard.iter().zip(expected) {
                assert!((*actual - expected).abs() <= 1. / rate as f32 + 0.0001);
            }
            assert!((heard[29] - 5.9).abs() <= 1. / rate as f32 + 0.0001);
            assert!(!clock.due(6.));
        }
    }
    #[test]
    fn roadcrew_ignores_pipe_but_jimmy_ignores_all_bile_attraction() {
        let mut data = Projectiles::default();
        let actor = Entity::from_bits(1);
        data.pipes.push(Vec3::X);
        data.biled.push((Entity::from_bits(2), Vec3::X * 2., 20.));
        assert_eq!(
            data.attraction(Vec3::ZERO, actor, false, false).unwrap().0,
            Vec3::X
        );
        assert_eq!(
            data.attraction(Vec3::ZERO, actor, true, false).unwrap().0,
            Vec3::X * 2.
        );
        assert!(data.attraction(Vec3::ZERO, actor, true, true).is_none());
    }
    #[test]
    fn launcher_trail_follows_then_drains_without_reusing_a_live_emitter() {
        let mut data = vec![0u8; 1036];
        data[..4].copy_from_slice(b"VBSP");
        data[4..8].copy_from_slice(&21i32.to_le_bytes());
        let bsp = std::sync::Arc::new(l4d2_formats::bsp::Bsp::parse(data).unwrap());
        let w = &mut EntityWorld::new(bsp, vec![], 1);
        prepare(w);
        let mut first = None;
        let mut second = None;
        w.time = 1.;
        launcher_trail(w, &mut first, Some(Vec3::ZERO), |_| false);
        let first_id = first.unwrap();
        launcher_trail(w, &mut second, Some(Vec3::Z), |_| false);
        let second_id = second.unwrap();
        assert_ne!(first_id, second_id);
        assert_eq!(w.ents[first_id].me.kv("effect_name"), Some("weapon_grenadelauncher_trail"));
        w.time = 2.;
        launcher_trail(w, &mut first, Some(Vec3::X * (5. * UNIT)), |_| false);
        assert!((w.ents[first_id].me.origin.x - 5.).abs() < 1e-5);
        assert!(matches!(w.ents[first_id].kind, EntityKind::Particle { active: true, started } if started == 1.));
        launcher_trail(w, &mut first, None, |_| false);
        assert!(first.is_none());
        assert!(matches!(w.ents[first_id].kind, EntityKind::Particle { active: false, started } if started == 1.));
        launcher_trail(w, &mut first, Some(Vec3::Y), |id| id == first_id);
        assert_ne!(first, Some(first_id));
        launcher_trail(w, &mut first, None, |_| false);
        launcher_trail(w, &mut first, Some(Vec3::ZERO), |_| false);
        assert_eq!(first, Some(first_id));
        assert!(matches!(w.ents[first_id].kind, EntityKind::Particle { active: true, started } if started == 2.));
    }
    #[test]
    fn launcher_dirt_branches_use_the_native_material_codes() {
        for material in b"DKO" {
            assert!(launcher_kicks_up_dirt(*material));
        }
        for material in b"CMVW" {
            assert!(!launcher_kicks_up_dirt(*material));
        }
    }
    #[test]
    fn launcher_self_damage_uses_difficulty_and_versus_modifiers() {
        let d = LAUNCHER_RADIUS * 0.12; // near-foot Hotel control
        assert_eq!(launcher_self_damage(d, Difficulty::Easy, false), 0.);
        assert_eq!(launcher_self_damage(d, Difficulty::Normal, false), 4.);
        assert_eq!(launcher_self_damage(d, Difficulty::Advanced, false), 12.);
        assert_eq!(launcher_self_damage(d, Difficulty::Expert, false), 21.);
        assert_eq!(launcher_self_damage(d, Difficulty::Normal, true), 22.);
        assert_eq!(launcher_self_damage(LAUNCHER_RADIUS, Difficulty::Expert, false), 0.);
    }
    #[test]
    fn launcher_stays_in_flight_past_the_base_timer_and_explodes_only_at_contact() {
        let floor = Collision::test_floor();
        let mut position = Vec3::Y * (514. * UNIT);
        let mut velocity = Vec3::new(7.6, 90., 0.) * UNIT;
        let mut landed = None;
        for tick in 1..=180 {
            let (p, hit, _, _) = launcher_step(
                &floor, position, &mut velocity, 1. / 60., std::iter::empty(),
            );
            position = p;
            match launcher_flight(position, hit, false) {
                LauncherFlight::Flying => {}
                LauncherFlight::Impact => {
                    landed = Some(tick);
                    break;
                }
                LauncherFlight::Remove => panic!("in-bounds round disappeared"),
            }
        }
        assert!(landed.is_some_and(|tick| (123..=133).contains(&tick)), "{landed:?}");
    }

    #[test]
    fn launcher_removal_at_sky_or_the_world_limit_is_not_an_impact() {
        assert_eq!(launcher_flight(Vec3::Y, true, true), LauncherFlight::Remove);
        assert_eq!(
            launcher_flight(Vec3::NEG_Y * LAUNCHER_WORLD_LIMIT, false, false),
            LauncherFlight::Remove
        );
        assert_eq!(launcher_flight(Vec3::NAN, false, false), LauncherFlight::Remove);
        assert_eq!(launcher_flight(Vec3::Y, true, false), LauncherFlight::Impact);
    }

    #[test]
    fn launcher_sweeps_through_crossed_actor_and_stops_at_world_first() {
        let id = Entity::from_bits(1);
        let mut velocity = Vec3::Z * (1200. * UNIT);
        let (position, hit, victim, surface) = launcher_step(
            &Collision::default(),
            Vec3::Y,
            &mut velocity,
            0.1,
            [(id, Vec3::Z * 1.5)].into_iter(),
        );
        assert!(hit && position.z < 1.5);
        assert_eq!(victim, Some(id));
        assert_eq!(surface, None);
        let mut downward = -Vec3::Y * (1200. * UNIT);
        let (position, hit, victim, surface) = launcher_step(
            &Collision::test_floor(),
            Vec3::Y,
            &mut downward,
            0.1,
            [(id, -Vec3::Y * 2.)].into_iter(),
        );
        assert!(hit && position.y >= 0.);
        assert_eq!(victim, None);
        assert_eq!(surface, None);
    }
    #[test]
    fn swept_throw_bounces_and_free_fall_is_step_rate_independent() {
        let c = Collision::test_floor();
        let mut p = Vec3::Y * 2.;
        let mut v = Vec3::new(2., -15., 0.);
        assert!(flight(&c, &mut p, &mut v, 0.2, true));
        assert!(p.y >= 0.05);
        assert!(v.y > 0.);
        let free = Collision::default();
        let mut a = Vec3::Y * 30.;
        let mut av = Vec3::X * 3.;
        let mut b = a;
        let mut bv = av;
        for _ in 0..60 {
            flight(&free, &mut a, &mut av, 1. / 60., true);
        }
        for _ in 0..120 {
            flight(&free, &mut b, &mut bv, 1. / 120., true);
        }
        assert!(a.distance(b) < 0.001);
        assert!(av.distance(bv) < 0.001);
    }
}
