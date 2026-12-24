//! Authored pellet counts/scatter and distance attenuation; retail spread with Source shared random numbers.
use crate::game_state::Weapon;
use bevy::prelude::*;

/// GetAmmoDef entries for hitscan survivor weapons. Force is in Source
/// units per pellet, before the TraceBulletSegment scale.
#[derive(Clone, Copy, Debug)]
pub struct BulletAmmo {
    pub flags: u32,
    pub force: f32,
}
impl BulletAmmo {
    pub fn lookup(name: &str) -> Option<Self> {
        use crate::infected_gore::{DMG_BULLET, DMG_BUCKSHOT, DMG_DISMEMBER, DMG_EXPLOSIVE_BULLET};
        let (extra, force) = match name {
            "AMMO_TYPE_PISTOL" | "weapon_pistol" | "weapon_pistol_dual" => (0, 2400.),
            "AMMO_TYPE_SMG" | "weapon_smg" | "weapon_smg_silenced" | "weapon_smg_mp5" => (0, 2000.),
            "AMMO_TYPE_SHOTGUN" | "AMMO_TYPE_AUTOSHOTGUN" | "weapon_pumpshotgun"
            | "weapon_shotgun_chrome" | "weapon_autoshotgun" | "weapon_shotgun_spas" =>
                (DMG_DISMEMBER | DMG_BUCKSHOT, 800.),
            "AMMO_TYPE_M60" | "weapon_rifle_m60" => (DMG_DISMEMBER | DMG_EXPLOSIVE_BULLET, 2400.),
            "AMMO_TYPE_ASSAULTRIFLE" | "AMMO_TYPE_PISTOL_MAGNUM" | "AMMO_TYPE_HUNTINGRIFLE"
            | "AMMO_TYPE_SNIPERRIFLE" | "weapon_pistol_magnum" | "weapon_rifle" | "weapon_rifle_ak47"
            | "weapon_rifle_desert" | "weapon_rifle_sg552" | "weapon_hunting_rifle"
            | "weapon_sniper_military" | "weapon_sniper_scout" | "weapon_sniper_awp" =>
                (DMG_DISMEMBER, 2400.),
            _ => return None,
        };
        Some(Self { flags: DMG_BULLET | extra, force })
    }

    pub fn impact(self, direction: Vec3, upgrade: Option<crate::upgrades::Kind>) -> (u32, Vec3) {
        use crate::infected_gore::{DMG_BLAST, DMG_BUCKSHOT, DMG_DISMEMBER};
        let (extra, scale) = match upgrade {
            Some(crate::upgrades::Kind::Explosive) => (DMG_DISMEMBER | DMG_BLAST | (1 << 23),
                if self.flags & DMG_BUCKSHOT != 0 { 4. } else { 2. }),
            Some(crate::upgrades::Kind::Incendiary) => (8, 0.4),
            None => (0, 0.4),
        };
        (self.flags | extra, direction.normalize_or_zero() * self.force * scale)
    }
}
#[derive(Clone, Copy, Default)]
pub struct Accuracy {
    pub duck: f32,
    pub stand: f32,
    pub air: f32,
    pub movement: f32,
    pub per_shot: f32,
    pub maximum: f32,
    pub decay: f32,
}
impl Accuracy {
    /// The spread a gun settles to (server 103e8e60), in degrees. On the
    /// ground: the stance minimum plus the movement share, speed capped at
    /// 220 units/s and scaled by 0.75 standing or 0.5 crouched; in the air:
    /// MaxMovementSpread. Incapacitated (not the Magnum) adds
    /// survivor_incapacitated_accuracy_penalty 0.4 x 10, a tongue drag
    /// tongue_victim_accuracy_penalty 0.133 x 10; a laser sight scales it by
    /// upgrade_laser_sight_spread_factor 0.4.
    pub fn target(self, grounded: bool, duck: bool, speed: f32, penalties: Penalties) -> f32 {
        let (min, factor) = if grounded {
            (
                if duck && !penalties.incap { self.duck } else { self.stand },
                speed.clamp(0., 220.) * if duck { 0.5 } else { 0.75 },
            )
        } else {
            (self.air, 220.)
        };
        let mut target = (self.movement - min) * factor / 220. + min;
        if penalties.incap && !penalties.magnum {
            target += 0.4 * 10.;
        }
        if penalties.dragged {
            target += 0.133 * 10.;
        }
        if penalties.laser {
            target *= 0.4;
        }
        target
    }
    /// One tick of the spread easing toward `target` (SpreadDecay per
    /// second, clamped to 0..90).
    pub fn ease(self, spread: f32, target: f32, dt: f32) -> f32 {
        (spread - self.decay * dt * (spread - target)).clamp(0., 90.)
    }
    /// The spread after a shot (103e7090): + SpreadPerShot (x0.4 with a
    /// laser sight), capped at MaxSpread.
    pub fn after_shot(self, spread: f32, laser: bool) -> f32 {
        (spread + self.per_shot * if laser { 0.4 } else { 1. }).min(self.maximum)
    }
}
/// `CTerrorGun::DoViewPunch` (z_gun_vertical_punch 1, z_gun_horiz_punch 0):
/// the pitch kick in degrees, VerticalPunch x2 in the air, x0.5 crouched and
/// still, x0.9 crouched, x1.25 moving (over 5 units/s), else x1.
pub fn kick(vertical: f32, grounded: bool, crouched: bool, moving: bool) -> f32 {
    vertical
        * if !grounded {
            2.
        } else if crouched {
            if moving { 0.9 } else { 0.5 }
        } else if moving {
            1.25
        } else {
            1.
        }
}
/// `aim` raised by `punch` degrees of pitch (punch positive kicks up).
pub fn punched(aim: Vec3, punch: f32) -> Vec3 {
    let aim = aim.normalize_or_zero();
    if punch == 0. || aim == Vec3::ZERO {
        return aim;
    }
    let yaw = aim.x.atan2(-aim.z);
    let pitch = aim.y.clamp(-1., 1.).asin() + punch.to_radians();
    Vec3::new(yaw.sin() * pitch.cos(), pitch.sin(), -yaw.cos() * pitch.cos())
}
/// Conditions that raise or lower a gun's spread.
#[derive(Clone, Copy, Default)]
pub struct Penalties {
    pub incap: bool,
    pub magnum: bool,
    pub dragged: bool,
    pub laser: bool,
}
pub fn directions(weapon: &Weapon, rotation: Quat, shot: u64) -> Vec<Vec3> {
    directions_with_spread(weapon, rotation, shot, 0.)
}
/// A laser sight changes the spread value (Accuracy::target/after_shot),
/// not the pellet pattern (FireBullet 103c7470 ignores upgrades).
pub fn directions_with_upgrade(
    weapon: &Weapon,
    rotation: Quat,
    shot: u64,
    cone: f32,
    _laser: bool,
) -> Vec<Vec3> {
    directions_with_spread(weapon, rotation, shot, cone)
}
/// Retail shot directions, with Source's shared random numbers.
/// `CTerrorGun::FireBullet` adds `SharedRandomFloat("CTerrorGun::FireBullet
/// HorizSpread", -spread, spread)` to the eye pitch and the "VertSpread"
/// draw to the eye yaw (the names are swapped in the original). Every pellet
/// starts from those angles. In `CTerrorPlayer::FireBullet` the first pellet
/// flies exactly there; pellet n (additional seed n+1) adds a polar offset:
/// radius "Spread" in +-PelletScatterYaw at angle "SpreadDir" x 2, the pitch
/// part scaled by PelletScatterPitch / PelletScatterYaw. Offsets are added to
/// the absolute angles before `AngleVectors`, so yaw spread narrows when
/// looking up or down. `shot` stands in for the user command number whose
/// `random_seed` retail uses (`MD5_PseudoRandom(command) & 0x7fffffff`).
pub fn directions_with_spread(weapon: &Weapon, rotation: Quat, shot: u64, cone: f32) -> Vec<Vec3> {
    use crate::shared_random::{command_seed, shared_float};
    let seed = command_seed(shot as u32);
    let (eye_pitch, eye_yaw) = source_angles(rotation * Vec3::NEG_Z);
    let pitch = eye_pitch + shared_float(seed, "CTerrorGun::FireBullet HorizSpread", -cone, cone, 0);
    let yaw = eye_yaw + shared_float(seed, "CTerrorGun::FireBullet VertSpread", -cone, cone, 0);
    let (scatter_pitch, scatter_yaw) = (weapon.scatter.x, weapon.scatter.y);
    let pitch_scale = if scatter_pitch != 0. && scatter_yaw != 0. { scatter_pitch / scatter_yaw } else { 1. };
    (0..weapon.pellets.max(1) as i32)
        .map(|pellet| {
            let additional = pellet + 1;
            let (mut p, mut y) = (pitch, yaw);
            if scatter_yaw != 0. && pellet > 0 {
                let amount = shared_float(seed, "CTerrorPlayer::FireBullet Spread", -scatter_yaw, scatter_yaw, additional);
                let direction = shared_float(seed, "CTerrorPlayer::FireBullet SpreadDir", 0., 180., additional)
                    * 2.
                    * std::f32::consts::PI
                    / 180.;
                let (sin, cos) = direction.sin_cos();
                p += amount * sin * pitch_scale;
                y += amount * cos;
            }
            source_forward(p, y)
        })
        .collect()
}
/// Source pitch/yaw (degrees; pitch positive down) of a world direction.
/// World axes: Source (x, y, z) = (x, -z, y).
fn source_angles(forward: Vec3) -> (f32, f32) {
    let (x, y, z) = (forward.x, -forward.z, forward.y);
    let yaw = y.atan2(x).to_degrees();
    let pitch = (-z).atan2((x * x + y * y).sqrt()).to_degrees();
    (pitch, yaw)
}
/// `AngleVectors` forward, back in world axes.
fn source_forward(pitch: f32, yaw: f32) -> Vec3 {
    let (sp, cp) = pitch.to_radians().sin_cos();
    let (sy, cy) = yaw.to_radians().sin_cos();
    let (x, y, z) = (cp * cy, cp * sy, -sp);
    Vec3::new(x, z, -y)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retail_spread_targets_and_easing() {
        let a = Accuracy { duck: 0.05, stand: 0.4, air: 1.5, movement: 5., per_shot: 1., maximum: 30., decay: 5. };
        let none = Penalties::default();
        assert_eq!(a.target(true, false, 0., none), 0.4);
        assert_eq!(a.target(true, true, 0., none), 0.05);
        // Full speed standing: 0.75 of the movement share.
        assert!((a.target(true, false, 220., none) - (0.4 + 4.6 * 0.75)).abs() < 1e-5);
        assert!((a.target(true, false, 400., none) - a.target(true, false, 220., none)).abs() < 1e-6);
        assert_eq!(a.target(false, false, 0., none), 5.);
        let incap = Penalties { incap: true, ..none };
        assert!((a.target(true, true, 0., incap) - 4.4).abs() < 1e-5);
        assert!((a.target(true, false, 0., Penalties { laser: true, ..none }) - 0.16).abs() < 1e-6);
        assert_eq!(a.after_shot(29.5, false), 30.);
        assert!((a.after_shot(0., true) - 0.4).abs() < 1e-6);
        // Easing: SpreadDecay x dt of the gap per tick.
        assert!((a.ease(10., 0.4, 0.1) - (10. - 0.5 * 9.6)).abs() < 1e-5);
    }
    #[test]
    fn aim_spread_adds_to_absolute_angles_like_retail() {
        let w = crate::game_state::tests_weapon();
        // Looking 60 degrees up, a yaw offset moves the shot by yaw x cos(60).
        let up = Quat::from_rotation_x(60f32.to_radians());
        for shot in 0..20 {
            let ray = directions_with_spread(&w, up, shot, 4.)[0];
            let (pitch, yaw) = source_angles(ray);
            let seed = crate::shared_random::command_seed(shot as u32);
            let h = crate::shared_random::shared_float(seed, "CTerrorGun::FireBullet HorizSpread", -4., 4., 0);
            let v = crate::shared_random::shared_float(seed, "CTerrorGun::FireBullet VertSpread", -4., 4., 0);
            assert!((pitch - (-60. + h)).abs() < 1e-3, "{pitch} {h}");
            assert!((yaw - (90. + v)).abs() < 1e-3, "{yaw} {v}");
        }
    }
    #[test]
    fn pellets_use_retail_seed_order() {
        let mut w = crate::game_state::tests_weapon();
        w.pellets = 3;
        w.scatter = Vec2::new(2.5, 5.);
        let rays = directions_with_spread(&w, Quat::IDENTITY, 7, 0.);
        let seed = crate::shared_random::command_seed(7);
        let amount = crate::shared_random::shared_float(seed, "CTerrorPlayer::FireBullet Spread", -5., 5., 3);
        let dir = crate::shared_random::shared_float(seed, "CTerrorPlayer::FireBullet SpreadDir", 0., 180., 3)
            * 2. * std::f32::consts::PI / 180.;
        let (pitch, yaw) = source_angles(rays[2]);
        assert!((pitch - amount * dir.sin() * 0.5).abs() < 1e-3);
        assert!((yaw - (90. + amount * dir.cos())).abs() < 1e-3);
    }
    #[test]
    fn laser_leaves_the_pellet_pattern_alone() {
        let mut weapon = crate::game_state::tests_weapon();
        weapon.pellets = 8;
        weapon.scatter = Vec2::splat(5.);
        assert_eq!(
            directions_with_upgrade(&weapon, Quat::IDENTITY, 42, 4., false),
            directions_with_upgrade(&weapon, Quat::IDENTITY, 42, 4., true)
        );
    }
    #[test]
    fn pellet_spread_is_stable_normalized_and_bounded() {
        let mut w = crate::game_state::tests_weapon();
        w.pellets = 10;
        w.scatter = Vec2::splat(5.);
        let rays = directions(&w, Quat::IDENTITY, 12);
        assert_eq!(rays.len(), 10);
        assert_eq!(rays, directions(&w, Quat::IDENTITY, 12));
        assert!(
            rays.iter()
                .all(|r| (r.length() - 1.).abs() < 0.001 && r.dot(Vec3::NEG_Z) > 0.98)
        );
        assert_ne!(rays[0], rays[1]);
    }
    #[test]
    fn retail_first_pellet_is_centred_and_scatter_is_a_disc() {
        let mut w = crate::game_state::tests_weapon();
        w.pellets = 10;
        w.scatter = Vec2::new(5., 10.);
        for shot in 0..50 {
            let rays = directions(&w, Quat::IDENTITY, shot);
            assert!(rays[0].distance(Vec3::NEG_Z) < 1e-6);
            for r in &rays[1..] {
                // Yaw within the yaw scatter, pitch within half of it.
                let yaw = r.x.atan2(-r.z).to_degrees().abs();
                let pitch = r.y.asin().to_degrees().abs();
                assert!(yaw <= 10.001 && pitch <= 5.001, "{yaw} {pitch}");
                assert!((yaw / 10.).powi(2) + (pitch / 5.).powi(2) <= 1.01);
            }
        }
    }
}
