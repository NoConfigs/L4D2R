//! Mounted guns, ported from retail:
//! - `CPropMountedGun` (mountedgunserver.cpp / mountedgunshared.cpp): the .50
//!   cal, linked to `prop_mounted_machine_gun` and `prop_minigun`. Spawn forces
//!   `models/w_models/weapons/50cal.mdl`.
//! - `CPropMinigun` (minigunserver.cpp / minigunshared.cpp): L4D1's gatling,
//!   linked to `prop_minigun_l4d1`.
//!
//! Angles are Source degrees ([pitch, yaw], pitch positive down); positions
//! are Source units. The game side (`update`) converts to Bevy.

use bevy::prelude::*;

/// z_mounted_gun_fire_think_interval.
pub const FIFTY_THINK: f32 = 0.05;
/// mounted_gun_rate_of_fire (rounds per second).
pub const FIFTY_RATE: f32 = 8.;
/// mounted_gun_overheat_time / _cooldown_time / _overheat_penalty_time.
pub const FIFTY_OVERHEAT: f32 = 15.;
pub const FIFTY_COOLDOWN: f32 = 60.;
pub const FIFTY_PENALTY: f32 = 60.;
/// mounted_gun_mount_cooldown_time.
pub const MOUNT_COOLDOWN: f32 = 0.5;
/// sb_minigun_distance: the .50 cal's stand distance (x GetCharacterScale).
pub const FIFTY_STAND: f32 = 30.;
/// The .50 cal's per-shot spread: RandomFloat(0, 2 * 0.5) degrees.
pub const FIFTY_SPREAD: f32 = 1.;
/// UTIL_TraceHull half extent of a .50 cal round.
pub const FIFTY_HULL: f32 = 3.;

/// z_minigun_* (minigunshared.cpp / minigunserver.cpp).
pub const MINIGUN_SPIN_UP: f32 = 15.;
pub const MINIGUN_SPIN_DOWN: f32 = 4.;
pub const MINIGUN_FIRING_SPEED: f32 = 15.;
pub const MINIGUN_STAND: f32 = 36.;
pub const MINIGUN_SPREAD: f32 = 7.;
pub const MINIGUN_RATE: f32 = 1500.;
pub const MINIGUN_DAMAGE_RATE: f32 = 48000.;
pub const MINIGUN_THINK: f32 = 0.2;
pub const MINIGUN_OVERHEAT: f32 = 20.;
pub const MINIGUN_COOLDOWN: f32 = 3.;
/// MinigunFire's scan range and the effect trace length.
pub const MINIGUN_RANGE: f32 = 10000.;

/// AngleThink's interval (both guns).
pub const ANGLE_THINK: f32 = 0.1;
/// OnControls: the user must stand within 45 degrees behind the gun.
pub const USE_ANGLE: f32 = 45.;
/// CTerrorPlayer::PlayerRunCommand: movement/use/shove/jump leave the gun
/// once it has been used this long.
pub const DISENGAGE_DELAY: f32 = 1.;
/// player->CreateNoise per firing think.
pub const NOISE: f32 = 300.;
/// The use box: SetSize(-10 -10 0, 10 10 50).
pub const BOUNDS_WIDE: f32 = 10.;
pub const BOUNDS_TALL: f32 = 50.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// CPropMountedGun (.50 cal).
    FiftyCal,
    /// CPropMinigun (L4D1 gatling).
    Minigun,
}

impl Kind {
    pub fn of(classname: &str) -> Option<Self> {
        match classname {
            "prop_mounted_machine_gun" | "prop_minigun" => Some(Self::FiftyCal),
            "prop_minigun_l4d1" => Some(Self::Minigun),
            _ => None,
        }
    }
    /// The model Spawn sets (CPropMountedGun forces the .50 cal).
    pub fn model<'a>(self, keyvalue: &'a str) -> &'a str {
        match self {
            Self::FiftyCal => "models/w_models/weapons/50cal.mdl",
            Self::Minigun => keyvalue,
        }
    }
    fn think(self) -> f32 {
        match self {
            Self::FiftyCal => FIFTY_THINK,
            Self::Minigun => MINIGUN_THINK,
        }
    }
}

/// mathlib AngleNormalize: into [-180, 180].
pub fn angle_normalize(angle: f32) -> f32 {
    let mut a = angle % 360.;
    if a > 180. {
        a -= 360.;
    }
    if a < -180. {
        a += 360.;
    }
    a
}

/// Source's Approach(target, value, speed).
fn approach(target: f32, value: f32, speed: f32) -> f32 {
    let delta = target - value;
    if delta > speed {
        value + speed
    } else if delta < -speed {
        value - speed
    } else {
        target
    }
}

/// TIME_TO_TICKS rounding of a think delay on the 30 Hz server clock.
pub fn think_delay(interval: f32, tick: f32) -> f32 {
    (0.5 + interval / tick).floor() * tick
}

/// GetCharacterScale (terrorshared.cpp), by survivor model.
pub fn character_scale(model: &str) -> f32 {
    let m = model.to_ascii_lowercase();
    if m.contains("survivor_coach") {
        1.05
    } else if m.contains("survivor_producer") || m.contains("survivor_teenangst") {
        // SURVIVOR_PRODUCER (Rochelle) and SURVIVOR_TEENGIRL (Zoey).
        0.888
    } else if m.contains("survivor_mechanic") {
        0.955
    } else {
        1.
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    /// OnFireStart output (and the .50 cal's rumble).
    FireStart,
    /// OnFireStop output.
    FireStop,
    /// The gun overheated (mounted_gun_overheated event).
    Overheated,
    /// A .50 cal round (MountedGunFire): the game takes the muzzle_flash
    /// attachment's angles and adds the random 1-degree spread.
    FiftyShot,
    /// One gatling bullet at these angles; `effects` on the tick's last one.
    MinigunBullet { angles: [f32; 2], effects: bool },
    /// A firing think: weapon_fire event, OnWeaponFired and CreateNoise.
    Fired,
    /// The owner left the gun.
    Dismounted,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Buttons {
    pub attack: bool,
    /// IN_ATTACK2 or a movement key: FireThink lets go.
    pub release: bool,
    /// CanAttack().
    pub can_attack: bool,
}

#[derive(Clone, Debug)]
pub struct Gun {
    pub kind: Kind,
    /// m_initialAngles [pitch, yaw].
    pub initial: [f32; 2],
    pub max_yaw: f32,
    pub max_pitch: f32,
    pub min_pitch: f32,
    pub heat: f32,
    pub overheated: bool,
    pub firing: bool,
    pub barrel_velocity: f32,
    pub barrel_angle: f32,
    pub last_fire_time: f32,
    pub last_fire_angle: [f32; 2],
    pub owner: bool,
    pub owner_bot: bool,
    /// m_mountCooldownTimer end (.50 cal).
    pub mount_until: f32,
    /// m_useEntityTimer start.
    pub mounted_at: f32,
    next_angle_think: f32,
    last_angle_think: f32,
    next_fire_think: Option<f32>,
    /// Server m_pitchPoseParameter/m_yawPoseParameter [pitch, yaw]
    /// (MiniGun_Vertical/MiniGun_Horizontal), stepped in FireThink. The
    /// client's copy, which draws the gun, is stepped per render frame by
    /// `pose_draws` (C_PropMountedGun::UpdateClientSideAnimation).
    pub pose: [f32; 2],
}

/// CPropMountedGun/CPropMinigun::UpdatePoseParameter rates (degrees per
/// second): 1000 while owned, otherwise back to 0 at 50.
pub const POSE_RATE_OWNED: f32 = 1000.;
pub const POSE_RATE_FREE: f32 = 50.;
/// The gun's MiniGun_Horizontal/MiniGun_Vertical range (both models).
pub const POSE_RANGE: f32 = 90.;

/// UpdatePoseParameter: move `current` toward `target` by `rate * dt`
/// (the value kept is not range-clamped; SetPoseParameter clamps it).
pub fn pose_step(current: f32, target: f32, rate: f32, dt: f32) -> f32 {
    if current < target {
        (current + dt * rate).min(target)
    } else if current > target {
        (current - dt * rate).max(target)
    } else {
        current
    }
}

impl Gun {
    /// Spawn: MinPitch 0 mirrors MaxPitch, then the clamps.
    pub fn new(kind: Kind, angles: [f32; 2], max_yaw: f32, max_pitch: f32, min_pitch: f32, now: f32) -> Self {
        let min_pitch = if min_pitch == 0. { -max_pitch } else { min_pitch };
        Self {
            kind,
            initial: angles,
            max_yaw: max_yaw.clamp(0., 90.),
            max_pitch: max_pitch.clamp(0., 60.),
            min_pitch: min_pitch.clamp(-30., 0.),
            heat: 0.,
            overheated: false,
            firing: false,
            barrel_velocity: 0.,
            barrel_angle: 0.,
            last_fire_time: 0.,
            last_fire_angle: [0., 0.],
            owner: false,
            owner_bot: false,
            mount_until: 0.,
            mounted_at: 0.,
            next_angle_think: now + 0.1,
            last_angle_think: now,
            next_fire_think: None,
            pose: [0., 0.],
        }
    }

    /// UpdatePoseParameters: target the owner's eye angles minus the gun's
    /// own angles (AngleNormalize'd), or 0 with no owner.
    pub fn update_pose(pose: &mut [f32; 2], initial: [f32; 2], eye: Option<[f32; 2]>, dt: f32) {
        let (target, rate) = match eye {
            Some(eye) => ([angle_normalize(eye[0] - initial[0]), angle_normalize(eye[1] - initial[1])], POSE_RATE_OWNED),
            None => ([0., 0.], POSE_RATE_FREE),
        };
        for axis in 0..2 {
            pose[axis] = pose_step(pose[axis], target[axis], rate, dt);
        }
    }

    /// The pose parameter values the model is drawn/posed with
    /// (Studio_SetPoseParameter clamps to the -90..90 range).
    pub fn pose_values(pose: [f32; 2]) -> [(&'static str, f32); 2] {
        [
            ("MiniGun_Horizontal", pose[1].clamp(-POSE_RANGE, POSE_RANGE)),
            ("MiniGun_Vertical", pose[0].clamp(-POSE_RANGE, POSE_RANGE)),
        ]
    }

    /// FireThink's (and CreateMove's) clamp of the eye angles.
    pub fn clamp_aim(&self, eye: [f32; 2]) -> [f32; 2] {
        let pitch = angle_normalize(eye[0] - self.initial[0]).clamp(self.min_pitch, self.max_pitch);
        let yaw = angle_normalize(angle_normalize(eye[1] - self.initial[1]).clamp(-self.max_yaw, self.max_yaw));
        [self.initial[0] + pitch, self.initial[1] + yaw]
    }

    /// OnControls: free, and the user within 45 degrees of the gun's facing.
    pub fn on_controls(&self, gun: Vec3, user: Vec3) -> bool {
        if self.owner {
            return false;
        }
        let to = Vec2::new(gun.x - user.x, gun.y - user.y).normalize_or_zero();
        let yaw = to.y.atan2(to.x).to_degrees();
        angle_normalize(yaw - self.initial[1]).abs() <= USE_ANGLE
    }

    /// GetStandPosition: behind the gun along its yaw.
    pub fn stand_position(&self, origin: Vec3, yaw: f32, scale: f32) -> Vec3 {
        let distance = match self.kind {
            Kind::FiftyCal => FIFTY_STAND * scale,
            Kind::Minigun => MINIGUN_STAND,
        };
        let (s, c) = yaw.to_radians().sin_cos();
        origin - Vec3::new(c, s, 0.) * distance
    }

    /// Use: take the gun (the caller checked OnControls).
    pub fn mount(&mut self, now: f32, bot: bool, tick: f32) {
        self.owner = true;
        self.owner_bot = bot;
        self.next_fire_think = Some(now + think_delay(self.kind.think(), tick));
        self.last_fire_time = now;
        self.mounted_at = now;
        if self.kind == Kind::FiftyCal {
            self.mount_until = now + MOUNT_COOLDOWN;
        }
    }

    /// Use while already using it, or ClearUseEntity.
    pub fn dismount(&mut self, events: &mut Vec<Event>) {
        if !self.owner {
            return;
        }
        if self.kind == Kind::FiftyCal && self.firing {
            events.push(Event::FireStop);
        }
        if self.kind == Kind::Minigun {
            self.firing = false;
        }
        self.owner = false;
        self.owner_bot = false;
        events.push(Event::Dismounted);
    }

    /// AngleThink (every 0.1 s) then FireThink while owned, for one server
    /// tick at `now`. `eye` is the owner's eye angles.
    pub fn tick(&mut self, now: f32, tick: f32, eye: [f32; 2], buttons: Buttons, events: &mut Vec<Event>) {
        if now + 1e-4 >= self.next_angle_think {
            self.next_angle_think = now + think_delay(ANGLE_THINK, tick);
            let dt = now - self.last_angle_think;
            self.last_angle_think = now;
            self.update_barrel(dt, events);
            self.update_heat(dt, events);
        }
        let Some(next) = self.next_fire_think else { return };
        if now + 1e-4 < next {
            return;
        }
        if !self.owner {
            // FireThink without an owner: stop.
            if self.kind == Kind::FiftyCal && self.firing {
                events.push(Event::FireStop);
            }
            self.firing = false;
            self.next_fire_think = None;
            return;
        }
        self.next_fire_think = Some(now + think_delay(self.kind.think(), tick));
        // FireThink: UpdatePoseParameters with deltaT = the think interval.
        Self::update_pose(&mut self.pose, self.initial, Some(eye), self.kind.think());
        match self.kind {
            Kind::FiftyCal => self.fifty_fire_think(now, eye, buttons, events),
            Kind::Minigun => self.minigun_fire_think(now, eye, buttons, events),
        }
    }

    fn update_barrel(&mut self, dt: f32, events: &mut Vec<Event>) {
        // CPropMountedGun::UpdateBarrelMovement is empty.
        if self.kind != Kind::Minigun {
            return;
        }
        let acceleration = if self.firing { MINIGUN_SPIN_UP } else { MINIGUN_SPIN_DOWN } * dt;
        let target = if self.firing { MINIGUN_FIRING_SPEED } else { 0. };
        let old = self.barrel_velocity;
        if self.barrel_velocity != target {
            self.barrel_velocity = approach(target, self.barrel_velocity, acceleration);
        }
        if self.barrel_velocity != old {
            if self.barrel_velocity == target && target > 0. {
                events.push(Event::FireStart);
            } else if old == MINIGUN_FIRING_SPEED && target == 0. {
                events.push(Event::FireStop);
            }
        }
        self.barrel_angle += self.barrel_velocity * dt;
    }

    fn update_heat(&mut self, dt: f32, events: &mut Vec<Event>) {
        match self.kind {
            Kind::FiftyCal => {
                // "Gun does not overheat if a bot is using it".
                if self.owner && self.owner_bot {
                    return;
                }
                self.heat = if self.firing {
                    (self.heat + dt / FIFTY_OVERHEAT).min(1.)
                } else {
                    (self.heat - dt / FIFTY_COOLDOWN).max(0.)
                };
                if self.heat == 1. {
                    self.overheated = true;
                    self.firing = false;
                    events.push(Event::FireStop);
                    if self.owner {
                        events.push(Event::Overheated);
                    }
                } else if self.overheated && self.heat <= 1. - FIFTY_PENALTY / FIFTY_COOLDOWN {
                    self.overheated = false;
                }
            }
            Kind::Minigun => {
                self.heat = if self.firing && self.barrel_velocity >= MINIGUN_FIRING_SPEED {
                    (self.heat + dt / MINIGUN_OVERHEAT).min(1.)
                } else {
                    (self.heat - dt / MINIGUN_COOLDOWN).max(0.)
                };
                if self.heat == 0. {
                    self.overheated = false;
                } else if self.heat == 1. {
                    self.overheated = true;
                    self.firing = false;
                }
            }
        }
    }

    fn fifty_fire_think(&mut self, now: f32, eye: [f32; 2], b: Buttons, events: &mut Vec<Event>) {
        let was = self.firing;
        let _ = self.clamp_aim(eye);
        if !b.attack {
            self.firing = false;
        }
        if b.attack && b.can_attack && !self.overheated {
            self.firing = true;
            if now - self.last_fire_time >= 1. / FIFTY_RATE {
                self.last_fire_time = now;
                events.push(Event::Fired);
                events.push(Event::FiftyShot);
            }
        } else if now >= self.mount_until && b.release {
            self.owner = false;
            self.owner_bot = false;
            self.firing = false;
            events.push(Event::Dismounted);
        } else {
            self.firing = false;
        }
        if self.firing != was {
            events.push(if self.firing { Event::FireStart } else { Event::FireStop });
        }
    }

    fn minigun_fire_think(&mut self, now: f32, eye: [f32; 2], b: Buttons, events: &mut Vec<Event>) {
        let weapon = self.clamp_aim(eye);
        if !b.attack {
            self.last_fire_time = now;
            self.firing = false;
        }
        if b.attack && b.can_attack && !self.overheated {
            self.firing = true;
            if self.barrel_velocity >= MINIGUN_FIRING_SPEED {
                let interval = 60. / MINIGUN_RATE;
                if self.last_fire_time + interval < now {
                    events.push(Event::Fired);
                    let intervals = (now - self.last_fire_time) / interval;
                    let bullets = intervals.floor() as i32;
                    self.last_fire_time += bullets as f32 * interval;
                    let delta = [
                        angle_normalize(weapon[0] - self.last_fire_angle[0]) / intervals,
                        angle_normalize(weapon[1] - self.last_fire_angle[1]) / intervals,
                    ];
                    for i in 0..bullets {
                        self.last_fire_angle[0] += delta[0];
                        self.last_fire_angle[1] += delta[1];
                        events.push(Event::MinigunBullet { angles: self.last_fire_angle, effects: i == bullets - 1 });
                    }
                }
            }
        } else if b.release {
            self.owner = false;
            self.owner_bot = false;
            self.firing = false;
            events.push(Event::Dismounted);
        } else {
            self.firing = false;
        }
        self.last_fire_angle = weapon;
    }

    /// C_PropMinigun::UpdateEffects: the looping sound to play.
    pub fn minigun_sound(&self) -> Option<&'static str> {
        if self.firing && self.barrel_velocity >= MINIGUN_FIRING_SPEED {
            Some("Minigun.Fire")
        } else if self.firing {
            Some("Minigun.SpinUp")
        } else if self.barrel_velocity > 0. {
            Some("Minigun.SpinDown")
        } else {
            None
        }
    }
}

/// CTerrorPlayer::UpdateViewOffset while on a mounted gun: eye height 54
/// level, rising to 62 looking straight down, over the gun's origin.
pub fn eye_height(pitch: f32) -> f32 {
    const DEPRESSED: f32 = 62.;
    const LEVEL: f32 = 54.;
    let pitch = if pitch > 180. { pitch - 360. } else { pitch };
    if pitch > 0. {
        let percent = pitch / 90.;
        DEPRESSED * percent + LEVEL * (1. - percent)
    } else {
        LEVEL
    }
}

/// MinigunTargetScan for one actor and bullet: hit when the actor's centre
/// (or the line's closest point when that lies in its box) is inside the
/// spread cone and in range. `roll` is RandomInt(0, 100); above 25 skips.
pub fn minigun_in_cone(origin: Vec3, forward: Vec3, center: Vec3, mins: Vec3, maxs: Vec3, roll: i32) -> Option<Vec3> {
    if roll > 25 {
        return None;
    }
    let to_end = forward * MINIGUN_RANGE;
    let t = (center - origin).dot(to_end) / to_end.length_squared();
    if !(0. ..=1.).contains(&t) {
        return None;
    }
    let closest = origin + to_end * t;
    let inside = closest.cmpge(mins).all() && closest.cmple(maxs).all();
    let to = if inside { to_end * t } else { center - origin };
    let dir = to.normalize_or_zero();
    let close_dot = 1. - (1. - MINIGUN_SPREAD.to_radians().cos());
    (forward.dot(dir) > close_dot).then_some(origin + to)
}

/// The minigun effect shot's push (MinigunFire): CalculateMeleeDamageForce
/// with scale (mass <= 1000 ? 20 : 50) x mass / 1500 x 0.1, i.e. damage x
/// ImpulseScale(75, 4) x scale in kg*in/s. Returned in kg*m/s.
pub fn minigun_effect_impulse(mass: f32) -> f32 {
    let scale = if mass <= 1000. { 20. } else { 50. } * (mass / 1500.) * 0.1;
    minigun_effect_damage() * 75. * 4. * scale * UNIT
}

/// MinigunTargetScan damage per bullet (48000 / 1500).
pub fn minigun_damage() -> f32 {
    MINIGUN_DAMAGE_RATE / MINIGUN_RATE
}

/// The minigun effect shot's damage to the entity it hits (x10).
pub fn minigun_effect_damage() -> f32 {
    minigun_damage() * 10.
}

// ---------------------------------------------------------------------------
// Game side: the local player on a mounted gun.

const UNIT: f32 = crate::collision::UNIT;
/// Sound ids for the gatling's engine loops (one per placed gun).
const MINIGUN_LOOP: usize = 0x0D60_0000;
/// The use ray's reach: PLAYER_USE_RADIUS (96 units).
const USE_RANGE: f32 = 96.;

fn bevy(v: Vec3) -> Vec3 {
    Vec3::new(v.x, v.z, -v.y) * UNIT
}
fn source(v: Vec3) -> Vec3 {
    Vec3::new(v.x, -v.z, v.y) / UNIT
}
/// The .50 cal model CPropMountedGun::Spawn forces on every mounted gun.
pub const FIFTY_MODEL: &str = "models/w_models/weapons/50cal.mdl";

/// STUDIO_AUTOPLAY: CalcAutoplaySequences accumulates these over every
/// pose (the guns' W_MiniGun_AimMatrix delta).
const STUDIO_AUTOPLAY: i32 = 0x8;

/// The gun's bone pose for its MiniGun pose parameters: the idle sequence
/// with every autoplay sequence accumulated on top (CalcAutoplaySequences).
pub fn gun_pose(sk: &l4d2_formats::anim::Skeleton, pose: [f32; 2]) -> Option<Vec<l4d2r_math::Mat4>> {
    let idle = sk.find_sequence("idle")?;
    let values = Gun::pose_values(pose);
    let autoplay: Vec<_> = sk
        .sequences()
        .iter()
        .enumerate()
        .filter(|(_, s)| s.flags & STUDIO_AUTOPLAY != 0)
        .map(|(i, _)| (i, 0., true))
        .collect();
    Some(sk.pose_layers_params(idle, 0., true, &autoplay, &values))
}

/// GetAttachment("muzzle_flash") on the posed gun: the Source world
/// position and the [pitch, yaw] of its forward axis (MatrixAngles).
/// `origin`/`angles` are the gun's abs origin and [pitch, yaw, roll].
pub fn muzzle(sk: &l4d2_formats::anim::Skeleton, pose: [f32; 2], origin: Vec3, angles: [f32; 3]) -> Option<(Vec3, [f32; 2])> {
    let bones = gun_pose(sk, pose)?;
    // AngleMatrix: yaw about Z, pitch about Y, roll about X.
    let rotation = Quat::from_rotation_z(angles[1].to_radians())
        * Quat::from_rotation_y(angles[0].to_radians())
        * Quat::from_rotation_x(angles[2].to_radians());
    let root = l4d2r_math::Mat4::from_rotation_translation(
        l4d2r_math::Quat::from_array(rotation.to_array()),
        l4d2r_math::Vec3::from_array(origin.to_array()),
    );
    let m = sk.attachment_world_matrix("muzzle_flash", &bones, root)?;
    let position = Vec3::from_array(m.w_axis.truncate().to_array());
    let forward = Vec3::from_array(m.x_axis.truncate().to_array()).normalize_or_zero();
    let pitch = (-forward.z).atan2(forward.truncate().length()).to_degrees();
    let yaw = forward.y.atan2(forward.x).to_degrees();
    Some((position, [pitch, yaw]))
}

/// A draw of a mounted gun's model, posed by its client pose parameters.
#[derive(Component)]
pub struct GunDraw {
    pub ent: usize,
    pub model: String,
    pub draw: usize,
}

/// Each gun entity's angles and its owner's eye angles (if owned), for the
/// client pose step in `pose_draws`.
static VIEW_POSES: std::sync::Mutex<Vec<(usize, [f32; 2], Option<[f32; 2]>)>> = std::sync::Mutex::new(Vec::new());

/// Draws each mounted gun with its MiniGun pose parameters (the idle
/// sequence plus the autoplay aim matrix), GPU-skinned. A gun that never
/// turned keeps its static rest mesh.
#[allow(clippy::too_many_arguments)]
pub fn pose_draws(
    mut commands: Commands,
    library: Option<Res<crate::l4d2r_animation::AnimationLibrary>>,
    draws: Query<(Entity, &GunDraw, &Mesh3d, Option<&crate::l4d2r_animation::GpuSkin>)>,
    mut joints: Query<&mut Transform, With<crate::l4d2r_animation::GpuBone>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut bindposes: ResMut<Assets<bevy::mesh::skinning::SkinnedMeshInverseBindposes>>,
    time: Res<Time>,
    mut client: Local<std::collections::HashMap<usize, [f32; 2]>>,
    mut last: Local<std::collections::HashMap<Entity, [f32; 2]>>,
) {
    let Some(library) = library else { return };
    let guns = VIEW_POSES.lock().map(|p| p.clone()).unwrap_or_default();
    // UpdateClientSideAnimation: UpdatePoseParameters with deltaT =
    // gpGlobals->frametime, once per frame for each gun.
    client.retain(|ent, _| guns.iter().any(|g| g.0 == *ent));
    for (ent, initial, eye) in &guns {
        Gun::update_pose(client.entry(*ent).or_default(), *initial, *eye, time.delta_secs());
    }
    for (entity, d, mesh, gpu) in &draws {
        let pose = client.get(&d.ent).copied().unwrap_or([0., 0.]);
        if gpu.is_none() && pose == [0., 0.] {
            continue;
        }
        if gpu.is_some() && last.get(&entity) == Some(&pose) {
            continue;
        }
        let Some(bones) = library.skeleton(&d.model).and_then(|sk| gun_pose(sk, pose)) else { continue };
        library.pose_gpu(&mut commands, entity, gpu, &mut joints, &mut meshes, &mut bindposes, &mesh.0, (&d.model, d.draw), bones);
        last.insert(entity, pose);
    }
}

/// The player's Bevy yaw/pitch as Source [pitch, yaw] degrees.
fn source_angles(yaw: f32, pitch: f32) -> [f32; 2] {
    [-pitch.to_degrees(), angle_normalize(yaw.to_degrees() + 90.)]
}
/// AngleVectors forward for Source [pitch, yaw].
fn source_forward(angles: [f32; 2]) -> Vec3 {
    let (sp, cp) = angles[0].to_radians().sin_cos();
    let (sy, cy) = angles[1].to_radians().sin_cos();
    Vec3::new(cp * cy, cp * sy, -sp)
}

#[derive(Clone, Copy)]
struct View {
    /// Bevy feet position the player is held at (GetStandPosition).
    stand: Vec3,
    /// Bevy gun origin (the view sits over it).
    gun: Vec3,
}
static VIEW: std::sync::Mutex<Option<View>> = std::sync::Mutex::new(None);

fn set_view(view: Option<View>) {
    *VIEW.lock().unwrap_or_else(|e| e.into_inner()) = view;
}
fn view() -> Option<View> {
    *VIEW.lock().unwrap_or_else(|e| e.into_inner())
}
/// The local player is on a mounted gun (weapon holstered).
pub fn mounted() -> bool {
    view().is_some()
}
/// CTerrorGameMovement::WalkMove: the player is held at the stand position.
pub fn player_stand() -> Option<Vec3> {
    view().map(|v| v.stand)
}
/// CTerrorPlayer::UpdateViewOffset: the eye over the gun's origin, at the
/// pitch-dependent height above the player's feet.
pub fn player_eye(feet: Vec3, pitch: f32) -> Option<Vec3> {
    view().map(|v| Vec3::new(v.gun.x, feet.y + eye_height(-pitch.to_degrees()) * UNIT, v.gun.z))
}

struct Placed {
    ent: usize,
    gun: Gun,
    /// Source origin and yaw.
    origin: Vec3,
    yaw: f32,
    sound: Option<&'static str>,
}

#[derive(Default)]
pub struct State {
    placed: Vec<Placed>,
    using: Option<usize>,
    clock: f32,
    rng: Option<l4d2r_game_core::random::UniformRandomStream>,
    /// The .50 cal skeleton (loaded once; None inside if it failed).
    model: Option<Option<l4d2_formats::anim::Skeleton>>,
}

/// The local player using mounted guns, ticked on the 30 Hz server clock
/// before `interact` and `combat` take the buttons.
#[allow(clippy::too_many_arguments)]
pub fn update(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    keys: Res<ButtonInput<KeyCode>>,
    mut s: ResMut<crate::game_state::Match>,
    mut input: ResMut<crate::game::Input>,
    mut body: Single<&mut crate::game::Body>,
    collision: Res<crate::collision::Collision>,
    mut logic: Option<ResMut<crate::l4d2r_cinematic::MapLogic>>,
    mut queue: Option<ResMut<crate::game_audio::Queue>>,
    mut enemies: Query<(Entity, &Transform, &mut crate::game::Enemy)>,
    mut impacts: Option<ResMut<crate::bullet_impacts::Impacts>>,
    (session, hud_source): (Option<Res<crate::campaign_settings::SessionSettings>>, Option<Res<crate::game_ui::HudSource>>),
    mut state: Local<State>,
    playing: Query<(Entity, &crate::game_audio::MapSound)>,
    mut squad: Option<ResMut<crate::game_state::Squad>>,
    rocks: Option<Res<crate::special_infected::tank::AiRocks>>,
) {
    let Some(logic) = logic.as_mut() else {
        if !state.placed.is_empty() {
            *state = State::default();
            set_view(None);
            if let Ok(mut poses) = VIEW_POSES.lock() {
                poses.clear();
            }
        }
        return;
    };
    if logic.is_added() {
        state.placed = logic
            .world
            .ents
            .iter()
            .enumerate()
            .filter_map(|(ent, e)| {
                let kind = Kind::of(&e.me.classname)?;
                let gun = Gun::new(
                    kind,
                    [e.me.angles.x, e.me.angles.y],
                    e.me.kv_f32("MaxYaw").unwrap_or(0.),
                    e.me.kv_f32("MaxPitch").unwrap_or(0.),
                    e.me.kv_f32("MinPitch").unwrap_or(0.),
                    0.,
                );
                Some(Placed { ent, gun, origin: Vec3::from_array(e.me.origin.to_array()), yaw: e.me.angles.y, sound: None })
            })
            .collect();
        state.using = None;
        state.clock = 0.;
        set_view(None);
    }
    if state.placed.is_empty() || s.paused {
        return;
    }
    if state.model.is_none() {
        state.model = Some(hud_source.as_ref().and_then(|root| {
            let assets = crate::source_assets::SourceAssets::new(&root.0, vec![]).ok()?;
            let assets = std::cell::RefCell::new(assets);
            let skeleton = l4d2_formats::anim::Skeleton::load_with(FIFTY_MODEL, |p| assets.borrow_mut().read(p).ok());
            if skeleton.is_err() {
                println!("Mounted gun: {FIFTY_MODEL} failed to load; rounds start at the eye");
            }
            skeleton.ok()
        }));
    }
    let dt = time.delta_secs();
    state.clock += dt;
    let now = state.clock;
    let mut rng = state.rng.take().unwrap_or_else(|| l4d2r_game_core::random::UniformRandomStream::new(0x6d67));
    let difficulty = session.as_ref().map_or(crate::campaign_settings::Difficulty::Normal, |s| s.difficulty);
    let scale = session
        .as_ref()
        .map_or(1., |s| character_scale(&format!("survivor_{}.mdl", s.survivor.character())));
    let eye = body.feet + Vec3::Y * crate::collision::EYE;
    let forward = Quat::from_euler(EulerRot::YXZ, body.yaw, body.pitch, 0.) * Vec3::NEG_Z;
    // IN_FORWARD/BACK/MOVELEFT/MOVERIGHT (FireThink's release) and IN_JUMP
    // (only PlayerRunCommand's disengage counts it).
    let move_keys = [KeyCode::KeyW, KeyCode::KeyA, KeyCode::KeyS, KeyCode::KeyD]
        .iter()
        .any(|k| keys.pressed(*k));
    let jump = keys.pressed(KeyCode::Space);
    let mut events: Vec<(usize, Event)> = Vec::new();

    // Leaving: ClearUseEntity on incapacitation, death, a pin or the infected
    // team; a use press (CBasePlayer::PlayerUse); or PlayerRunCommand's
    // movement/use/shove/jump once the gun has been held DisengageDelay.
    if let Some(i) = state.using {
        let gun = &state.placed[i].gun;
        let held = now - gun.mounted_at > DISENGAGE_DELAY
            && (move_keys || jump || keys.pressed(KeyCode::KeyE) || input.shove_held);
        if s.dead || s.incap || s.pinned || s.infected || input.use_item || held || !gun.owner {
            input.use_item = false;
            let mut out = Vec::new();
            state.placed[i].gun.dismount(&mut out);
            events.extend(out.into_iter().map(|e| (i, e)));
            state.using = None;
            set_view(None);
        }
    } else if input.use_item && !s.dead && !s.incap && !s.pinned && !s.infected {
        // FindUseEntity: the gun's use box under the view ray within reach.
        let wall = collision.trace(eye, eye + forward * USE_RANGE * UNIT, Vec3::ZERO).fraction * USE_RANGE * UNIT;
        let target = state
            .placed
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                let a = bevy(p.origin + Vec3::new(-BOUNDS_WIDE, -BOUNDS_WIDE, 0.));
                let b = bevy(p.origin + Vec3::new(BOUNDS_WIDE, BOUNDS_WIDE, BOUNDS_TALL));
                let d = crate::ray_box(eye, forward, a.min(b), a.max(b))?;
                // The gun's own collision model may stop the wall trace
                // just short of its use box.
                (d <= USE_RANGE * UNIT && d <= wall + 12. * UNIT).then_some((i, d))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|t| t.0);
        if let Some(i) = target {
            input.use_item = false;
            let p = &mut state.placed[i];
            if p.gun.on_controls(p.origin, source(body.feet)) {
                p.gun.mount(now, false, dt);
                state.using = Some(i);
            }
        }
    }

    let aim = source_angles(body.yaw, body.pitch);
    let mut buttons = Buttons::default();
    if let Some(i) = state.using {
        let p = &state.placed[i];
        // C_TerrorPlayer::CreateMove clamps the view to the gun's limits.
        let clamped = p.gun.clamp_aim(aim);
        body.yaw = (clamped[1] - 90.).to_radians();
        body.pitch = (-clamped[0]).to_radians();
        let stand = p.gun.stand_position(p.origin, p.yaw, scale);
        set_view(Some(View { stand: bevy(stand), gun: bevy(p.origin) }));
        buttons = Buttons { attack: input.fire_held, release: input.shove_held || move_keys, can_attack: true };
        // The holstered weapon takes no buttons.
        input.fire = false;
        input.fire_held = false;
        input.throw_held = false;
        input.shove = false;
        input.shove_held = false;
        input.reload = false;
    }
    let aim = source_angles(body.yaw, body.pitch);
    let using = state.using;
    for (i, p) in state.placed.iter_mut().enumerate() {
        let mut out = Vec::new();
        let b = if Some(i) == using { buttons } else { Buttons::default() };
        p.gun.tick(now, dt, aim, b, &mut out);
        events.extend(out.into_iter().map(|e| (i, e)));
    }
    if let Ok(mut poses) = VIEW_POSES.lock() {
        poses.clear();
        poses.extend(state.placed.iter().map(|p| (p.ent, p.gun.initial, p.gun.owner.then_some(aim))));
    }

    let eye_at = player_eye(body.feet, body.pitch).unwrap_or(eye);
    for (i, event) in events {
        let ent = state.placed[i].ent;
        match event {
            Event::FireStart => logic.world.fire_output_pub(ent, "OnFireStart"),
            Event::FireStop => logic.world.fire_output_pub(ent, "OnFireStop"),
            Event::Dismounted => {
                if state.using == Some(i) {
                    state.using = None;
                }
                set_view(None);
            }
            Event::FiftyShot => {
                if let Some(q) = queue.as_mut() {
                    q.play("50cal.fire", None);
                }
                // MountedGunFire: UTIL_ScreenShake(owner WorldSpaceCenter, 1, 0.5, 0.3, 120).
                crate::screen_shake::start(body.feet + Vec3::Y * crate::collision::HEIGHT * 0.5, 1., 0.5, 0.3, 120.);
                // FireThink: tracerOrigin and the bullet angles are the
                // muzzle_flash attachment on the gun posed by its
                // MiniGun pose parameters, plus RandomFloat(0, 1) degrees
                // of spread; MountedGunFire traces from that muzzle.
                let p = &state.placed[i];
                let gun = &p.gun;
                let roll = logic.world.ents.get(p.ent).map_or(0., |e| e.me.angles.z);
                let muzzle = state
                    .model
                    .as_ref()
                    .and_then(|m| m.as_ref())
                    .and_then(|sk| muzzle(sk, gun.pose, p.origin, [gun.initial[0], gun.initial[1], roll]));
                let (eye_at, mut angles) = match muzzle {
                    Some((at, angles)) => (bevy(at), angles),
                    None => (eye_at, gun.clamp_aim(aim)),
                };
                let dir = rng.random_float(0., std::f32::consts::TAU);
                let spread = rng.random_float(0., FIFTY_SPREAD);
                angles[1] += dir.cos() * spread;
                angles[0] += dir.sin() * spread;
                let direction = bevy(source_forward(angles)).normalize_or_zero();
                let reach = 16384. * UNIT;
                let pad = Vec3::splat(FIFTY_HULL * UNIT);
                let world = collision.trace(eye_at, eye_at + direction * reach, pad).fraction * reach;
                let hit = enemies
                    .iter()
                    .filter(|(_, _, e)| e.health > 0.)
                    .filter_map(|(id, t, e)| {
                        let (lo, hi) = hull(t.translation, &e.model);
                        let d = crate::ray_box(eye_at, direction, lo - pad, hi + pad)?;
                        (d < world).then_some((id, d))
                    })
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                // Survivors in the hull stop the round; a pinned one is
                // retraced past ("so you can save survivors from special
                // infected"). The hit takes CTerrorPlayer's friendly-fire
                // scale (survivor_friendly_fire_factor_<difficulty>).
                let ally_box = |p: Vec3, incap: bool| {
                    let r = crate::collision::RADIUS;
                    let h = if incap { 0.65 } else { crate::collision::HEIGHT };
                    crate::ray_box(eye_at, direction, p - Vec3::new(r, 0., r) - pad, p + Vec3::new(r, h, r) + pad)
                };
                let enemy_d = hit.map_or(world, |h| h.1);
                let bot = squad.as_ref().and_then(|q| {
                    q.0.iter()
                        .enumerate()
                        .filter(|(_, m)| !m.state.dead && !m.state.pinned)
                        .filter_map(|(i, m)| ally_box(m.position, m.state.incap).map(|d| (i, d)))
                        .min_by(|a, b| a.1.total_cmp(&b.1))
                });
                let remote = crate::net_play::remote_survivors()
                    .into_iter()
                    .filter_map(|(name, p, incap)| ally_box(p, incap).map(|d| (name, d)))
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                let ally_d = bot.as_ref().map_or(f32::INFINITY, |b| b.1).min(remote.as_ref().map_or(f32::INFINITY, |r| r.1));
                let damage = crate::infected_population::Kind::Common.max_health();
                if ally_d < enemy_d {
                    let amount = crate::friendly_fire::friendly_damage(damage, difficulty, false);
                    if amount > 0. && !crate::xbox_link::joined_xbox() {
                        match (bot, remote) {
                            (Some((i, d)), _) if d <= ally_d => {
                                if let Some(q) = squad.as_mut().filter(|_| !crate::net_play::guest()) {
                                    q.0[i].state.damage(amount);
                                }
                            }
                            (_, Some((name, _))) => crate::net_play::friendly_fire(&name, amount),
                            _ => {}
                        }
                    }
                    crate::special_infected::tank::shot_at_rocks(eye_at, direction, ally_d, damage);
                    continue;
                }
                crate::special_infected::tank::shot_at_rocks(eye_at, direction, enemy_d, damage);
                if let Some((id, d)) = hit {
                    if let Ok((_, t, mut e)) = enemies.get_mut(id) {
                        hurt(id, t, &mut e, damage, direction, eye_at + direction * d, body.feet, difficulty, &mut s, impacts.as_deref_mut());
                    }
                }
            }
            Event::MinigunBullet { angles, effects } => {
                if effects {
                    // The tick's last bullet: a spread trace that marks the
                    // world and does 10x damage to what it strikes (props,
                    // breakables, car alarms, non-player infected; the trace
                    // skips "player" entities).
                    let mut a = angles;
                    let dir = rng.random_float(0., std::f32::consts::TAU);
                    let amount = rng.random_float(0., MINIGUN_SPREAD * 0.5);
                    a[1] += dir.cos() * amount;
                    a[0] += dir.sin() * amount;
                    let ray = bevy(source_forward(a)).normalize_or_zero();
                    let range = MINIGUN_RANGE * UNIT;
                    let wall = crate::bullet_penetration::world_wall(&collision, eye_at, ray, range)(0.);
                    let wall_d = wall.as_ref().map_or(range, |w| w.entry);
                    let struck = enemies
                        .iter()
                        .filter(|(_, _, e)| e.health > 0. && !crate::studio_hitboxes::Victim::of(&e.model).player())
                        .filter_map(|(id, t, e)| {
                            let (lo, hi) = hull(t.translation, &e.model);
                            crate::ray_box(eye_at, ray, lo, hi).filter(|d| *d < wall_d).map(|d| (id, d))
                        })
                        .min_by(|a, b| a.1.total_cmp(&b.1));
                    if let Some((id, d)) = struck {
                        if let Ok((_, t, mut e)) = enemies.get_mut(id) {
                            hurt(id, t, &mut e, minigun_effect_damage(), ray, eye_at + ray * d, body.feet, difficulty, &mut s, impacts.as_deref_mut());
                        }
                    } else {
                        if let (Some(w), Some(fx)) = (wall.as_ref(), impacts.as_mut()) {
                            if w.mark_entry {
                                fx.hits.push((eye_at + ray * w.entry, w.normal, w.material));
                            }
                        }
                        let prop = logic.shoot_prop_with(eye_at, ray, range, minigun_effect_impulse, &collision);
                        logic.shoot_car_alarm(eye_at, ray, range, &collision);
                        logic.shoot_breakable_with_hit(
                            eye_at,
                            ray,
                            range,
                            minigun_effect_damage(),
                            l4d2r_game_core::entities::DamageKind::Bullet,
                            &collision, false, prop,
                        );
                    }
                }
                let origin = source(eye_at);
                let along = source_forward(angles);
                let ids: Vec<Entity> = enemies.iter().filter(|(_, _, e)| e.health > 0.).map(|(id, _, _)| id).collect();
                for id in ids {
                    let roll = rng.random_int(0, 100);
                    let Ok((_, t, mut e)) = enemies.get_mut(id) else { continue };
                    let (lo, hi) = hull(t.translation, &e.model);
                    let (lo_s, hi_s) = (source(lo).min(source(hi)), source(lo).max(source(hi)));
                    let Some(target) = minigun_in_cone(origin, along, (lo_s + hi_s) * 0.5, lo_s, hi_s, roll) else { continue };
                    let target = bevy(target);
                    if collision.trace(eye_at, target, Vec3::ZERO).fraction < 1. {
                        continue;
                    }
                    let direction = bevy(along).normalize_or_zero();
                    hurt(id, t, &mut e, minigun_damage(), direction, target, body.feet, difficulty, &mut s, impacts.as_deref_mut());
                }
                // "Need to hit tank rocks also": the same scan on a thrown
                // rock, its box growing with its age.
                if let Some(rocks) = rocks.as_ref() {
                    for rock in rocks.rocks.iter().filter(|r| r.health > 0.) {
                        let roll = rng.random_int(0, 100);
                        let half = Vec3::splat(crate::special_infected::tank::rock_half_extent(rock.age));
                        let (lo, hi) = (rock.position - half, rock.position + half);
                        let (lo_s, hi_s) = (source(lo).min(source(hi)), source(lo).max(source(hi)));
                        let Some(target) = minigun_in_cone(origin, along, (lo_s + hi_s) * 0.5, lo_s, hi_s, roll) else { continue };
                        let target = bevy(target);
                        if collision.trace(eye_at, target, Vec3::ZERO).fraction < 1. {
                            continue;
                        }
                        let to = rock.position - eye_at;
                        crate::special_infected::tank::shot_at_rocks(eye_at, to.normalize_or_zero(), to.length() + half.x, minigun_damage());
                    }
                }
                // MinigunTargetScan rolls before damage scaling, including
                // on Easy. The gun is the inflictor, so there is no eye-line veto.
                if !crate::xbox_link::joined_xbox() {
                    let amount = crate::friendly_fire::friendly_damage(minigun_damage(), difficulty, false);
                    let mut scanned = |p: Vec3, incap: bool| {
                        let roll = rng.random_int(0, 100);
                        let r = crate::collision::RADIUS;
                        let h = if incap { 0.65 } else { crate::collision::HEIGHT };
                        let (lo, hi) = (p - Vec3::new(r, 0., r), p + Vec3::new(r, h, r));
                        let (lo_s, hi_s) = (source(lo).min(source(hi)), source(lo).max(source(hi)));
                        minigun_in_cone(origin, along, (lo_s + hi_s) * 0.5, lo_s, hi_s, roll)
                            .is_some_and(|target| collision.trace(eye_at, bevy(target), Vec3::ZERO).fraction >= 1.)
                    };
                    if let Some(q) = squad.as_mut().filter(|_| !crate::net_play::guest()) {
                        for m in q.0.iter_mut().filter(|m| !m.state.dead) {
                            if scanned(m.position, m.state.incap) && amount > 0. { m.state.damage(amount); }
                        }
                    }
                    for (name, p, incap) in crate::net_play::remote_survivors() {
                        if scanned(p, incap) && amount > 0. {
                            crate::net_play::friendly_fire(&name, amount);
                        }
                    }
                }
            }
            Event::Overheated | Event::Fired => {}
        }
    }

    // C_PropMinigun::UpdateEffects: the gatling's engine sound.
    if let Some(q) = queue.as_mut() {
        for (i, p) in state.placed.iter_mut().enumerate() {
            if p.gun.kind != Kind::Minigun {
                continue;
            }
            let wanted = p.gun.minigun_sound();
            if wanted == p.sound {
                continue;
            }
            let id = MINIGUN_LOOP + i;
            q.1.push(id);
            for (entity, sound) in &playing {
                if sound.0 == id {
                    commands.entity(entity).despawn();
                }
            }
            if let Some(name) = wanted {
                q.0.push_back(crate::game_audio::Request {
                    name: name.into(),
                    position: Some(bevy(p.origin)),
                    looping: true,
                    gain: 1.,
                    map_entity: Some(id),
                    soundlevel: None,
                });
            }
            p.sound = wanted;
        }
    }
    state.rng = Some(rng);
}

/// The collision box a hull trace meets: player hulls for specials and the
/// Tank, the infected hull for commons and the Witch (Bevy space).
fn hull(feet: Vec3, model: &str) -> (Vec3, Vec3) {
    use crate::collision::{COMMON_HEIGHT, COMMON_RADIUS, HEIGHT, RADIUS};
    let (r, h) = if crate::studio_hitboxes::Victim::of(model).player() {
        (RADIUS, HEIGHT)
    } else {
        (COMMON_RADIUS, COMMON_HEIGHT)
    };
    (feet - Vec3::new(r, 0., r), feet + Vec3::new(r, h, r))
}

/// DispatchTraceAttack of a mounted-gun round (DMG_BULLET | DMG_DISMEMBER,
/// generic hit group): Infected::TraceAttack's body scaling for commons and
/// the Witch, CTerrorPlayer's for specials and the Tank.
#[allow(clippy::too_many_arguments)]
fn hurt(
    id: Entity,
    transform: &Transform,
    enemy: &mut crate::game::Enemy,
    damage: f32,
    direction: Vec3,
    at: Vec3,
    shooter: Vec3,
    difficulty: crate::campaign_settings::Difficulty,
    s: &mut crate::game_state::Match,
    impacts: Option<&mut crate::bullet_impacts::Impacts>,
) {
    use crate::studio_hitboxes::Victim;
    let victim = Victim::of(&enemy.model);
    let kind = crate::infected_population::Kind::model(&enemy.model);
    let amount = if victim.player() {
        crate::studio_hitboxes::player_hit_damage(damage, None, false, false, victim == Victim::Tank, false)
    } else {
        crate::studio_hitboxes::common_hit_damage(
            damage,
            crate::studio_hitboxes::CommonHit {
                head: false,
                melee: false,
                buckshot: false,
                range: transform.translation.distance(shooter) / UNIT,
                one_shot: crate::studio_hitboxes::OneShot::None,
                kind,
                realism: crate::game_modes::realism(),
                witch: (victim == Victim::Witch).then(crate::game_modes::witch_shotgun_bonus),
            },
            difficulty,
        )
    };
    enemy.health -= amount;
    if victim.player() {
        crate::special_infected::ai::gunfire_hit(id, shooter, false);
    }
    crate::game_ui::kill_feed::hit(id, crate::game_ui::kill_feed::Killer::Player);
    enemy.reaction_serial = enemy.reaction_serial.wrapping_add(1);
    if enemy.health <= 0. {
        enemy.record_death(crate::infected_death::Cause::Bullet, transform, direction, at.y - transform.translation.y);
        enemy.corpse_time = 12.;
        s.kills += 1;
        if let Some(impacts) = impacts {
            impacts.gore.push(crate::infected_gore::Hit {
                damage_force_source: None,
                entity: id,
                position: at,
                direction,
                box_index: 0,
                cause: crate::infected_death::Cause::Bullet,
                distance: transform.translation.distance(shooter),
                damage_type: crate::infected_gore::bullet_damage_type("prop_minigun"),
                sniper: false,
                swing: None,
                back: false,
                decapitates: false,
                seed: id.to_bits(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pose_parameters_follow_the_owner() {
        // Owned: 1000 deg/s toward eye - gun angles; one 0.05 s .50 cal
        // think moves up to 50 degrees.
        let mut pose = [0., 0.];
        Gun::update_pose(&mut pose, [0., 90.], Some([10., 160.]), FIFTY_THINK);
        assert_eq!(pose, [10., 50.]);
        Gun::update_pose(&mut pose, [0., 90.], Some([10., 160.]), FIFTY_THINK);
        assert_eq!(pose, [10., 70.]);
        // The target is AngleNormalize'd across the +-180 seam.
        let mut pose = [0., 0.];
        Gun::update_pose(&mut pose, [0., 170.], Some([0., -170.]), 1.);
        assert_eq!(pose, [0., 20.]);
        // Free: back to 0 at 50 deg/s.
        let mut pose = [0., 70.];
        Gun::update_pose(&mut pose, [0., 90.], None, 1.);
        assert_eq!(pose, [0., 20.]);
        // SetPoseParameter clamps what is drawn, not the kept value.
        assert_eq!(Gun::pose_values([-120., 100.]), [("MiniGun_Horizontal", 90.), ("MiniGun_Vertical", -90.)]);
    }

    #[test]
    fn fifty_cal_rounds_start_at_the_posed_muzzle() {
        let root = std::path::Path::new("C:/Program Files (x86)/Steam/steamapps/common/Left 4 Dead 2");
        assert!(root.join("left4dead2/pak01_dir.vpk").exists(), "retail L4D2 install fixture missing");
        let assets = crate::source_assets::SourceAssets::new(root, vec![]).unwrap();
        let assets = std::cell::RefCell::new(assets);
        let sk = l4d2_formats::anim::Skeleton::load_with(FIFTY_MODEL, |p| assets.borrow_mut().read(p).ok()).unwrap();
        // The aim matrix is an autoplay delta: without a layer the idle
        // pose would ignore the pose parameters.
        assert!(sk.sequences().iter().any(|s| s.flags & STUDIO_AUTOPLAY != 0 && s.label == "W_MiniGun_AimMatrix"));
        let origin = Vec3::new(100., 200., 10.);
        // Rest pose: the barrel 56.5 units ahead and 44 up, along the gun's yaw.
        let (at, angles) = muzzle(&sk, [0., 0.], origin, [0., 90., 0.]).unwrap();
        assert!((at - (origin + Vec3::new(-0.355, 56.499, 44.070))).length() < 0.05, "{at:?}");
        assert!(angles[0].abs() < 0.1 && (angles[1] - 90.36).abs() < 0.1, "{angles:?}");
        // Turned 45 degrees: the muzzle swings round and points 45 further.
        let (at, angles) = muzzle(&sk, [0., 45.], origin, [0., 90., 0.]).unwrap();
        assert!((at - (origin + Vec3::new(-39.747, 40.143, 44.143))).length() < 0.05, "{at:?}");
        assert!((angles[1] - 134.7).abs() < 0.5, "{angles:?}");
        // Aimed 30 down: the barrel drops and points down 30.
        let (at, angles) = muzzle(&sk, [30., 0.], origin, [0., 0., 0.]).unwrap();
        assert!((at - (origin + Vec3::new(51.514, 0., 18.507))).length() < 0.05, "{at:?}");
        assert!((angles[0] - 27.3).abs() < 3., "{angles:?}");
    }

    const TICK: f32 = 1. / 30.;

    fn run(gun: &mut Gun, from: f32, seconds: f32, buttons: Buttons) -> Vec<Event> {
        let mut events = Vec::new();
        let steps = (seconds / TICK).round() as i32;
        for i in 1..=steps {
            gun.tick(from + i as f32 * TICK, TICK, [0., 90.], buttons, &mut events);
        }
        events
    }

    #[test]
    fn spawn_clamps_and_aim_limits_follow_the_retail_keyvalues() {
        // c3m4: MaxYaw 65, MaxPitch 50, MinPitch -25, angles 0 90 0.
        let gun = Gun::new(Kind::FiftyCal, [0., 90.], 65., 50., -25., 0.);
        assert_eq!(gun.clamp_aim([10., 100.]), [10., 100.]);
        assert_eq!(gun.clamp_aim([80., 200.]), [50., 155.]);
        assert_eq!(gun.clamp_aim([-70., -10.]), [-25., 25.]);
        // MinPitch 0 mirrors MaxPitch, then clamps to -30; limits clamp.
        let gun = Gun::new(Kind::Minigun, [0., 0.], 120., 70., 0., 0.);
        assert_eq!((gun.max_yaw, gun.max_pitch, gun.min_pitch), (90., 60., -30.));
        assert_eq!(Kind::of("prop_minigun"), Some(Kind::FiftyCal));
        assert_eq!(Kind::FiftyCal.model("models/w_models/weapons/w_minigun.mdl"), "models/w_models/weapons/50cal.mdl");
    }

    #[test]
    fn use_needs_the_user_behind_the_gun_and_stands_them_there() {
        let gun = Gun::new(Kind::FiftyCal, [0., 90.], 90., 60., -30., 0.);
        let origin = Vec3::new(0., 0., 0.);
        assert!(gun.on_controls(origin, Vec3::new(0., -40., 0.)));
        assert!(gun.on_controls(origin, Vec3::new(30., -40., 0.)));
        assert!(!gun.on_controls(origin, Vec3::new(50., -40., 0.)));
        assert!(!gun.on_controls(origin, Vec3::new(0., 40., 0.)));
        assert_eq!(character_scale("models/survivors/survivor_namvet.mdl"), 1.);
        assert_eq!(character_scale("models/survivors/survivor_teenangst.mdl"), 0.888);
        let stand = gun.stand_position(origin, 90., character_scale("models/survivors/survivor_coach.mdl"));
        assert!((stand - Vec3::new(0., -31.5, 0.)).length() < 1e-4);
        let l4d1 = Gun::new(Kind::Minigun, [0., 0.], 90., 60., -30., 0.);
        assert!((l4d1.stand_position(origin, 0., 0.5) - Vec3::new(-36., 0., 0.)).length() < 1e-4);
        assert_eq!(eye_height(0.), 54.);
        assert_eq!(eye_height(-30.), 54.);
        assert!((eye_height(45.) - 58.).abs() < 1e-5);
        assert!((eye_height(90.) - 62.).abs() < 1e-5);
    }

    #[test]
    fn fifty_cal_fires_on_its_think_grid_and_overheats_after_fifteen_seconds() {
        let mut gun = Gun::new(Kind::FiftyCal, [0., 90.], 90., 60., -30., 0.);
        gun.mount(0., false, TICK);
        let fire = Buttons { attack: true, release: false, can_attack: true };
        let events = run(&mut gun, 0., 1., fire);
        // Thinks every 2 ticks (0.05 s rounds to 1.5 ticks -> 2); a round
        // needs 0.125 s since the last, so one every 4 ticks: 7.5 a second.
        let shots = events.iter().filter(|e| matches!(e, Event::FiftyShot)).count();
        assert_eq!(shots, 7);
        assert_eq!(events.iter().filter(|e| **e == Event::FireStart).count(), 1);
        let events = run(&mut gun, 1., 15., fire);
        assert!(gun.overheated);
        assert!(events.contains(&Event::Overheated));
        // Overheated: 60 s to cool fully (penalty 60 / cooldown 60 = 0).
        run(&mut gun, 16., 30., Buttons::default());
        assert!(gun.overheated && gun.heat > 0.);
        run(&mut gun, 46., 31., Buttons::default());
        assert!(!gun.overheated);
        // Bots never heat it.
        let mut bot = Gun::new(Kind::FiftyCal, [0., 90.], 90., 60., -30., 0.);
        bot.mount(0., true, TICK);
        run(&mut bot, 0., 20., fire);
        assert_eq!(bot.heat, 0.);
    }

    #[test]
    fn fifty_cal_holds_its_user_for_the_mount_cooldown() {
        let mut gun = Gun::new(Kind::FiftyCal, [0., 90.], 90., 60., -30., 0.);
        gun.mount(0., false, TICK);
        let leave = Buttons { attack: false, release: true, can_attack: true };
        let events = run(&mut gun, 0., 0.4, leave);
        assert!(gun.owner && !events.contains(&Event::Dismounted));
        let events = run(&mut gun, 0.4, 0.3, leave);
        assert!(!gun.owner && events.contains(&Event::Dismounted));
    }

    #[test]
    fn minigun_spins_up_then_fires_1500_a_minute_and_overheats() {
        let mut gun = Gun::new(Kind::Minigun, [0., 90.], 90., 60., -30., 0.);
        gun.mount(0., false, TICK);
        let fire = Buttons { attack: true, release: false, can_attack: true };
        // 15/s spin up from 0 to 15: a second of AngleThinks before rounds.
        let events = run(&mut gun, 0., 1.2, fire);
        assert!(events.contains(&Event::FireStart));
        assert_eq!(gun.minigun_sound(), Some("Minigun.Fire"));
        let events = run(&mut gun, 1.2, 4., fire);
        let bullets = events.iter().filter(|e| matches!(e, Event::MinigunBullet { .. })).count();
        assert!((95..=105).contains(&bullets), "{bullets}");
        let effects = events.iter().filter(|e| matches!(e, Event::MinigunBullet { effects: true, .. })).count();
        assert_eq!(effects, events.iter().filter(|e| **e == Event::Fired).count());
        // Overheats 20 s of full-speed fire, then 3 s to cool.
        // Heat climbs from 1.2 s (barrel at speed): full at 21.1 s.
        run(&mut gun, 5.2, 17., fire);
        assert!(gun.overheated && !gun.firing);
        assert_eq!(gun.minigun_sound(), Some("Minigun.SpinDown"));
        // 3 s to cool from full; the barrel stops 3.75 s after it slows.
        run(&mut gun, 22.2, 3.2, Buttons::default());
        assert!(!gun.overheated);
        assert_eq!(gun.minigun_sound(), None);
    }

    #[test]
    fn mounted_bullets_scale_friendly_damage_by_difficulty() {
        use crate::campaign_settings::Difficulty::*;
        use crate::friendly_fire::friendly_damage;
        let heavy = crate::infected_population::Kind::Common.max_health();
        assert_eq!(friendly_damage(heavy, Easy, false), 0.);
        assert_eq!(friendly_damage(heavy, Normal, false), 1.75);
        assert_eq!(friendly_damage(heavy, Expert, false), 25.);
        assert_eq!(friendly_damage(minigun_damage(), Normal, false), 1.12);
    }

    #[test]
    fn minigun_targets_inside_the_seven_degree_cone_one_roll_in_four() {
        let origin = Vec3::ZERO;
        let forward = Vec3::X;
        let half = Vec3::new(13., 13., 36.);
        let ahead = Vec3::new(500., 30., 0.);
        assert!(minigun_in_cone(origin, forward, ahead, ahead - half, ahead + half, 25).is_some());
        assert!(minigun_in_cone(origin, forward, ahead, ahead - half, ahead + half, 26).is_none());
        let wide = Vec3::new(500., 200., 0.);
        assert!(minigun_in_cone(origin, forward, wide, wide - half, wide + half, 0).is_none());
        let behind = Vec3::new(-500., 0., 0.);
        assert!(minigun_in_cone(origin, forward, behind, behind - half, behind + half, 0).is_none());
        assert_eq!(minigun_damage(), 32.);
        assert_eq!(minigun_effect_damage(), 320.);
        // Every body up to 1000 kg gets the same 128 in/s (3.25 m/s) kick.
        for mass in [5_f32, 100., 1000.] {
            assert!((minigun_effect_impulse(mass) / mass - 128. * UNIT).abs() < 1e-4);
        }
        assert!((minigun_effect_impulse(1500.) / 1500. - 320. * UNIT).abs() < 1e-3);
        assert_eq!(think_delay(0.05, TICK), 2. * TICK);
        assert_eq!(think_delay(0.2, TICK), 6. * TICK);
    }
}
