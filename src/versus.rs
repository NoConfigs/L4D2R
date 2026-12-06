//! Team rounds for the modes with player-controlled infected (game_modes
//! `playercontrolledzombies`: Versus, Realism Versus, Survival Versus and
//! the versus mutations) in a solo or host game.
//!
//! - Each map is played twice. First half: we are the survivors and the
//!   director's infected oppose us. Second half: the teams swap, the map
//!   restarts and we play a special infected (ghost spawn, as `team
//!   infected`) against the survivor bots, who make their own way along the
//!   escape route to the saferoom (or the finale's escape area).
//! - A Versus half ends when every survivor is down or dead, or when the
//!   survivors reach the saferoom (finale: the rescue). Its score is the
//!   map's distance points (missions "VersusCompletionScore", 400 when a
//!   map has none) times each survivor's share of the escape route, plus a
//!   health bonus for the survivors who made it. The team scores add up
//!   over the campaign; after the finale's second half the match is over.
//! - Survival Versus: each half is a Survival round; the longer time wins
//!   the pair of rounds. In the second half the bots hold out and the round
//!   starts at once (nobody presses their radio).
//! - Online play keeps the co-op survivor team for everyone: team
//!   assignment over the network is not done yet.
use crate::{
    collision::{Collision, HEIGHT, UNIT},
    game_state::{Match, Squad},
};
use bevy::prelude::*;
use std::sync::{
    atomic::{AtomicBool, Ordering},
};

/// Seconds the round result shows before the next half.
pub const ROUND_END_DELAY: f32 = 8.;
/// Distance points of a map without VersusCompletionScore.
pub const DEFAULT_COMPLETION: u32 = 400;
/// Survivor bots walk the route at the survivor run speed (units/s)...
const BOT_SPEED: f32 = 210.;
/// ...and the front waits for the last standing bot this far behind (m).
const GROUP_SPREAD: f32 = 6.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Half {
    /// We play the survivors.
    #[default]
    Survivors,
    /// We play the infected; the survivors are bots.
    Infected,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    /// Every survivor down or dead.
    Wiped,
    /// The survivors reached the saferoom (or escaped).
    Reached,
}

#[derive(Resource, Default, Debug)]
pub struct VersusMatch {
    /// Map stem being played.
    pub map: String,
    pub half: Half,
    /// Total scores: [our team, the other team].
    pub scores: [u32; 2],
    /// This map's half scores, in play order.
    pub halves: Vec<u32>,
    /// Each survivor's furthest share of the escape route this half
    /// (slot 0: the human survivor; 1..: squad bots).
    pub progress: Vec<f32>,
    pub chapter_progress: [Option<[f32; 4]>; 2],
    pub chapter_limit: u32,
    /// The half's result and the real time it ended.
    pub ended: Option<(Outcome, f64)>,
    /// Survival Versus: this half's time survived.
    pub survived: Option<f32>,
    pub survived_halves: Vec<f32>,
    /// The match is over (after the finale's second half).
    pub over: bool,
    /// Infected class rotation for our infected halves.
    pub spawns: u32,
    pub text: String,
    elapsed_seen: f32,
}

static PENDING_INFECTED: AtomicBool = AtomicBool::new(false);
/// campaign_flow: the survivors are all in the saferoom with the door shut.
static REACHED: AtomicBool = AtomicBool::new(false);
pub fn survivors_reached() {
    REACHED.store(true, Ordering::Relaxed);
}

/// A mode with team rounds is being played offline or as host.
pub fn active() -> bool {
    crate::game_modes::current().team_rounds()
        && !crate::game_modes::current().base.eq(&crate::game_modes::Base::Scavenge)
        && !crate::net_play::guest()
}
/// After a chapter restart: the second half puts us on the infected team.
pub fn on_restart(state: &mut Match, spawns: u32) {
    swap_in(state, spawns, active());
}
fn swap_in(state: &mut Match, spawns: u32, active: bool) {
    if active && PENDING_INFECTED.swap(false, Ordering::Relaxed) {
        use crate::special_infected::SpecialClass;
        let roles: Vec<SpecialClass> = SpecialClass::MINIONS.into_iter().filter(|r| r.playable()).collect();
        if let Some(role) = roles.get(spawns as usize % roles.len().max(1)) {
            state.special_class = *role;
        }
        state.infected = true;
    }
}

/// Distance points for one survivor half: the map's points shared by the
/// four survivors' progress along the route.
pub fn distance_points(completion: u32, progress: &[f32]) -> u32 {
    (completion as f32 * team_distance(progress)).round() as u32
}
pub(crate) fn team_distance(progress: &[f32]) -> f32 {
    progress.iter().take(4).filter(|p| p.is_finite()).map(|p| p.clamp(0., 1.)).sum::<f32>() / 4.
}
fn distance_lanes(progress: &[f32]) -> [f32; 4] {
    std::array::from_fn(|i| progress.get(i).copied().filter(|p| p.is_finite())
        .unwrap_or(0.).clamp(0., 1.))
}
#[test]
fn versus_score_lanes_track_each_survivor_and_skip_the_infected_player() {
    let mut round = VersusMatch {
        half: Half::Infected, progress: vec![0., 1., 0.7, 0.4, 0.2], ..default()
    };
    assert_eq!(round.board_lanes(), [1., 0.7, 0.4, 0.2]);
    round.chapter_progress[1] = Some([1.; 4]);
    assert_eq!(round.board_lanes(), [1.; 4]);
}
#[derive(Clone, Copy)]
pub(crate) struct BoardSnapshot {
    pub scores: [u32; 2],
    pub limit: u32,
    pub lanes: [f32; 4],
}
impl BoardSnapshot {
    pub(crate) fn from_wire(v: &serde_json::Value) -> Option<Self> {
        let s = v.get("scores")?.as_array()?;
        let p = v.get("lanes")?.as_array()?;
        let limit = v.get("limit")?.as_u64()?;
        if s.len() != 2 || p.len() != 4 || limit > 10_000 { return None; }
        let scores = [u32::try_from(s[0].as_u64()?).ok()?, u32::try_from(s[1].as_u64()?).ok()?];
        let mut lanes = [0.; 4];
        for (dst, value) in lanes.iter_mut().zip(p) {
            let p = value.as_f64()?;
            if !(0.0..=1.0).contains(&p) { return None; }
            *dst = p as f32;
        }
        Some(Self { scores, limit: limit as u32, lanes })
    }
}
impl VersusMatch {
    pub(crate) fn board_snapshot(&self) -> BoardSnapshot {
        BoardSnapshot { scores: self.scores, limit: self.chapter_limit, lanes: self.board_lanes() }
    }
    pub(crate) fn board_lanes(&self) -> [f32; 4] {
        let current = usize::from(self.half == Half::Infected);
        self.chapter_progress[current].unwrap_or_else(|| {
            distance_lanes(self.progress.get(current..).unwrap_or(&[]))
        })
    }
}
/// Retail PC vs_survival_bonus defaults to 25 points per finisher.
fn survival_bonus(finishers: usize) -> u32 {
    25 * finishers.min(4) as u32
}

/// missions/campaignN.txt "modes" "versus" "<n>" "VersusCompletionScore"
/// for a map (by name).
pub fn completion_score(root: &std::path::Path, map: &str) -> Option<u32> {
    let mut assets = crate::source_assets::SourceAssets::new(root, vec![]).ok()?;
    for index in 1..=14 {
        let Ok(bytes) = assets.read(&format!("missions/campaign{index}.txt")) else { continue };
        let block = crate::kv::blocks(&String::from_utf8_lossy(&bytes));
        let Some(versus) = block
            .children
            .get("mission")
            .and_then(|m| m.children.get("modes"))
            .and_then(|m| m.children.get("versus"))
        else {
            continue;
        };
        for entry in versus.children.values() {
            if entry.values.get("map").is_some_and(|m| m.eq_ignore_ascii_case(map)) {
                return entry.values.get("versuscompletionscore").and_then(|v| v.trim().parse().ok());
            }
        }
    }
    None
}

fn map_stem(session: &crate::campaign_settings::SessionSettings) -> String {
    session.map.file_stem().unwrap_or_default().to_string_lossy().to_ascii_lowercase()
}

/// The next chapter after `map` in the picker's list, if any.
fn next_chapter(catalog: &crate::campaign_settings::Catalog, map: &str) -> Option<std::path::PathBuf> {
    for c in &catalog.campaigns {
        if let Some(i) = c.chapters.iter().position(|ch| {
            ch.map.file_stem().is_some_and(|s| s.to_string_lossy().eq_ignore_ascii_case(map))
        }) {
            return c.chapters.get(i + 1).map(|ch| ch.map.clone());
        }
    }
    None
}

/// The saferoom exit volume of the map (info_changelevel /
/// trigger_changelevel), as (entity, brush model).
fn exit_volume(logic: &crate::l4d2r_cinematic::MapLogic, current: &str) -> Option<(usize, usize)> {
    logic.world.ents.iter().enumerate().find_map(|(id, e)| {
        if !e.alive || !matches!(e.me.classname.as_str(), "info_changelevel" | "trigger_changelevel") {
            return None;
        }
        if e.me.kv("spawnflags").and_then(|v| v.trim().parse::<i64>().ok()).is_some_and(|f| f & 2 != 0) {
            return None;
        }
        let name = e.me.kv("map")?;
        if name.eq_ignore_ascii_case(current) {
            return None;
        }
        Some((id, e.me.brush?))
    })
}

/// The half: progress, its end, the score and the swap.
#[allow(clippy::too_many_arguments)]
fn rounds(
    mut vs: ResMut<VersusMatch>,
    mut frontend: ResMut<crate::game_menu::Frontend>,
    time: Res<Time<Real>>,
    session: Option<Res<crate::campaign_settings::SessionSettings>>,
    catalog: Option<Res<crate::campaign_settings::Catalog>>,
    director: Option<Res<crate::source_director::Director>>,
    logic: Option<Res<crate::l4d2r_cinematic::MapLogic>>,
    collision: Option<Res<Collision>>,
    source: Option<Res<crate::game_ui::HudSource>>,
    state: Option<ResMut<Match>>,
    squad: Option<Res<Squad>>,
    body: Option<Single<&crate::game::Body>>,
    survival: Option<Res<crate::survival::Round>>,
    mut requests: Option<ResMut<crate::map_transition::Requests>>,
    mut completion: Local<Option<(String, u32)>>,
) {
    let now = time.elapsed_secs_f64();
    if !active() || !frontend.playing() {
        if !vs.map.is_empty() {
            *vs = VersusMatch::default();
        }
        return;
    }
    let (Some(session), Some(mut state), Some(squad), Some(body)) = (session, state, squad, body) else { return };
    let map = map_stem(&session);
    if vs.map != map {
        // A new map (the campaign moved on, or a fresh start): first half.
        let scores = if vs.map.is_empty() { [0, 0] } else { vs.scores };
        let spawns = vs.spawns;
        *vs = VersusMatch { map: map.clone(), scores, spawns, ..default() };
        // A fresh start in the middle of a pending swap.
        PENDING_INFECTED.store(false, Ordering::Relaxed);
        REACHED.store(false, Ordering::Relaxed);
        if state.infected {
            state.infected = false;
        }
    }
    // A restart of the same map (our swap, or the menu's restart) starts
    // the half over.
    if state.elapsed + 0.5 < vs.elapsed_seen {
        vs.progress.clear();
        vs.ended = None;
        vs.survived = None;
        REACHED.store(false, Ordering::Relaxed);
    }
    vs.elapsed_seen = state.elapsed;
    if completion.as_ref().is_none_or(|(m, _)| *m != map) {
        let points = source.as_ref().and_then(|s| completion_score(&s.0, &map)).unwrap_or(DEFAULT_COMPLETION);
        *completion = Some((map.clone(), points));
    }
    let points = completion.as_ref().map_or(DEFAULT_COMPLETION, |c| c.1);
    vs.chapter_limit = points;
    let survival_vs = crate::game_modes::current().survival_versus();
    let we_survive = vs.half == Half::Survivors;

    // Progress along the escape route, per survivor.
    if let Some(d) = director.as_ref() {
        if let Some(route) = d.route_length().filter(|r| *r > 0.) {
            let mut positions: Vec<(usize, Vec3, bool)> = vec![(0, body.feet, we_survive && !state.dead)];
            positions.extend(squad.0.iter().enumerate().map(|(i, m)| (i + 1, m.position, !m.state.dead)));
            vs.progress.resize(positions.len(), 0.);
            for (slot, p, alive) in positions {
                if !alive {
                    continue;
                }
                if let Some(f) = d.flow_at(p) {
                    vs.progress[slot] = vs.progress[slot].max((f / route).clamp(0., 1.));
                }
            }
        }
    }

    // The half's end.
    if vs.ended.is_none() && !vs.over {
        let down = |m: &Match| m.dead || m.incap;
        let bots_down = squad.0.iter().all(|m| down(&m.state));
        let team_down = if we_survive { down(&state) && bots_down } else { bots_down && !squad.0.is_empty() };
        let escaped = logic.as_ref().is_some_and(|l| l.world.cine.finale_won)
            || (we_survive && REACHED.swap(false, Ordering::Relaxed));
        let outcome = if survival_vs {
            // Survival rounds end only when the team is down.
            team_down.then_some(Outcome::Wiped)
        } else if team_down {
            Some(Outcome::Wiped)
        } else if escaped || (!we_survive && bots_reached(&vs, &squad, logic.as_deref(), collision.as_deref(), director.as_deref(), &map)) {
            Some(Outcome::Reached)
        } else {
            None
        };
        if let Some(outcome) = outcome {
            end_half(&mut vs, outcome, points, &state, &squad, survival.as_deref(), now);
        }
    }

    // After the result: swap, the next map, or the end of the match.
    if let Some((_, at)) = vs.ended {
        if now - at >= ROUND_END_DELAY as f64 && !state.paused {
            match vs.half {
                Half::Survivors => {
                    vs.half = Half::Infected;
                    vs.ended = None;
                    PENDING_INFECTED.store(true, Ordering::Relaxed);
                    frontend.restart = true;
                }
                Half::Infected if survival_vs => {
                    // Another pair of Survival rounds on the same map.
                    vs.half = Half::Survivors;
                    vs.ended = None;
                    vs.halves.clear();
                    vs.survived_halves.clear();
                    state.infected = false;
                    frontend.restart = true;
                }
                Half::Infected => {
                    let next = catalog.as_ref().and_then(|c| next_chapter(c, &map));
                    match (next, requests.as_mut(), source.as_ref()) {
                        (Some(next), Some(requests), Some(source)) if requests.0.is_none() => {
                            let mut settings = (*session).clone();
                            settings.map = next;
                            state.infected = false;
                            requests.1 = None;
                            requests.0 = Some((source.0.clone(), settings));
                            state.paused = true;
                            vs.ended = None;
                        }
                        (None, _, _) => {
                            vs.over = true;
                            vs.ended = None;
                            vs.text = match vs.scores[0].cmp(&vs.scores[1]) {
                                std::cmp::Ordering::Greater => format!("Match over: your team wins {} to {}", vs.scores[0], vs.scores[1]),
                                std::cmp::Ordering::Less => format!("Match over: the other team wins {} to {}", vs.scores[1], vs.scores[0]),
                                std::cmp::Ordering::Equal => format!("Match over: a tie at {}", vs.scores[0]),
                            };
                            state.hint = vs.text.clone();
                            vs.ended = Some((Outcome::Reached, now));
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    // The match is over: back to the main menu after the result.
    if vs.over {
        if let Some((_, at)) = vs.ended {
            state.hint = vs.text.clone();
            if now - at >= ROUND_END_DELAY as f64 {
                frontend.page = crate::game_menu::Page::Home;
                frontend.started = false;
                state.paused = true;
                state.infected = false;
            }
        }
    }


}

fn bots_reached(
    vs: &VersusMatch,
    squad: &Squad,
    logic: Option<&crate::l4d2r_cinematic::MapLogic>,
    collision: Option<&Collision>,
    director: Option<&crate::source_director::Director>,
    map: &str,
) -> bool {
    let standing: Vec<Vec3> = squad.0.iter().filter(|m| !m.state.dead && !m.state.incap).map(|m| m.position).collect();
    if standing.is_empty() {
        return false;
    }
    if let (Some(logic), Some(collision)) = (logic, collision) {
        if let Some((id, model)) = exit_volume(logic, map) {
            let matrix = logic.world.world_matrix(id);
            return standing.iter().all(|p| collision.overlaps_model(model, matrix, *p, HEIGHT));
        }
    }
    // A finale: the end of the escape route.
    let _ = vs;
    director
        .and_then(|d| d.escape_goal())
        .is_some_and(|goal| standing.iter().all(|p| p.distance(goal) < 4.))
}

fn end_half(
    vs: &mut VersusMatch,
    outcome: Outcome,
    points: u32,
    state: &Match,
    squad: &Squad,
    survival: Option<&crate::survival::Round>,
    now: f64,
) {
    let we_survive = vs.half == Half::Survivors;
    let team = if we_survive { 0 } else { 1 };
    if crate::game_modes::current().survival_versus() {
        let time = survival.map_or(0., |r| r.elapsed(now));
        vs.survived_halves.push(time);
        vs.text = if vs.survived_halves.len() >= 2 {
            let (ours, theirs) = (vs.survived_halves[0], vs.survived_halves[1]);
            vs.scores[if ours >= theirs { 0 } else { 1 }] += 1;
            format!(
                "Your survivors lasted {}, theirs {}: {}",
                clock(ours),
                clock(theirs),
                if ours > theirs { "you win the round" } else if ours < theirs { "they win the round" } else { "a tie" }
            )
        } else {
            format!("Survivors lasted {}. Teams swap.", clock(time))
        };
    } else {
        let mut progress = vs.progress.clone();
        if !we_survive && !progress.is_empty() {
            progress.remove(0);
        }
        let mut survivors: Vec<&Match> = squad.0.iter().map(|m| &m.state).collect();
        if we_survive {
            survivors.insert(0, state);
        }
        if outcome == Outcome::Reached {
            for (i, s) in survivors.iter().enumerate() {
                if !s.dead {
                    if let Some(p) = progress.get_mut(i) {
                        *p = 1.;
                    }
                }
            }
        }
        vs.chapter_progress[team] = Some(distance_lanes(&progress));
        let distance = distance_points(points, &progress);
        let bonus = if outcome == Outcome::Reached {
            survival_bonus(survivors.iter().filter(|s| !s.dead && !s.incap).count())
        } else {
            0
        };
        let score = distance + bonus;
        vs.scores[team] += score;
        vs.halves.push(score);
        let who = if we_survive { "Your survivors" } else { "Their survivors" };
        vs.text = format!(
            "{who} {}: {distance} distance + {bonus} survival bonus = {score}. Score: you {} - them {}",
            if outcome == Outcome::Reached { "made it" } else { "were overwhelmed" },
            vs.scores[0],
            vs.scores[1]
        );
    }
    println!("Versus: {}", vs.text);
    vs.ended = Some((outcome, now));
    if !we_survive {
        vs.spawns = vs.spawns.wrapping_add(1);
    }
}

fn clock(seconds: f32) -> String {
    let s = seconds.max(0.) as u32;
    format!("{}:{:02}", s / 60, s % 60)
}

/// The result stays on screen until the next half.
fn banner(vs: Res<VersusMatch>, state: Option<ResMut<Match>>) {
    if !active() {
        return;
    }
    if let (Some(_), Some(mut state)) = (vs.ended, state) {
        if state.hint != vs.text {
            state.hint = vs.text.clone();
        }
    }
}

/// Second half, Survival Versus: the bots do not press their radio, so
/// the round starts at once.
fn bot_survival_start(vs: Res<VersusMatch>, state: Option<Res<Match>>, mut director: Option<ResMut<crate::source_director::Director>>) {
    if !active() || vs.half != Half::Infected || vs.ended.is_some() || !crate::game_modes::current().survival_versus() {
        return;
    }
    if state.is_some_and(|s| s.infected && !s.paused) {
        if let Some(d) = director.as_mut() {
            let _ = d.force_survival_start();
        }
    }
}

/// Second half, Versus: the survivor bots walk the escape route together
/// (the player is infected, so nobody leads them). They keep shooting from
/// special_infected's survivor opposition while they go.
#[allow(clippy::too_many_arguments)]
fn bots_advance(
    time: Res<Time<Fixed>>,
    vs: Res<VersusMatch>,
    state: Res<Match>,
    collision: Res<Collision>,
    mut squad: ResMut<Squad>,
    navigation: Option<ResMut<crate::l4d2r_navigation::Navigation>>,
    director: Option<Res<crate::source_director::Director>>,
    logic: Option<Res<crate::l4d2r_cinematic::MapLogic>>,
    hunter: Res<crate::special_infected::Hunter>,
) {
    if !active()
        || vs.half != Half::Infected
        || vs.ended.is_some()
        || !state.infected
        || state.paused
        || crate::game_modes::current().survival_versus()
        || crate::game_state::bots_stopped()
        || logic.as_ref().is_some_and(|l| l.active)
    {
        return;
    }
    // Nobody moves on while one of them is held: they go to help.
    if hunter.pin.is_some() {
        return;
    }
    let goal = logic
        .as_ref()
        .and_then(|l| exit_volume(l, &vs.map).and_then(|(id, _)| l.bounds(id)).map(|(lo, hi)| (lo + hi) * 0.5))
        .or_else(|| director.as_ref().and_then(|d| d.escape_goal()));
    let Some(goal) = goal else { return };
    let dt = time.delta_secs();
    let flow = |p: Vec3| director.as_ref().and_then(|d| d.flow_at(p));
    // The last standing bot along the route sets the pace.
    let standing: Vec<(usize, Option<f32>)> = squad
        .0
        .iter()
        .enumerate()
        .filter(|(_, m)| !m.state.dead && !m.state.incap && !m.state.pinned)
        .map(|(i, m)| (i, flow(m.position)))
        .collect();
    let slowest = standing.iter().filter_map(|(_, f)| *f).min_by(f32::total_cmp);
    let mut navigation = navigation;
    for (index, f) in standing {
        let member = &mut squad.0[index];
        // A downed teammate nearby: stay to revive (the revive itself
        // runs in the squad's shared rules).
        if let (Some(f), Some(slowest)) = (f, slowest) {
            if f - slowest > GROUP_SPREAD / UNIT {
                continue;
            }
        }
        if member.position.distance(goal) < 1. {
            continue;
        }
        let toward = navigation
            .as_mut()
            .map_or(goal - member.position, |nav| nav.toward(index, member.position, goal, dt))
            * Vec3::new(1., 0., 1.);
        let direction = navigation.as_mut().map_or_else(
            || collision.steer(member.position, toward, HEIGHT),
            |nav| nav.steer(index, &collision, member.position, toward, HEIGHT, time.elapsed_secs()),
        );
        let grounded = collision.grounded(member.position, HEIGHT);
        member.position = collision.walk(member.position, direction * (BOT_SPEED * UNIT) * dt, HEIGHT, grounded);
    }
}

pub fn install(app: &mut App) {
    app.init_resource::<VersusMatch>()
        .add_systems(Update, (rounds, banner).chain())
        .add_systems(Update, bot_survival_start)
        .add_systems(FixedUpdate, bots_advance.after(crate::special_infected::tick));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distance_is_the_maps_points_shared_by_four_survivors() {
        assert_eq!(distance_points(400, &[1., 1., 1., 1.]), 400);
        assert_eq!(distance_points(400, &[1., 1., 0.5, 0.]), 250);
        assert_eq!(distance_points(600, &[0.25; 4]), 150);
        // Progress is a share of the route: never more than all of it.
        assert_eq!(distance_points(400, &[2., 1., 1., 1., 1.]), 400);
    }

    #[test]
    fn versus_finishers_get_the_stock_25_points_each() {
        assert_eq!(survival_bonus(4), 100);
        assert_eq!(survival_bonus(2), 50);
        assert_eq!(survival_bonus(0), 0);
    }

    #[test]
    fn the_second_half_makes_us_infected_once() {
        let pistol = crate::game_state::tests::pistol();
        let mut state = Match::new(&pistol);
        PENDING_INFECTED.store(true, Ordering::Relaxed);
        swap_in(&mut state, 0, true);
        assert!(state.infected);
        let mut again = Match::new(&pistol);
        swap_in(&mut again, 0, true);
        assert!(!again.infected, "only the restart that swaps teams");
    }

    #[test]
    fn next_chapter_follows_the_picker_list() {
        use crate::campaign_settings::{Campaign, Catalog, Chapter};
        let ch = |m: &str| Chapter { name: m.into(), map: format!("maps/{m}.bsp").into(), image: String::new() };
        let catalog = Catalog { campaigns: vec![Campaign { name: "c".into(), chapters: vec![ch("c1m1_hotel"), ch("c1m2_streets")], original: false }] };
        assert_eq!(next_chapter(&catalog, "c1m1_hotel"), Some("maps/c1m2_streets.bsp".into()));
        assert_eq!(next_chapter(&catalog, "c1m2_streets"), None);
    }
}
