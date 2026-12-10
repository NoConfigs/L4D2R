//! Screen shake: UTIL_ScreenShake (server util.cpp) and the client's
//! CViewEffects::Shake / CalcShake / ApplyShake (client view_effects.cpp).
//!
//! The server half picks the players a shake reaches (ground check, linear
//! falloff over the radius, amplitude capped at 16) and sends each a "Shake"
//! message. The client keeps up to 32 shakes. Every frame each one re-rolls
//! its random offset and roll at its frequency, fades with the square of
//! the remaining time over a sine that speeds up as it ends, and loses a
//! little amplitude. The sum moves the view origin and roll; the view model
//! takes a tenth of it.

use bevy::prelude::*;
use l4d2r_game_core::random::UniformRandomStream;

/// MAX_SHAKE_AMPLITUDE (util.cpp).
pub const MAX_AMPLITUDE: f32 = 16.;
/// MAX_SHAKES (view_effects.cpp).
pub const MAX_SHAKES: usize = 32;
/// ApplyShake factor for the view model (terrorviewmodel.cpp).
pub const VIEW_MODEL_FACTOR: f32 = 0.1;

/// ShakeCommand_t (public/shake.h).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Start,
    Stop,
    Amplitude,
    Frequency,
    StartRumbleOnly,
    StartNoRumble,
}

/// A UTIL_ScreenShake call, in Source units.
#[derive(Clone, Copy, Debug)]
pub struct Request {
    pub center: [f32; 3],
    pub amplitude: f32,
    pub frequency: f32,
    pub duration: f32,
    /// 0 shakes every client.
    pub radius: f32,
    pub command: Command,
    /// bAirShake: also start the shake for players off the ground.
    pub air: bool,
}

static REQUESTS: std::sync::Mutex<Vec<Request>> = std::sync::Mutex::new(Vec::new());

/// UTIL_ScreenShake: queued, resolved against the local player by the camera.
pub fn screen_shake(request: Request) {
    if let Ok(mut q) = REQUESTS.lock() {
        if q.len() < 256 {
            q.push(request);
        }
    }
}

/// UTIL_ScreenShake(center, amplitude, frequency, duration, radius,
/// SHAKE_START) from a render-space position.
pub fn start(center: Vec3, amplitude: f32, frequency: f32, duration: f32, radius: f32) {
    let unit = crate::collision::UNIT;
    screen_shake(Request {
        center: [center.x / unit, -center.z / unit, center.y / unit],
        amplitude,
        frequency,
        duration,
        radius,
        command: Command::Start,
        air: false,
    });
}

pub(crate) fn take_requests() -> Vec<Request> {
    REQUESTS.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default()
}

/// ComputeShakeAmplitude: < 0 means outside the radius (ignore every command).
pub fn local_amplitude(center: [f32; 3], player_center: [f32; 3], amplitude: f32, radius: f32) -> f32 {
    if radius <= 0. {
        return amplitude;
    }
    let d = [center[0] - player_center[0], center[1] - player_center[1], center[2] - player_center[2]];
    let distance = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if distance <= radius {
        amplitude * (1. - distance / radius)
    } else {
        -1.
    }
}

/// UTIL_ScreenShake + TransmitShakeEvent for one player: the message the
/// client gets, or None. `on_ground` is FL_ONGROUND; `player_center` is
/// WorldSpaceCenter.
pub fn message(r: &Request, player_center: [f32; 3], on_ground: bool) -> Option<(Command, f32, f32, f32)> {
    let amplitude = r.amplitude.min(MAX_AMPLITUDE);
    if !r.air && r.command == Command::Start && !on_ground {
        return None;
    }
    let local = local_amplitude(r.center, player_center, amplitude, r.radius);
    if local < 0. {
        return None;
    }
    if local > 0. || r.command == Command::Stop {
        let local = if r.command == Command::Stop { 0. } else { local };
        return Some((r.command, local, r.frequency, r.duration));
    }
    None
}

#[derive(Clone, Debug)]
struct Shake {
    endtime: f32,
    duration: f32,
    amplitude: f32,
    frequency: f32,
    next_shake: f32,
    offset: [f32; 3],
    angle: f32,
    command: Command,
}

/// CViewEffects' shake list and this frame's applied offset (Source units)
/// and roll (degrees).
pub struct View {
    shakes: Vec<Shake>,
    pub offset: [f32; 3],
    pub angle: f32,
    rng: UniformRandomStream,
}

impl Default for View {
    fn default() -> Self {
        Self { shakes: Vec::new(), offset: [0.; 3], angle: 0., rng: UniformRandomStream::new(0x5348) }
    }
}

impl View {
    /// CViewEffects::Shake.
    pub fn shake(&mut self, now: f32, command: Command, amplitude: f32, frequency: f32, duration: f32) {
        match command {
            Command::Start | Command::StartRumbleOnly if self.shakes.len() < MAX_SHAKES => self.shakes.push(Shake {
                endtime: now + duration,
                duration,
                amplitude,
                frequency,
                next_shake: 0.,
                offset: [0.; 3],
                angle: 0.,
                command,
            }),
            Command::Stop => self.clear(),
            Command::Amplitude => {
                if let Some(s) = self.longest() {
                    s.amplitude = amplitude;
                }
            }
            Command::Frequency => {
                if let Some(s) = self.longest() {
                    s.frequency = frequency;
                }
            }
            // SHAKE_START_NORUMBLE is not added (retail's check only takes
            // START and START_RUMBLEONLY), and a full list drops the start.
            _ => {}
        }
    }

    /// ClearAllShakes.
    pub fn clear(&mut self) {
        self.shakes.clear();
    }

    pub fn active(&self) -> usize {
        self.shakes.len()
    }

    /// FindLongestShake: the first with the greatest duration.
    fn longest(&mut self) -> Option<&mut Shake> {
        let mut best: Option<usize> = None;
        for (i, s) in self.shakes.iter().enumerate() {
            if best.is_none_or(|b| s.duration > self.shakes[b].duration) {
                best = Some(i);
            }
        }
        best.map(|i| &mut self.shakes[i])
    }

    /// CViewEffects::CalcShake (walks the list from the back and retires
    /// expired shakes with FastRemove, as retail does).
    pub fn calc(&mut self, now: f32, frametime: f32) {
        self.offset = [0.; 3];
        self.angle = 0.;
        let mut n = self.shakes.len();
        while n > 0 {
            n -= 1;
            let s = &self.shakes[n];
            if now > s.endtime || s.duration <= 0. || s.amplitude <= 0. || s.frequency <= 0. {
                // FastRemove: the tail element takes the slot.
                self.shakes.swap_remove(n);
                continue;
            }
            let s = &mut self.shakes[n];
            if now > s.next_shake {
                s.next_shake = now + 1. / s.frequency;
                for i in 0..3 {
                    s.offset[i] = self.rng.random_float(-s.amplitude, s.amplitude);
                }
                s.angle = self.rng.random_float(-s.amplitude * 0.25, s.amplitude * 0.25);
            }
            let mut fraction = (s.endtime - now) / s.duration;
            let freq = if fraction != 0. { s.frequency / fraction } else { 0. };
            fraction *= fraction;
            let angle = (now * freq).min(1e8);
            fraction *= angle.sin();
            if s.command != Command::StartRumbleOnly {
                for i in 0..3 {
                    self.offset[i] += s.offset[i] * fraction;
                }
                self.angle += s.angle * fraction;
            }
            s.amplitude -= s.amplitude * (frametime / (s.duration * s.frequency));
        }
    }
}

/// Bevy view: what sync_camera applied this frame (render-space offset,
/// roll radians), for the view model's 0.1 share.
#[derive(Clone, Copy, Default)]
pub struct Applied {
    pub offset: Vec3,
    pub roll: f32,
}
pub(crate) static APPLIED: std::sync::Mutex<Applied> =
    std::sync::Mutex::new(Applied { offset: Vec3::ZERO, roll: 0. });

/// env_shake spawnflags (envshake.cpp).
pub const SF_EVERYONE: u32 = 0x1;
pub const SF_INAIR: u32 = 0x4;
pub const SF_NO_VIEW: u32 = 0x20;
pub const SF_NO_RUMBLE: u32 = 0x40;

/// CEnvShake inputs (StartShake/StopShake/Amplitude/Frequency) on an
/// env_shake with these keyvalues. Returns the UTIL_ScreenShake call, if
/// the view is shaken. `amplitude`/`frequency` are updated by their inputs.
pub fn env_shake_input(
    input: &str,
    param: &str,
    origin: [f32; 3],
    spawnflags: u32,
    amplitude: &mut f32,
    frequency: &mut f32,
    duration: f32,
    radius: f32,
) -> Option<Request> {
    let command = match input.to_ascii_lowercase().as_str() {
        "startshake" => {
            if spawnflags & SF_NO_RUMBLE != 0 {
                Command::StartNoRumble
            } else if spawnflags & SF_NO_VIEW != 0 {
                Command::StartRumbleOnly
            } else {
                Command::Start
            }
        }
        "stopshake" => Command::Stop,
        "amplitude" => {
            *amplitude = param.trim().parse().unwrap_or(0.);
            Command::Amplitude
        }
        "frequency" => {
            *frequency = param.trim().parse().unwrap_or(0.);
            Command::Frequency
        }
        _ => return None,
    };
    // ApplyShake only sends the screen shake when the view or rumble is on.
    if spawnflags & SF_NO_VIEW != 0 && spawnflags & SF_NO_RUMBLE != 0 {
        return None;
    }
    Some(Request {
        center: origin,
        amplitude: *amplitude,
        frequency: *frequency,
        duration,
        // Spawn zeroes m_Radius for SF_SHAKE_EVERYONE.
        radius: if spawnflags & SF_EVERYONE != 0 { 0. } else { radius },
        command,
        air: spawnflags & SF_INAIR != 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn falloff_ground_and_cap() {
        let r = Request { center: [0.; 3], amplitude: 40., frequency: 10., duration: 2., radius: 500., command: Command::Start, air: false };
        // Amplitude capped at 16, then linear falloff: 250 of 500 -> 8.
        assert_eq!(message(&r, [250., 0., 0.], true), Some((Command::Start, 8., 10., 2.)));
        assert_eq!(message(&r, [600., 0., 0.], true), None);
        assert_eq!(message(&r, [0.; 3], false), None, "start needs the ground");
        assert!(message(&Request { air: true, ..r }, [0.; 3], false).is_some());
        // Stop reaches players in the radius with amplitude 0, even airborne.
        assert_eq!(message(&Request { command: Command::Stop, ..r }, [10., 0., 0.], false), Some((Command::Stop, 0., 10., 2.)));
        // At the edge the amplitude is 0: no message.
        assert_eq!(message(&r, [500., 0., 0.], true), None);
        assert_eq!(local_amplitude([0.; 3], [1e6, 0., 0.], 5., 0.), 5.);
    }

    #[test]
    fn shake_fades_and_retires() {
        let mut v = View::default();
        v.shake(0., Command::Start, 4., 2., 1.);
        v.calc(0.1, 0.1);
        let first = v.offset;
        assert!(first.iter().any(|c| *c != 0.));
        // Envelope ((end - now) / duration)^2 x sin(now x freq / fraction).
        let f = 0.9_f32;
        let envelope = f * f * (0.1 * 2. / f).sin();
        for c in first {
            assert!(c.abs() <= 4. * envelope.abs() + 1e-5);
        }
        assert!(v.angle.abs() <= 1. * envelope.abs() + 1e-5);
        // Amplitude decays by frametime / (duration x frequency).
        assert!((v.shakes[0].amplitude - 4. * (1. - 0.1 / 2.)).abs() < 1e-5);
        v.calc(1.01, 0.1);
        assert_eq!(v.active(), 0);
        assert_eq!(v.offset, [0.; 3]);
        // Rumble-only shakes do not move the view; NoRumble starts are ignored.
        v.shake(2., Command::StartRumbleOnly, 4., 2., 1.);
        v.shake(2., Command::StartNoRumble, 4., 2., 1.);
        assert_eq!(v.active(), 1);
        v.calc(2.1, 0.1);
        assert_eq!(v.offset, [0.; 3]);
        v.shake(2.1, Command::Stop, 0., 0., 0.);
        assert_eq!(v.active(), 0);
    }

    #[test]
    fn longest_shake_takes_amplitude_and_list_caps() {
        let mut v = View::default();
        v.shake(0., Command::Start, 1., 1., 1.);
        v.shake(0., Command::Start, 1., 1., 5.);
        v.shake(0., Command::Amplitude, 9., 0., 0.);
        assert_eq!(v.shakes[1].amplitude, 9.);
        v.shake(0., Command::Frequency, 0., 7., 0.);
        assert_eq!(v.shakes[1].frequency, 7.);
        for _ in 0..40 {
            v.shake(0., Command::Start, 1., 1., 1.);
        }
        assert_eq!(v.active(), MAX_SHAKES);
    }

    #[test]
    fn env_shake_inputs() {
        let (mut a, mut f) = (4., 2.5);
        let r = env_shake_input("StartShake", "", [1., 2., 3.], SF_EVERYONE | SF_INAIR, &mut a, &mut f, 3., 200.).unwrap();
        assert_eq!((r.command, r.radius, r.air), (Command::Start, 0., true));
        let r = env_shake_input("Amplitude", "12", [0.; 3], 0, &mut a, &mut f, 3., 200.).unwrap();
        assert_eq!((r.command, a, r.amplitude, r.radius), (Command::Amplitude, 12., 12., 200.));
        let r = env_shake_input("StartShake", "", [0.; 3], SF_NO_RUMBLE, &mut a, &mut f, 3., 200.).unwrap();
        assert_eq!(r.command, Command::StartNoRumble);
        assert!(env_shake_input("StartShake", "", [0.; 3], SF_NO_VIEW | SF_NO_RUMBLE, &mut a, &mut f, 3., 200.).is_none());
        assert!(env_shake_input("Kill", "", [0.; 3], 0, &mut a, &mut f, 3., 200.).is_none());
    }
}
