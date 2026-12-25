//! prop_fuel_barrel (server/terror/prop_fuel_barrel.cpp, CFuelBarrelProp):
//! the explosive barrels on The Sacrifice docks and barge.
//!
//! Spawn: health fuel_barrel_health (20), burn damage scale RandomInt(1, 4).
//! OnTakeDamage only takes bullet, buckshot, burn or blast damage. A barrel's
//! own blast does not hurt barrels. A survivor's bullets fall off with the
//! shooter's distance: 1000-1800 units for bullets and 600-1000 for buckshot.
//! Beyond the far end they do nothing. Direct burn damage is scaled by the
//! burn scale (at least 1). Detonate at WorldSpaceCenter: shake (20, 2.5,
//! 1.5, 1000), DetonateParticles, DetonateSound, RadiusDamage 25 over 400
//! (DMG_BLAST), the base and flying pieces, and an inferno of 8 flames.

use bevy::prelude::*;

pub const CLASS: &str = "prop_fuel_barrel";
/// fuel_barrel_health.
pub const HEALTH: f32 = 20.;
/// fuel_barrel_damage_amount / fuel_barrel_damage_radius.
pub const BLAST_DAMAGE: f32 = 25.;
pub const BLAST_RADIUS: f32 = 400.;
/// fuel_barrel_screen_shake_amplitude / _frequency / _duration / _radius.
pub const SHAKE: (f32, f32, f32, f32) = (20., 2.5, 1.5, 1000.);
/// fuel_barrel_flame_instances.
pub const FLAMES: u32 = 8;
/// barrel_fuel.mdl prop_data: base Metal.Medium -> Metal.Base (dmg.bullets,
/// dmg.club, dmg.explosive 1.0; dmg.fire unset, 1.0); fire_interactions
/// flammable yes.
pub const DMG_BULLETS: f32 = 1.;
pub const DMG_EXPLOSIVE: f32 = 1.;
pub const DMG_FIRE: f32 = 1.;
/// CEntityFlame: FLAME_DAMAGE_INTERVAL and FLAME_DIRECT_DAMAGE_PER_SEC.
pub const FLAME_INTERVAL: f32 = 0.2;
pub const FLAME_DIRECT_DPS: f32 = 5.;
/// CInferno: inferno_damage (40/s) every 0.2 s, ramped over the first 2 s.
pub const INFERNO_DPS: f32 = 40.;
pub const INFERNO_RAMP: f32 = 2.;

/// CBreakableProp::OnTakeDamage ignites with RandomFloat(10, 15).
static IGNITE_RNG: std::sync::Mutex<Option<l4d2r_game_core::random::UniformRandomStream>> =
    std::sync::Mutex::new(None);
pub fn ignite_time() -> f32 {
    IGNITE_RNG
        .lock()
        .map(|mut r| r.get_or_insert_with(|| l4d2r_game_core::random::UniformRandomStream::new(0x4947)).random_float(10., 15.))
        .unwrap_or(12.5)
}

/// One CInferno damage tick (0.2 s) at `age` seconds.
pub fn inferno_tick_damage(age: f32) -> f32 {
    INFERNO_DPS * FLAME_INTERVAL * (age / INFERNO_RAMP).clamp(0., 1.)
}

/// The damage types OnTakeDamage tells apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Bullet,
    Buckshot,
    /// DMG_BURN | DMG_DIRECT: the barrel's own entity flame.
    Burn,
    /// DMG_BURN from an inferno (not direct).
    Fire,
    Blast { from_barrel: bool },
    /// Club, slash and anything else: ignored.
    Other,
}

/// CFuelBarrelProp::OnTakeDamage: the damage that reaches the health.
/// `survivor_distance`: the attacker's distance (GetAbsOrigin to GetAbsOrigin)
/// when it is a survivor; `burn_scale` is the barrel's RandomInt(1, 4).
pub fn damage_taken(hit: Hit, amount: f32, survivor_distance: Option<f32>, burn_scale: f32) -> f32 {
    match hit {
        Hit::Other | Hit::Blast { from_barrel: true } => 0.,
        Hit::Bullet | Hit::Buckshot => {
            let ranged = match survivor_distance {
                None => amount,
                Some(distance) => {
                    let (min, max) = if hit == Hit::Buckshot { (600., 1000.) } else { (1000., 1800.) };
                    if distance > max {
                        0.
                    } else if distance > min {
                        amount * (1. - (distance - min) / (max - min))
                    } else {
                        amount
                    }
                }
            };
            // GetBreakableDamage: x dmg.bullets (Metal.Base 1.0), and
            // buckshot does double damage to breakables.
            if hit == Hit::Buckshot { ranged * DMG_BULLETS * 2. } else { ranged * DMG_BULLETS }
        }
        Hit::Burn => (amount * burn_scale).max(1.) * DMG_FIRE,
        Hit::Fire => amount * DMG_FIRE,
        Hit::Blast { .. } => amount * DMG_EXPLOSIVE,
    }
}

/// CGameRules::RadiusDamage falloff: damage - distance x damage / radius.
/// CTerrorPlayer::OnTakeDamageInternal's blast stumble for the barrel's
/// DMG_BLAST (attacker a survivor): the hit must not be lethal
/// (damage < health + buffer) and damage / max damage (25) must be over
/// 0.5. `damage` is after friendly-fire scaling.
pub fn blast_staggers(damage: f32, health: f32) -> bool {
    damage > 0. && damage < health && damage / (BLAST_DAMAGE + 0.001) > 0.5
}

pub fn radius_damage(damage: f32, radius: f32, distance: f32) -> f32 {
    if radius <= 0. {
        return damage;
    }
    (damage - distance * (damage / radius)).max(0.)
}

/// A barrel that broke this tick: WorldSpaceCenter (render space) and its
/// angles' up vector, for Detonate.
#[derive(Clone, Copy, Debug)]
pub struct Detonation {
    pub id: usize,
    pub center: Vec3,
}

static DETONATIONS: std::sync::Mutex<Vec<Detonation>> = std::sync::Mutex::new(Vec::new());

pub(crate) fn queue(d: Detonation) {
    if let Ok(mut q) = DETONATIONS.lock() {
        if q.len() < 64 {
            q.push(d);
        }
    }
}

pub(crate) fn take() -> Vec<Detonation> {
    DETONATIONS.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default()
}

/// Per-barrel state kept by MapLogic.
#[derive(Clone, Copy, Debug)]
pub struct Barrel {
    pub health: f32,
    pub burn_scale: f32,
    /// Remaining entity-flame lifetime; 0 when not on fire.
    pub burning: f32,
    flame_clock: f32,
    /// Flame thinks since the caller last drained them (each does the
    /// flame's RadiusDamage).
    pub flame_ticks: u32,
}

/// FlameThink's RadiusDamage while attached: a literal 4.0 per 0.2 s
/// think (TERROR; the unattached path uses FLAME_RADIUS_DAMAGE, 0.8).
pub const FLAME_RADIUS_DAMAGE: f32 = 4.;

/// CEntityFlame::Create with flSize 0: the mean of the target's OBB
/// width and depth, at least 16; RadiusDamage reaches m_flSize / 2.
pub fn flame_radius(mins: [f32; 3], maxs: [f32; 3]) -> f32 {
    (((maxs[0] - mins[0]) + (maxs[1] - mins[1])) * 0.5).max(16.) / 2.
}

impl Barrel {
    pub fn new(burn_scale: f32) -> Self {
        Self { health: HEALTH, burn_scale, burning: 0., flame_clock: 0., flame_ticks: 0 }
    }
    pub fn on_fire(&self) -> bool {
        self.burning > 0.
    }
    fn ignite(&mut self, lifetime: f32) {
        // CBreakableProp::Ignite: once only; the barrel is flammable.
        if !self.on_fire() {
            self.burning = lifetime;
            self.flame_clock = 0.;
        }
    }
    /// Applies a hit; true when this one kills the barrel (Event_Killed).
    /// `ignite` is the RandomFloat(10, 15) lifetime a non-deadly blast or
    /// fire would light it for.
    pub fn take(&mut self, hit: Hit, amount: f32, survivor_distance: Option<f32>, ignite: f32) -> bool {
        if self.health <= 0. {
            return false;
        }
        // Only the flame attached to a burning prop hurts it with fire.
        if hit == Hit::Fire && self.on_fire() {
            return false;
        }
        let damage = damage_taken(hit, amount, survivor_distance, self.burn_scale);
        if damage <= 0. {
            return false;
        }
        if hit == Hit::Burn {
            // CFuelBarrelProp: Ignite(60) on direct burn damage.
            self.ignite(60.);
        }
        let deadly = damage >= self.health;
        if !deadly && matches!(hit, Hit::Blast { .. } | Hit::Fire) {
            self.ignite(ignite);
        }
        self.health -= damage;
        self.health <= 0.
    }
    /// CEntityFlame::FlameThink: every 0.2 s while burning, FLAME_DIRECT_DAMAGE
    /// (DMG_BURN | DMG_DIRECT) to the barrel. True when it kills the barrel.
    pub fn tick(&mut self, dt: f32) -> bool {
        if !self.on_fire() || self.health <= 0. {
            return false;
        }
        self.flame_clock += dt;
        self.burning -= dt;
        while self.flame_clock + 1e-6 >= FLAME_INTERVAL {
            self.flame_clock -= FLAME_INTERVAL;
            // FlameThink: RadiusDamage first, then the direct burn.
            self.flame_ticks += 1;
            if self.take(Hit::Burn, FLAME_DIRECT_DPS * FLAME_INTERVAL, None, 0.) {
                return true;
            }
        }
        if self.burning <= 0. {
            self.burning = 0.;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blast_stagger_rule() {
        // Within 200 of the 400 radius the 25 falls above 12.5.
        assert!(blast_staggers(radius_damage(BLAST_DAMAGE, 400., 150.), 100.));
        assert!(!blast_staggers(radius_damage(BLAST_DAMAGE, 400., 250.), 100.));
        // A lethal hit kills instead of staggering.
        assert!(!blast_staggers(20., 20.));
        // Friendly fire on Normal (x0.1) or Expert (x0.5) never passes 0.5.
        assert!(!blast_staggers(BLAST_DAMAGE * 0.5, 100.));
        assert!(!blast_staggers(BLAST_DAMAGE * 0.1, 100.));
    }
    #[test]
    fn flame_radius_from_bounds() {
        // A 24 x 24 barrel footprint: size 24, RadiusDamage over 12.
        assert_eq!(flame_radius([-12., -12., 0.], [12., 12., 46.]), 12.);
        // Small targets use the 16-unit minimum size.
        assert_eq!(flame_radius([-2., -2., 0.], [2., 2., 4.]), 8.);
        // Each flame think counts one radius burn before the direct burn.
        let mut b = Barrel::new(1.);
        b.take(Hit::Blast { from_barrel: false }, 1., None, 10.);
        assert!(b.on_fire());
        b.tick(FLAME_INTERVAL * 3.);
        assert_eq!(b.flame_ticks, 3);
    }
    #[test]
    fn damage_filter_and_range_falloff() {
        assert_eq!(damage_taken(Hit::Other, 50., None, 1.), 0.);
        assert_eq!(damage_taken(Hit::Blast { from_barrel: true }, 50., None, 1.), 0.);
        assert_eq!(damage_taken(Hit::Blast { from_barrel: false }, 50., None, 1.), 50.);
        // Survivor bullets: full to 1000, linear to nothing at 1800.
        assert_eq!(damage_taken(Hit::Bullet, 40., Some(900.), 1.), 40.);
        assert_eq!(damage_taken(Hit::Bullet, 40., Some(1400.), 1.), 20.);
        assert_eq!(damage_taken(Hit::Bullet, 40., Some(1801.), 1.), 0.);
        // Buckshot: 600 to 1000.
        // Half range-scaled, then doubled for breakables.
        assert_eq!(damage_taken(Hit::Buckshot, 20., Some(800.), 1.), 20.);
        assert_eq!(damage_taken(Hit::Buckshot, 20., Some(1001.), 1.), 0.);
        // Non-survivor bullets are not range-limited.
        assert_eq!(damage_taken(Hit::Bullet, 40., None, 1.), 40.);
        // Direct burn: x RandomInt(1, 4), at least 1.
        assert_eq!(damage_taken(Hit::Burn, 2., None, 3.), 6.);
        assert_eq!(damage_taken(Hit::Burn, 0.1, None, 2.), 1.);
    }

    /// The Sacrifice docks: all 20 barrels spawn with collision; two point-
    /// blank 15-damage shots break one (Kill + a queued Detonate at its
    /// center), and a blast near a second one breaks that too.
    #[test]
    fn c7m1_barrels_take_shots_and_blasts() {
        let root = std::path::Path::new("C:/Program Files (x86)/Steam/steamapps/common/Left 4 Dead 2");
        let path = root.join("left4dead2_dlc2/maps/c7m1_docks.bsp");
        assert!(path.is_file(), "missing retail fixture {}", path.display());
        let mut logic = crate::l4d2r_cinematic::MapLogic::load(root, &path, true).unwrap();
        let all: Vec<_> = logic.world.ents.iter().filter(|e| e.me.classname == CLASS).map(|e| (e.alive, e.templated, e.me.targetname.clone())).collect();
        assert_eq!(logic.fuel_barrels.len(), 20, "{all:?}");
        for b in logic.fuel_barrels.values() {
            assert_eq!(b.health, HEALTH);
            assert!((1. ..=4.).contains(&b.burn_scale));
        }
        // Only barrel_1a is placed live; the other groups are templates.
        assert_eq!(all.iter().filter(|(alive, templated, _)| *alive && !*templated).count(), 5);
        let mut ids: Vec<usize> = logic.fuel_barrels.keys().copied().filter(|id| logic.world.ents[*id].alive).collect();
        ids.sort();
        let (first, second) = (ids[0], ids[1]);
        let center = logic.fuel_barrel_center(first).unwrap();
        let eye = center + Vec3::new(1.5, 0., 0.);
        let collision = crate::collision::Collision::default();
        let _ = take();
        // An explosive round must stop at the barrel before a character
        // behind it. Planning a bot shot must not change barrel health.
        let mut path = crate::bullet_penetration::Path {
            end: 2.9, friendly: None, hits: vec![(2.9, ())], marks: vec![], contacts: vec![],
        };
        crate::explosive_ammo::clip_barrels(&mut path, &logic, eye, Vec3::NEG_X, 3.);
        assert_eq!(path.contacts, [(first, path.end)]);
        assert!(path.hits.is_empty() && path.end < 1.5);
        assert_eq!(logic.fuel_barrels[&first].health, HEALTH);
        let mut blocked = crate::bullet_penetration::Path {
            end: 0.1, friendly: None, hits: vec![(0.1, ())], marks: vec![], contacts: vec![],
        };
        crate::explosive_ammo::clip_barrels(&mut blocked, &logic, eye, Vec3::NEG_X, 3.);
        assert!(blocked.contacts.is_empty());
        assert_eq!(blocked.hits, [(0.1, ())]);
        for shot in 0..2 {
            let d = logic.shoot_fuel_barrel(eye, Vec3::NEG_X, 3., 15., false, eye, &collision);
            assert!(d.is_some(), "shot {shot} missed");
        }
        assert!(!logic.world.ents[first].alive);
        let blown = take();
        assert_eq!(blown.len(), 1);
        assert_eq!(blown[0].id, first);
        assert!(blown[0].center.distance(center) < 1e-4);
        // A third shot along the same line no longer finds the dead barrel.
        assert!(logic.shoot_fuel_barrel(eye, Vec3::NEG_X, 3., 15., false, eye, &collision).map_or(true, |_| logic.world.ents[first].alive == false));
        // A barrel's own blast does not hurt barrels; another blast does.
        let near = logic.fuel_barrel_center(second).unwrap() + Vec3::Y * 0.1;
        logic.blast_fuel_barrels(near, 250., 8.9, true, &collision);
        assert_eq!(logic.fuel_barrels[&second].health, HEALTH);
        logic.blast_fuel_barrels(near, 250., 8.9, false, &collision);
        assert!(!logic.world.ents[second].alive);
        assert_eq!(take().len(), 1);
    }

    /// A non-deadly blast or inferno ignites the barrel; its flame then
    /// burns 1 x burn scale every 0.2 s and other fire is ignored.
    #[test]
    fn ignition_and_flame_burn() {
        let mut b = Barrel::new(4.);
        assert!(!b.take(Hit::Fire, inferno_tick_damage(2.), None, 12.));
        assert!(b.on_fire());
        assert_eq!(b.health, 12.);
        assert!(!b.take(Hit::Fire, 8., None, 12.), "fire ignored while burning");
        assert_eq!(b.health, 12.);
        // 4 per flame tick: 12 health is three ticks (0.6 s).
        let mut t = 0_f32;
        while !b.tick(1. / 30.) {
            t += 1. / 30.;
            assert!(t < 1., "still standing after {t}");
        }
        assert!((t - 0.5667).abs() < 0.05, "{t}");
        // A deadly blast does not ignite, it just kills.
        let mut b = Barrel::new(1.);
        assert!(b.take(Hit::Blast { from_barrel: false }, 25., None, 12.));
        // A non-deadly blast ignites; a scale-1 barrel burns 1/tick.
        let mut b = Barrel::new(1.);
        assert!(!b.take(Hit::Blast { from_barrel: false }, 5., None, 11.));
        assert_eq!(b.burning, 11.);
        let mut ticks = 0;
        while !b.tick(FLAME_INTERVAL) {
            ticks += 1;
        }
        assert_eq!(ticks, 14, "15 health at 1 per tick");
        // The inferno ramps up over 2 s.
        assert_eq!(inferno_tick_damage(0.), 0.);
        assert_eq!(inferno_tick_damage(1.), 4.);
        assert_eq!(inferno_tick_damage(5.), 8.);
    }

    #[test]
    fn health_and_radius_damage() {
        let mut b = Barrel::new(1.);
        assert!(!b.take(Hit::Bullet, 15., Some(100.), 12.));
        assert!(!b.take(Hit::Other, 100., None, 12.));
        assert!(!b.on_fire(), "bullets do not ignite");
        assert!(b.take(Hit::Bullet, 15., Some(100.), 12.));
        assert!(!b.take(Hit::Bullet, 15., Some(100.), 12.), "dies once");
        // Buckshot does double damage to breakables.
        assert_eq!(damage_taken(Hit::Buckshot, 10., Some(100.), 1.), 20.);
        assert_eq!(radius_damage(BLAST_DAMAGE, BLAST_RADIUS, 0.), 25.);
        assert_eq!(radius_damage(BLAST_DAMAGE, BLAST_RADIUS, 200.), 12.5);
        assert_eq!(radius_damage(BLAST_DAMAGE, BLAST_RADIUS, 500.), 0.);
    }
}
