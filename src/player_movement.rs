//! Movement parameters measured in the installed original Hotel fixtures.
use crate::collision::UNIT;
use bevy::prelude::*;
pub const JUMP: f32 = 249.8 * UNIT;
pub const GRAVITY: f32 = 800. * UNIT;
pub const JUMP_DUCK_SHIFT: f32 = 18. * UNIT;
/// Source-style presentation smoothing. Physics feet/hulls remain authoritative.
#[derive(Default)]
pub(crate) struct StairView {
    height: Option<f32>,
    eye: Option<f32>,
    position: Option<Vec3>,
}
impl StairView {
    pub fn sample(&mut self, feet: Vec3, eye: f32, grounded: bool, allow: bool, dt: f32) -> f32 {
        let teleport = self
            .position
            .is_some_and(|p| p.distance_squared(feet) >= 1.);
        let reset = !allow || !grounded || teleport || self.eye != Some(eye);
        let mut height = self.height.unwrap_or(feet.y);
        if reset {
            height = feet.y;
        } else {
            let difference = feet.y - height;
            let movement = (150. * UNIT * dt.max(0.)).min(difference.abs());
            height += difference.signum() * movement;
            height = height.clamp(feet.y - 18. * UNIT, feet.y + 18. * UNIT);
        }
        self.height = Some(height);
        self.eye = Some(eye);
        self.position = Some(feet);
        height
    }
}
#[derive(Clone, Copy, Default)]
pub(crate) struct Stance {
    pub fraction: f32,
    pub jump_duck: bool,
}
impl Stance {
    pub fn update(&mut self, held: bool, can_stand: bool, dt: f32) {
        if self.jump_duck {
            self.fraction = 1.;
            return;
        }
        if held {
            self.fraction = (self.fraction + dt / 0.4).min(1.);
        } else if can_stand {
            self.fraction = (self.fraction - dt / 0.2).max(0.);
        }
    }
    pub fn eye(&self) -> f32 {
        let f = self.fraction * self.fraction * (3. - 2. * self.fraction);
        (62. - 18. * f) * UNIT
    }
}
/// Upright survivor run speed in Source units/sec, in the order of
/// `CTerrorPlayer::GetRunTopSpeed` (sharedterrorplayer.cpp; server 102c9940):
/// adrenaline 260; on fumes (last point of health of the last life) 85;
/// wading: the lower of the limp and wade speeds when limping, else the wade
/// speed; 150 below survivor_limp_health (40, temporary health included);
/// else 220. `wade` is `Some(wade_speed(..))` while water reaches the feet.
/// `weapon` is the held weapon's own limit. `server` is an Xbox host's word
/// for it (it knows things we do not), which replaces these rules.
pub fn survivor_run_speed(
    weapon: f32,
    health: f32,
    dying: bool,
    adrenaline: bool,
    wade: Option<f32>,
    server: Option<f32>,
) -> f32 {
    let limping = health < 40.;
    match (server, wade) {
        // Only adrenaline runs faster than the weapon allows.
        (Some(speed), _) if speed > 220. => speed,
        (Some(speed), _) => weapon.min(speed),
        (None, _) if adrenaline => 260.,
        (None, _) if dying => weapon.min(85.),
        (None, Some(wade)) if limping => weapon.min(wade.min(150.)),
        (None, Some(wade)) => weapon.min(wade),
        (None, None) if limping => weapon.min(150.),
        (None, None) => weapon.min(220.),
    }
}
/// SURVIVOR_WADE_SPEED (115), or SURVIVOR_WADE_SPEED_VS (170) when infected
/// are played by people (terrorshared.h).
pub fn wade_speed(player_zombies: bool) -> f32 {
    if player_zombies { 170. } else { 115. }
}
/// `CGameMovement::CheckWater` at WL_Feet: water or slime one unit above the
/// feet at the hull's centre (the same point when incapacitated).
pub(crate) fn feet_in_water(collision: &crate::collision::Collision, feet: Vec3) -> bool {
    collision.world_water(feet + Vec3::Y * UNIT)
}
/// The wade speed for a survivor standing at `feet`, if water reaches them.
pub(crate) fn wading(collision: &crate::collision::Collision, feet: Vec3) -> Option<f32> {
    feet_in_water(collision, feet).then(|| wade_speed(crate::game_modes::current().player_zombies))
}
/// Infected locomotion cap in game Source units per second, shared by all
/// playable classes. Crouch and walk are absolute caps, not fractions.
pub(crate) fn infected_locomotion_speed(
    class: crate::special_infected::SpecialClass, ghost: bool, crouched: bool, walking: bool,
) -> f32 {
    if crouched {
        75.
    } else if walking {
        if class == crate::special_infected::SpecialClass::Tank { 100. } else { 85. }
    } else if ghost {
        450.
    } else {
        class.speed()
    }
}

/// Ghost ground acceleration ramps up as horizontal speed increases.
pub(crate) fn ghost_ground_accel_scale(speed: f32) -> f32 {
    if speed > 320. { 0.8 } else if speed > 220. { 0.7 } else { 0.5 }
}

pub fn horizontal(velocity: Vec3, wish: Vec3, speed: f32, ground: bool, dt: f32) -> Vec3 {
    horizontal_with_acceleration(velocity, wish, speed, speed, ground, dt)
}
pub fn horizontal_with_acceleration(
    velocity: Vec3,
    wish: Vec3,
    speed: f32,
    acceleration_speed: f32,
    ground: bool,
    dt: f32,
) -> Vec3 {
    let mut v = Vec3::new(velocity.x, 0., velocity.z);
    if ground {
        let magnitude = v.length();
        if magnitude > 0. {
            let drop = magnitude.max(75. * UNIT) * 4. * dt;
            v *= ((magnitude - drop).max(0.)) / magnitude;
        }
    }
    let direction = wish.normalize_or_zero();
    let cap = if ground { speed } else { speed.min(30. * UNIT) };
    let add = cap - v.dot(direction);
    if add > 0. && direction != Vec3::ZERO {
        v += direction * add.min(if ground { 5. } else { 10. } * acceleration_speed * dt);
    }
    Vec3::new(v.x, velocity.y, v.z)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_infected_class_uses_absolute_stance_caps_and_ghost_acceleration() {
        use crate::special_infected::SpecialClass;
        for class in SpecialClass::ALL {
            assert_eq!(infected_locomotion_speed(class, false, false, false), class.speed());
            assert_eq!(infected_locomotion_speed(class, false, true, false), 75.);
            assert_eq!(infected_locomotion_speed(class, true, false, false), 450.);
            assert_eq!(infected_locomotion_speed(class, true, true, true), 75.);
            assert_eq!(infected_locomotion_speed(class, true, false, true),
                if class == SpecialClass::Tank { 100. } else { 85. });
        }
        assert_eq!(ghost_ground_accel_scale(220.), 0.5);
        assert_eq!(ghost_ground_accel_scale(221.), 0.7);
        assert_eq!(ghost_ground_accel_scale(321.), 0.8);
    }

    #[test]
    fn survivors_limp_at_150_and_follow_an_xbox_hosts_speed() {
        let run = |health, dying, adrenaline, server| survivor_run_speed(220., health, dying, adrenaline, None, server);
        assert_eq!(run(100., false, false, None), 220.);
        assert_eq!(run(40., false, false, None), 220.);
        assert_eq!(run(39.9, false, false, None), 150.);
        assert_eq!(run(1., true, false, None), 85.);
        assert_eq!(run(1., true, true, None), 260.);
        // A slow weapon stays slow.
        assert_eq!(survivor_run_speed(100., 100., false, false, None, None), 100.);
        assert_eq!(survivor_run_speed(100., 100., false, false, None, Some(220.)), 100.);
        // The host's value replaces ours in both directions.
        assert_eq!(run(100., false, false, Some(150.)), 150.);
        assert_eq!(run(10., false, false, Some(220.)), 220.);
        assert_eq!(run(10., false, false, Some(260.)), 260.);
        assert_eq!(run(100., false, true, Some(220.)), 220.);
    }
    #[test]
    fn wading_survivors_follow_get_run_top_speed_order() {
        let (coop, versus) = (Some(wade_speed(false)), Some(wade_speed(true)));
        let run = |health, dying, adrenaline, wade| survivor_run_speed(220., health, dying, adrenaline, wade, None);
        assert_eq!(run(100., false, false, coop), 115.);
        assert_eq!(run(100., false, false, versus), 170.);
        // Limping through water never beats limping on land.
        assert_eq!(run(30., false, false, coop), 115.);
        assert_eq!(run(30., false, false, versus), 150.);
        // Adrenaline and the last point of health come first.
        assert_eq!(run(30., false, true, coop), 260.);
        assert_eq!(run(1., true, false, versus), 85.);
        // A slower weapon still caps the wade.
        assert_eq!(survivor_run_speed(100., 100., false, false, versus, None), 100.);
        // An Xbox host's speed replaces the water rule too.
        assert_eq!(survivor_run_speed(220., 100., false, false, coop, Some(220.)), 220.);
    }
    #[test]
    fn stairs_ease_both_directions_and_reset_for_air_crouch_platforms_and_teleports() {
        let feet = |units| Vec3::Y * (units * UNIT);
        for direction in [-1., 1.] {
            let mut view = StairView::default();
            assert_eq!(
                view.sample(feet(100.), EYE_TEST, true, true, 1. / 120.),
                100. * UNIT
            );
            let target = 100. + direction * 12.;
            let first = view.sample(feet(target), EYE_TEST, true, true, 1. / 120.);
            assert!(((first / UNIT - 100.) - direction * 1.25).abs() < 0.001);
            for _ in 0..12 {
                view.sample(feet(target), EYE_TEST, true, true, 1. / 120.);
            }
            assert!(
                (view.sample(feet(target), EYE_TEST, true, true, 1. / 120.) / UNIT - target).abs()
                    < 0.001
            );
            assert_eq!(
                view.sample(feet(80.), EYE_TEST, false, true, 1. / 120.),
                80. * UNIT
            );
            assert_eq!(
                view.sample(feet(90.), 44. * UNIT, true, true, 1. / 120.),
                90. * UNIT
            );
            assert_eq!(
                view.sample(feet(70.), 44. * UNIT, true, false, 1. / 120.),
                70. * UNIT
            );
            assert_eq!(
                view.sample(feet(200.), 44. * UNIT, true, true, 1. / 120.),
                200. * UNIT
            );
        }
    }
    const EYE_TEST: f32 = 62. * UNIT;
    #[test]
    fn stair_camera_offset_is_bounded_and_rate_is_frame_partition_independent() {
        let mut a = StairView::default();
        let mut b = StairView::default();
        for view in [&mut a, &mut b] {
            view.sample(Vec3::ZERO, EYE_TEST, true, true, 0.);
        }
        for _ in 0..6 {
            a.sample(Vec3::Y * (12. * UNIT), EYE_TEST, true, true, 1. / 60.);
        }
        for _ in 0..12 {
            b.sample(Vec3::Y * (12. * UNIT), EYE_TEST, true, true, 1. / 120.);
        }
        assert!((a.height.unwrap() - b.height.unwrap()).abs() < 1e-5);
        let value = a.sample(Vec3::Y * (-12. * UNIT), EYE_TEST, true, true, 1. / 120.);
        assert!((value + 12. * UNIT).abs() <= 18. * UNIT + 1e-5);
    }
    #[test]
    fn original_ground_velocity_steps_and_stop_friction() {
        let mut v = Vec3::ZERO;
        for expected in [36.666667, 63.333333, 90., 114.666667, 136.044444] {
            v = horizontal(v, Vec3::X, 220. * UNIT, true, 1. / 30.);
            assert!((v.x / UNIT - expected).abs() < 0.003);
        }
        v = horizontal(
            Vec3::X * 220. * UNIT,
            Vec3::ZERO,
            220. * UNIT,
            true,
            1. / 30.,
        );
        assert!((v.x / UNIT - 190.666667).abs() < 0.003);
        let crouch = horizontal(Vec3::X * 12.5 * UNIT, Vec3::X, 75. * UNIT, true, 1. / 30.);
        assert!((crouch.x / UNIT - 15.).abs() < 0.003);
    }
    #[test]
    fn stance_matches_eye_curve_and_cannot_stand_under_obstacle() {
        let mut s = Stance::default();
        s.update(true, true, 0.2);
        assert!((s.eye() / UNIT - 53.).abs() < 0.001);
        s.update(true, true, 0.2);
        assert!((s.eye() / UNIT - 44.).abs() < 0.001);
        s.update(false, false, 1.);
        assert_eq!(s.fraction, 1.);
        s.update(false, true, 0.2);
        assert!((s.eye() / UNIT - 62.).abs() < 0.001);
    }
}
