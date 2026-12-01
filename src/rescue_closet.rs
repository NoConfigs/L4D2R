//! Rescue closets (info_survivor_rescue): a survivor bot that has been
//! dead for rescue_min_dead_time (60 s) comes back inside a closet near the
//! team that nobody can see, alive with 50 health and a single pistol. It
//! waits there, calling for help, until a teammate opens the closet door
//! (or, for a closet without a door, walks up to it with a clear view).
//!
//! The cvar names and defaults below are retail's (rescue_min_dead_time 60,
//! rescue_distance 750). The closet choice (nearest unseen closet within
//! rescue_distance of a living survivor) and the freeing rule are a
//! reconstruction, not matched against server.dll.
//!
//! Only the local game rescues: offline play, where every bot belongs to
//! this machine. A dead human player still restarts the chapter as before.
use crate::{
    binary,
    collision::{Collision, EYE, UNIT},
    game::Body,
    game_state::{Match, Rules, Squad},
};
use bevy::prelude::*;
use std::sync::atomic::{AtomicU32, Ordering};

/// Retail rescue_min_dead_time: seconds dead before a closet rescue.
pub const MIN_DEAD_TIME: f32 = 60.;
/// Retail rescue_distance (750 units): how near a living survivor a closet
/// must be to take a dead teammate.
pub const RESCUE_DISTANCE: f32 = 750. * UNIT;
/// Health a rescued survivor comes back with.
pub const RESCUE_HEALTH: f32 = 50.;
/// A door belongs to a closet when its hinge is this near the line from the
/// rescue spot to its eye position.
const DOOR_RANGE: f32 = 80. * UNIT;
/// A door counts as open past this fraction of its swing.
const DOOR_OPEN: f32 = 0.1;
/// Without a door, a teammate this near the eye position (with a clear
/// view) lets the survivor out.
const REACH: f32 = 72. * UNIT;
/// Seconds between calls for help while trapped.
const CALL_INTERVAL: f32 = 8.;

/// Squad slots waiting in a closet (bit per index).
static TRAPPED: AtomicU32 = AtomicU32::new(0);
pub fn trapped(index: usize) -> bool {
    index < 32 && TRAPPED.load(Ordering::Relaxed) & (1 << index) != 0
}
fn set_trapped(index: usize, on: bool) {
    if index < 32 {
        if on {
            TRAPPED.fetch_or(1 << index, Ordering::Relaxed);
        } else {
            TRAPPED.fetch_and(!(1 << index), Ordering::Relaxed);
        }
    }
}
/// A restart or a new map empties every closet.
pub fn clear() {
    TRAPPED.store(0, Ordering::Relaxed);
}

/// One info_survivor_rescue, in rewrite space (metres, Y up).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Closet {
    /// Where the rescued survivor stands.
    pub spot: Vec3,
    /// rescueEyePos: where teammates must be able to see into the closet.
    pub eye: Vec3,
    /// Facing (unit, horizontal) from the entity's yaw.
    pub facing: Vec3,
    /// The closet's door (map entity index), when it has one.
    pub door: Option<usize>,
}

fn parse_vector(text: &str) -> Option<[f32; 3]> {
    let v: Vec<f32> = text.split_whitespace().filter_map(|t| t.parse().ok()).collect();
    (v.len() == 3 && v.iter().all(|c| c.is_finite())).then(|| [v[0], v[1], v[2]])
}

/// A closet from its Source origin, yaw (degrees) and rescueEyePos text.
pub fn closet(origin: [f32; 3], yaw: f32, eye: Option<&str>) -> Closet {
    let spot = Vec3::from_array(binary::source_position(origin));
    let eye = eye
        .and_then(parse_vector)
        .map(|e| Vec3::from_array(binary::source_position(e)))
        .unwrap_or(spot + Vec3::Y * EYE);
    let r = yaw.to_radians();
    let facing = Vec3::from_array(binary::source_position([r.cos(), r.sin(), 0.])).normalize_or(Vec3::X);
    Closet { spot, eye, facing, door: None }
}

fn segment_distance(p: Vec3, a: Vec3, b: Vec3) -> f32 {
    let ab = b - a;
    let t = if ab.length_squared() > 1e-6 { ((p - a).dot(ab) / ab.length_squared()).clamp(0., 1.) } else { 0. };
    p.distance(a + ab * t)
}

/// The door nearest a closet's spot-to-eye line, within DOOR_RANGE.
pub fn closet_door(closet: &Closet, doors: &[(usize, Vec3)]) -> Option<usize> {
    doors
        .iter()
        .map(|(i, p)| (*i, segment_distance(*p, closet.spot, closet.eye)))
        .filter(|(_, d)| *d <= DOOR_RANGE)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// The closet a dead survivor comes back in: unoccupied, shut, within
/// RESCUE_DISTANCE of a living survivor, unseen by all of them; the one
/// nearest the team.
pub fn choose(
    closets: &[Closet],
    occupied: &[bool],
    living: &[Vec3],
    open: impl Fn(&Closet) -> bool,
    seen: impl Fn(&Closet) -> bool,
) -> Option<usize> {
    closets
        .iter()
        .enumerate()
        .filter(|(i, _)| !occupied.get(*i).copied().unwrap_or(false))
        .filter_map(|(i, c)| {
            let near = living.iter().map(|p| p.distance(c.spot)).fold(f32::INFINITY, f32::min);
            (near <= RESCUE_DISTANCE).then_some((i, c, near))
        })
        .filter(|(_, c, _)| !open(c) && !seen(c))
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .map(|(i, _, _)| i)
}

/// Back in the game inside a closet: alive, 50 health, a single pistol and
/// nothing else.
pub fn rescue(state: &mut Match, rules: &Rules) {
    state.resuscitate();
    let fresh = Match::new(&rules.pistol);
    state.health = RESCUE_HEALTH;
    state.primary = None;
    state.pistol = fresh.pistol;
    state.carried = None;
    state.upgrade_pack = None;
    state.medkit = false;
    state.pills = false;
    state.adrenaline = false;
    state.defibrillator = false;
    state.throwable = None;
    state.throw_class = None;
    state.throw_stage = 0;
    state.pinned = false;
    state.pinned_by = None;
    state.ledge = None;
    state.ledge_climb = None;
    state.stagger = 0.;
    state.vomited = 0.;
}

#[derive(Resource, Default)]
pub struct Closets {
    /// Seconds each squad slot has been dead.
    dead_for: Vec<f32>,
    /// The closet each squad slot is waiting in.
    inside: Vec<Option<usize>>,
    /// Seconds to the next call for help, per squad slot.
    call: Vec<f32>,
}

fn is_door(classname: &str) -> bool {
    classname.starts_with("prop_door_rotating") || classname.starts_with("func_door")
}

pub fn update(
    time: Res<Time<Fixed>>,
    state: Res<Match>,
    body: Single<&Body>,
    rules: Res<Rules>,
    collision: Res<Collision>,
    mut squad: ResMut<Squad>,
    mut closets: ResMut<Closets>,
    logic: Option<Res<crate::l4d2r_cinematic::MapLogic>>,
) {
    let _timing = crate::performance::scope("rescue_closet::update");
    // sv_rescue_disabled (Realism): the dead stay dead until a defibrillator.
    if state.paused || crate::net_flow::online() || crate::game_modes::rescue_disabled() {
        return;
    }
    let Some(logic) = logic else { return };
    if logic.active {
        return;
    }
    let dt = time.delta_secs();
    let n = squad.0.len();
    let c = &mut *closets;
    c.dead_for.resize(n, 0.);
    c.inside.resize(n, None);
    c.call.resize(n, 0.);
    // Living survivors' feet: the player, then each standing bot.
    let human = (!state.dead && !state.infected).then_some(body.feet);
    let mut living: Vec<(Option<usize>, Vec3)> = human.map(|p| (None, p)).into_iter().collect();
    for (i, m) in squad.0.iter().enumerate() {
        let free = !m.state.dead && !trapped(i) && !crate::game_state::kicked(i);
        if free {
            living.push((Some(i), m.position));
        }
    }
    for i in 0..n {
        let m = &squad.0[i];
        // A waiting survivor who died, was kicked, or was moved away (a
        // restart, bot_setpos) is no longer in the closet.
        if c.inside[i].is_some() {
            if m.state.dead || crate::game_state::kicked(i) || !trapped(i) || m.state.pinned {
                c.inside[i] = None;
                set_trapped(i, false);
            }
        } else if trapped(i) {
            set_trapped(i, false);
        }
        c.dead_for[i] = if m.state.dead { c.dead_for[i] + dt } else { 0. };
    }
    let eligible: Vec<usize> = (0..n)
        .filter(|&i| {
            c.dead_for[i] >= MIN_DEAD_TIME
                && !crate::game_state::kicked(i)
                && !crate::game_state::remote(i)
                && !squad.0[i].state.infected
        })
        .collect();
    if eligible.is_empty() && c.inside.iter().all(Option::is_none) {
        return;
    }
    // The map's closets and doors (only read while someone needs them).
    let ents = &logic.world.ents;
    let doors: Vec<(usize, Vec3)> = ents
        .iter()
        .enumerate()
        .filter(|(_, e)| e.alive && is_door(&e.me.classname))
        .map(|(i, e)| (i, Vec3::from_array(binary::source_position([e.me.origin.x, e.me.origin.y, e.me.origin.z]))))
        .collect();
    let list: Vec<Closet> = ents
        .iter()
        .filter(|e| e.alive && e.me.classname == "info_survivor_rescue")
        .map(|e| {
            let mut k = closet([e.me.origin.x, e.me.origin.y, e.me.origin.z], e.me.angles.y, e.me.kv("rescueEyePos"));
            k.door = closet_door(&k, &doors);
            k
        })
        .collect();
    if list.is_empty() {
        return;
    }
    let door_open = |k: &Closet| {
        k.door.and_then(|d| ents.get(d)).is_some_and(|e| match &e.kind {
            l4d2r_game_core::entities::Kind::Door(d) => d.frac > DOOR_OPEN,
            _ => true,
        })
    };
    let clear = |from: Vec3, to: Vec3| collision.trace(from, to, Vec3::ZERO).fraction > 0.99;
    let eyes: Vec<Vec3> = living.iter().map(|(_, p)| *p + Vec3::Y * EYE).collect();
    // Let out anyone whose closet was opened.
    for i in 0..n {
        let Some(at) = c.inside[i] else { continue };
        let Some(k) = list.get(at) else {
            c.inside[i] = None;
            set_trapped(i, false);
            continue;
        };
        let opened = if k.door.is_some() {
            door_open(k)
        } else {
            eyes.iter().any(|e| e.distance(k.eye) <= REACH && clear(*e, k.eye))
        };
        if opened {
            c.inside[i] = None;
            set_trapped(i, false);
            println!("Rescue closet: {} let out", squad.0[i].model);
            continue;
        }
        c.call[i] -= dt;
        if c.call[i] <= 0. {
            c.call[i] = CALL_INTERVAL;
            crate::source_dialogue::request(
                &crate::source_dialogue::talker_name(&squad.0[i].model),
                "CallForRescue",
            );
        }
    }
    let feet: Vec<Vec3> = living.iter().map(|(_, p)| *p).collect();
    if feet.is_empty() {
        return;
    }
    for i in eligible {
        let mut occupied = vec![false; list.len()];
        for at in c.inside.iter().flatten() {
            if let Some(o) = occupied.get_mut(*at) {
                *o = true;
            }
        }
        let seen = |k: &Closet| eyes.iter().any(|e| e.distance(k.eye) <= RESCUE_DISTANCE && clear(*e, k.eye));
        let Some(at) = choose(&list, &occupied, &feet, door_open, seen) else { break };
        let k = list[at];
        let member = &mut squad.0[i];
        rescue(&mut member.state, &rules);
        member.position = k.spot;
        member.vertical = 0.;
        member.revive_time = 0.;
        member.aim = k.facing;
        c.inside[i] = Some(at);
        c.dead_for[i] = 0.;
        c.call[i] = 1.;
        set_trapped(i, true);
        println!("Rescue closet: {} waits at {:?}", member.model, k.spot / UNIT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn closet_reads_origin_eye_and_yaw_into_rewrite_space() {
        let k = closet([100., 200., 0.], 90., Some("100 160 64"));
        assert!(k.spot.distance(Vec3::new(100. * UNIT, 0., -200. * UNIT)) < 1e-4);
        assert!(k.eye.distance(Vec3::new(100. * UNIT, 64. * UNIT, -160. * UNIT)) < 1e-4);
        // Source yaw 90 faces +Y, which is -Z here.
        assert!(k.facing.distance(Vec3::NEG_Z) < 1e-4);
        // No (or a broken) rescueEyePos: eye height above the spot.
        let k = closet([0., 0., 0.], 0., Some("1 2"));
        assert!(k.eye.distance(Vec3::Y * EYE) < 1e-4);
    }
    #[test]
    fn door_is_the_nearest_within_range_of_the_closet_line() {
        let k = closet([0., 0., 0.], 0., Some("48 0 64"));
        let doors = [(7, Vec3::new(40. * UNIT, 0., 20. * UNIT)), (9, Vec3::new(30. * UNIT, 0., 2. * UNIT)), (11, Vec3::new(400. * UNIT, 0., 0.))];
        assert_eq!(closet_door(&k, &doors), Some(9));
        assert_eq!(closet_door(&k, &doors[2..]), None);
    }
    #[test]
    fn choose_takes_the_nearest_unseen_shut_free_closet_in_range() {
        let at = |x: f32| closet([x, 0., 0.], 0., None);
        let closets = [at(100.), at(200.), at(300.), at(2000.)];
        let team = [Vec3::ZERO];
        let none = |_: &Closet| false;
        assert_eq!(choose(&closets, &[false; 4], &team, none, none), Some(0));
        // Occupied, seen and open closets are skipped.
        assert_eq!(choose(&closets, &[true, false, false, false], &team, none, none), Some(1));
        let first = closets[0];
        let second = closets[1];
        assert_eq!(choose(&closets, &[false; 4], &team, |k: &Closet| *k == second, |k: &Closet| *k == first), Some(2));
        // Beyond rescue_distance (750 units) of every survivor: none.
        assert_eq!(choose(&closets[3..], &[false], &team, none, none), None);
        assert_eq!(choose(&closets, &[false; 4], &[], none, none), None);
    }
    #[test]
    fn rescue_brings_back_fifty_health_and_a_single_pistol() {
        let pistol = crate::game_state::tests_weapon();
        let rules = Rules { weapons: Default::default(), pistol };
        let mut s = Match::new(&rules.pistol);
        s.dead = true;
        s.health = 0.;
        s.medkit = true;
        s.pills = true;
        s.defibrillator = true;
        s.throwable = Some("weapon_molotov".into());
        s.revives = 2;
        s.black_white = true;
        rescue(&mut s, &rules);
        assert!(!s.dead && !s.incap && !s.black_white);
        assert_eq!(s.health, RESCUE_HEALTH);
        assert_eq!(s.revives, 0);
        assert!(s.primary.is_none() && !s.medkit && !s.pills && !s.defibrillator && s.throwable.is_none());
        assert_eq!(s.slot, 2);
    }
}
