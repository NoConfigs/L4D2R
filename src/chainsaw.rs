//! CChainsaw (shared/terror/weapons/chainsaw.cpp): the INACTIVE / STARTUP /
//! IDLE / ACTIVE state machine, fuel burn and damage-impulse timing. The
//! impulses themselves go through `game::combat`'s hit path.

/// chainsaw_attract_distance.
pub const ATTRACT_DISTANCE: f32 = 500.;
/// chainsaw_attack_cone (degrees; impulses pick a yaw within half of it).
pub const ATTACK_CONE: f32 = 30.;
/// chainsaw_attack_distance (units).
pub const ATTACK_DISTANCE: f32 = 50.;
/// chainsaw_attack_force in Source units.
pub const ATTACK_FORCE: f32 = 400.;
/// chainsaw_hit_interval (seconds between damage impulses).
pub const HIT_INTERVAL: f32 = 0.1;
/// chainsaw_damage per impulse (DMG_CHAINSAW).
pub const DAMAGE: f32 = 100.;
/// CChainsaw::ItemPostFrame: half-size of the impulse hull trace.
pub const HULL: f32 = 4.;
/// STARTUP lasts until the viewmodel fire layer, playing v_chainsaw.mdl
/// "deploy" (ACT_VM_DRAW, 66 frames at 30 fps, layer rate 1.0), passes
/// cycle 0.95.
pub const STARTUP: f32 = 0.95 * 65. / 30.;
/// CTerrorPlayer friendly-fire scale: a further x0.1 for DMG_CHAINSAW.
pub const FRIENDLY_FIRE_SCALE: f32 = 0.1;
/// Gameplay MapSound ids of the engine loops (m_pIdleSound, m_pAttackSound).
pub const IDLE_LOOP: usize = 0x0C5A_0000;
pub const THROTTLE_LOOP: usize = 0x0C5A_0001;

/// Which engine loop runs: "Chainsaw.Idle" while IDLE (started when start-up
/// ends and by StopAttack), "Chainsaw.FullThrottle" while ACTIVE; none
/// otherwise (Die, Holster, Drop stop both).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Engine {
    #[default]
    Off,
    Idle,
    Throttle,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Inactive,
    Startup,
    Idle,
    Active,
}

#[derive(Clone, Default)]
pub struct Chainsaw {
    pub state: State,
    /// m_bDeployed: the chainsaw is the active weapon.
    drawn: bool,
    startup: f32,
    /// m_fAmmoUseAccumulator (reset on Deploy only).
    fuel: f32,
    /// m_fHitIntervalAccumulator (reset when the attack starts).
    hit: f32,
    /// m_fNextGoreSound, counted down.
    pub next_gore: f32,
    /// Impulses fired so far (gore seeds).
    pub impulses: u64,
    /// Server RandomFloat stream for the impulse yaw (one persistent
    /// stream, like retail's global uniform stream).
    rng: Option<crate::shared_random::UniformStream>,
    /// 100 - m_CurrentPitch: how far cutting has pulled the throttle down.
    pitch_target: f32,
    /// The throttle loop's current pitch drop, ramping toward the target
    /// (CSoundEnvelopeController::SoundChangePitch).
    pitch_drop: f32,
    pitch_rate: f32,
    /// m_PitchDownTimer, counted down.
    pitch_hold: f32,
    /// m_AttractInfectedTimer, counted down (elapsed at <= 0).
    attract: f32,
    /// Bumped on every NextBotManager::RushVictim call (within
    /// chainsaw_attract_distance of the owner).
    pub rush_serial: u64,
}

/// What one frame of the chainsaw did.
#[derive(Debug, Default, PartialEq)]
pub struct Frame {
    /// Damage impulses to trace this frame.
    pub impulses: u32,
    /// One-shot sounds to play (soundscript names).
    pub sounds: Vec<&'static str>,
    /// Out of fuel: retail drops it, gives a pistol and switches weapons.
    pub empty: bool,
}

impl Chainsaw {
    /// CChainsaw::IsAttackActive.
    pub fn attacking(&self) -> bool {
        self.state == State::Active
    }

    pub fn engine(&self) -> Engine {
        match self.state {
            State::Idle => Engine::Idle,
            State::Active => Engine::Throttle,
            State::Inactive | State::Startup => Engine::Off,
        }
    }

    /// Playback rate of the throttle loop (pitch / 100).
    pub fn throttle_speed(&self) -> f32 {
        (100. - self.pitch_drop) / 100.
    }

    /// The impulse trace hit something: m_CurrentPitch -= 10 (to 50 at
    /// least), ramped over 0.2 s, held for 0.4 s.
    pub fn cut(&mut self) {
        self.pitch_target = (self.pitch_target + 10.).min(50.);
        self.pitch_rate = (self.pitch_target - self.pitch_drop).abs() / 0.2;
        self.pitch_hold = 0.4;
    }

    fn ramp(&mut self, dt: f32) {
        let step = self.pitch_rate * dt;
        let delta = self.pitch_target - self.pitch_drop;
        self.pitch_drop += delta.clamp(-step, step);
    }

    /// One ItemPostFrame. `drawn` says whether the chainsaw is the active
    /// weapon this frame (Deploy/Holster happen on the change); `attack`
    /// is IN_ATTACK held, `shove` IN_ATTACK2.
    pub fn frame(&mut self, drawn: bool, clip: &mut u32, attack: bool, shove: bool, infinite_fuel: bool, dt: f32) -> Frame {
        let mut out = Frame::default();
        self.next_gore = (self.next_gore - dt).max(0.);
        self.ramp(dt);
        if drawn && !self.drawn {
            // Deploy.
            if *clip > 0 {
                self.fuel = 0.;
                self.startup = 0.;
                self.state = State::Startup;
                out.sounds.push("Chainsaw.Start");
            } else {
                self.state = State::Inactive;
            }
        } else if !drawn && self.drawn {
            // Holster.
            if self.state != State::Inactive {
                if self.state != State::Startup {
                    out.sounds.push("Chainsaw.Stop");
                }
                self.state = State::Inactive;
            }
        }
        self.drawn = drawn;
        if !drawn {
            return out;
        }
        if *clip == 0 {
            out.empty = true;
            return out;
        }
        // CChainsaw::ItemPostFrame: "Every second pulse a new zombie
        // attract when idle or active".
        self.attract -= dt;
        if matches!(self.state, State::Idle | State::Active) && self.attract <= 0. {
            self.rush_serial = self.rush_serial.wrapping_add(1);
            self.attract = 1.;
        }
        match self.state {
            State::Startup => {
                self.startup += dt;
                if self.startup > STARTUP {
                    // STARTUP done: Chainsaw.Idle and a RushVictim.
                    self.rush_serial = self.rush_serial.wrapping_add(1);
                    self.state = State::Idle;
                }
            }
            State::Active => {
                // Not chopped anything for a while: back up to full speed,
                // re-issued every frame over 0.5 s.
                self.pitch_hold -= dt;
                if self.pitch_hold <= 0. {
                    self.pitch_target = 0.;
                    self.pitch_rate = self.pitch_drop.abs() / 0.5;
                }
                if !infinite_fuel {
                    self.fuel += dt;
                    while self.fuel > 1. {
                        self.fuel -= 1.;
                        *clip = clip.saturating_sub(1);
                    }
                }
                if *clip == 0 {
                    out.sounds.push("Chainsaw.Die");
                    self.state = State::Inactive;
                } else {
                    self.hit += dt;
                    while self.hit > HIT_INTERVAL {
                        self.hit -= HIT_INTERVAL;
                        out.impulses += 1;
                    }
                }
            }
            State::Inactive | State::Idle => {}
        }
        // CBaseCombatWeapon::ItemPostFrame: secondary, primary, else idle.
        if shove {
            if self.state == State::Active {
                self.stop(&mut out);
            }
        } else if attack {
            if self.state == State::Idle {
                self.hit = 0.;
                self.state = State::Active;
                out.sounds.push("Chainsaw.FullThrottle");
            }
        } else if self.state == State::Active {
            self.stop(&mut out);
        }
        out
    }

    /// A character was hit: "Chainsaw.Gore" plays when m_fNextGoreSound
    /// has passed, then waits RandomFloat(0.5, 1.5).
    pub fn gore_due(&mut self) -> bool {
        if self.next_gore > 0. {
            return false;
        }
        let wait = self.rng.get_or_insert_with(|| crate::shared_random::UniformStream::new(1)).float(0.5, 1.5);
        self.next_gore = wait;
        true
    }

    /// CChainsaw::StopAttack.
    fn stop(&mut self, out: &mut Frame) {
        out.sounds.push("Chainsaw.Stop");
        self.state = State::Idle;
    }

    /// Next impulse yaw offset in degrees: `RandomFloat(-cone/2, cone/2)`.
    /// `seed` starts the stream the first time.
    pub fn impulse_yaw(&mut self, seed: u64) -> f32 {
        let half = ATTACK_CONE / 2.;
        self.impulses = self.impulses.wrapping_add(1);
        self.rng
            .get_or_insert_with(|| crate::shared_random::UniformStream::new((seed as i32 & 0x7fff_ffff) | 1))
            .float(-half, half)
    }
}

/// Starts and stops the engine loops as the state changes and bends the
/// throttle loop's pitch while cutting.
pub fn audio(
    mut commands: bevy::prelude::Commands,
    state: Option<bevy::prelude::Res<crate::game_state::Match>>,
    queue: Option<bevy::prelude::ResMut<crate::game_audio::Queue>>,
    mut playing: bevy::prelude::Query<(
        bevy::prelude::Entity,
        &crate::game_audio::MapSound,
        Option<&mut bevy::audio::AudioSink>,
    )>,
    mut running: bevy::prelude::Local<Engine>,
) {
    use bevy::audio::AudioSinkPlayback;
    let (Some(state), Some(mut queue)) = (state, queue) else { return };
    let engine = if state.dead || state.infected { Engine::Off } else { state.chainsaw.engine() };
    if engine != *running {
        for id in [IDLE_LOOP, THROTTLE_LOOP] {
            queue.1.push(id);
        }
        for (entity, sound, _) in &playing {
            if sound.0 == IDLE_LOOP || sound.0 == THROTTLE_LOOP {
                commands.entity(entity).despawn();
            }
        }
        let start = match engine {
            Engine::Idle => Some(("Chainsaw.Idle", IDLE_LOOP)),
            Engine::Throttle => Some(("Chainsaw.FullThrottle", THROTTLE_LOOP)),
            Engine::Off => None,
        };
        if let Some((name, id)) = start {
            queue.0.push_back(crate::game_audio::Request {
                name: name.into(),
                position: None,
                looping: true,
                gain: 1.,
                map_entity: Some(id),
                soundlevel: None,
            });
        }
        *running = engine;
    }
    for (_, sound, sink) in &mut playing {
        if sound.0 == THROTTLE_LOOP {
            if let Some(mut sink) = sink {
                sink.set_speed(state.chainsaw.throttle_speed());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const DT: f32 = 1. / 30.;

    fn run(c: &mut Chainsaw, clip: &mut u32, attack: bool, seconds: f32) -> Frame {
        let mut total = Frame::default();
        for _ in 0..(seconds / DT).round() as u32 {
            let f = c.frame(true, clip, attack, false, false, DT);
            total.impulses += f.impulses;
            total.sounds.extend(f.sounds);
            total.empty |= f.empty;
        }
        total
    }

    #[test]
    fn deploy_starts_up_for_the_draw_animation_before_attacking() {
        let mut c = Chainsaw::default();
        let mut clip = 30;
        let f = c.frame(true, &mut clip, true, false, false, DT);
        assert_eq!(c.state, State::Startup);
        assert_eq!(f.sounds, vec!["Chainsaw.Start"]);
        // Holding the trigger during start-up does nothing.
        run(&mut c, &mut clip, true, 2.0);
        assert_eq!(c.state, State::Startup);
        run(&mut c, &mut clip, true, 0.1);
        assert_eq!(c.state, State::Active);
        assert!((STARTUP - 2.0583).abs() < 1e-3);
    }

    #[test]
    fn running_chainsaw_rushes_victims_once_a_second() {
        let mut c = Chainsaw::default();
        let mut clip = 30;
        run(&mut c, &mut clip, false, 2.0);
        assert_eq!(c.rush_serial, 0, "start-up does not attract");
        run(&mut c, &mut clip, false, 0.1);
        // Start-up completion, then the (unstarted, elapsed) timer next frame.
        assert_eq!(c.rush_serial, 2);
        run(&mut c, &mut clip, false, 3.0);
        assert_eq!(c.rush_serial, 5);
        // Holstered: no pulses.
        c.frame(false, &mut clip, false, false, false, DT);
        let before = c.rush_serial;
        for _ in 0..60 {
            c.frame(false, &mut clip, false, false, false, DT);
        }
        assert_eq!(c.rush_serial, before);
    }

    #[test]
    fn active_burns_one_fuel_a_second_and_impulses_every_tenth() {
        let mut c = Chainsaw::default();
        let mut clip = 30;
        run(&mut c, &mut clip, false, 2.2);
        assert_eq!(c.state, State::Idle);
        let f = run(&mut c, &mut clip, true, 3.0);
        assert_eq!(clip, 28, "3 s of throttle crosses the 1 s accumulator twice (strictly greater)");
        assert!((28..=30).contains(&f.impulses), "{}", f.impulses);
        // Releasing stops the attack but keeps the fuel accumulator.
        let f = c.frame(true, &mut clip, false, false, false, DT);
        assert_eq!(c.state, State::Idle);
        assert_eq!(f.sounds, vec!["Chainsaw.Stop"]);
    }

    #[test]
    fn shove_stops_the_attack_and_infinite_fuel_never_burns() {
        let mut c = Chainsaw::default();
        let mut clip = 30;
        run(&mut c, &mut clip, true, 2.2);
        assert!(c.attacking());
        c.frame(true, &mut clip, true, true, false, DT);
        assert_eq!(c.state, State::Idle);
        let mut clip = 5;
        let mut c = Chainsaw::default();
        for _ in 0..600 {
            c.frame(true, &mut clip, true, false, true, DT);
        }
        assert_eq!(clip, 5);
    }

    #[test]
    fn running_dry_dies_then_reports_empty_and_holster_goes_inactive() {
        let mut c = Chainsaw::default();
        let mut clip = 2;
        let f = run(&mut c, &mut clip, true, 5.0);
        assert_eq!(clip, 0);
        assert!(f.sounds.contains(&"Chainsaw.Die"));
        assert!(f.empty);
        assert_eq!(c.state, State::Inactive);

        let mut c = Chainsaw::default();
        let mut clip = 30;
        run(&mut c, &mut clip, true, 2.5);
        let f = c.frame(false, &mut clip, true, false, false, DT);
        assert_eq!(c.state, State::Inactive);
        assert_eq!(f.sounds, vec!["Chainsaw.Stop"]);
        // Holstered during start-up: no stop sound.
        let mut c = Chainsaw::default();
        c.frame(true, &mut clip, false, false, false, DT);
        let f = c.frame(false, &mut clip, false, false, false, DT);
        assert!(f.sounds.is_empty());
        // Deployed empty: stays inactive.
        let mut empty = 0;
        let f = c.frame(true, &mut empty, true, false, false, DT);
        assert_eq!(c.state, State::Inactive);
        assert!(f.empty);
    }

    #[test]
    fn engine_loops_follow_the_state_and_cutting_pulls_the_pitch_down() {
        let mut c = Chainsaw::default();
        let mut clip = 30;
        c.frame(true, &mut clip, false, false, false, DT);
        assert_eq!(c.engine(), Engine::Off, "start-up plays the one-shot start sound");
        run(&mut c, &mut clip, false, 2.2);
        assert_eq!(c.engine(), Engine::Idle);
        run(&mut c, &mut clip, true, 0.1);
        assert_eq!(c.engine(), Engine::Throttle);
        assert_eq!(c.throttle_speed(), 1.);
        for _ in 0..8 {
            c.cut();
        }
        assert_eq!(c.pitch_target, 50., "pitch floors at 50");
        run(&mut c, &mut clip, true, 0.2);
        assert!((c.throttle_speed() - 0.5).abs() < 0.02, "{}", c.throttle_speed());
        // 0.4 s without a cut: back toward full speed.
        run(&mut c, &mut clip, true, 2.0);
        assert!(c.throttle_speed() > 0.98, "{}", c.throttle_speed());
        c.frame(true, &mut clip, false, false, false, DT);
        assert_eq!(c.engine(), Engine::Idle);
        c.frame(false, &mut clip, false, false, false, DT);
        assert_eq!(c.engine(), Engine::Off);
    }

    #[test]
    fn impulse_yaw_stays_inside_half_the_cone() {
        let mut c = Chainsaw::default();
        let yaws: Vec<f32> = (0..500).map(|_| c.impulse_yaw(7)).collect();
        assert!(yaws.iter().all(|y| (-15. ..=15.).contains(y)));
        assert!(yaws.iter().any(|y| *y < -10.) && yaws.iter().any(|y| *y > 10.));
    }
}
