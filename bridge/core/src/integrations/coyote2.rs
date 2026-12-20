//! DG-LAB Coyote 2.0, from DG-LAB's public protocol notes (github.com/dungeonlab-open/dglab-bluetooth-protocol).
//!
//! Unlike the 3.0 it has no combined frame: strength is one 3-byte value for both channels, and each
//! channel's waveform is one 3-byte "set" that plays for 100 ms, so a set goes out every tick. Values
//! are little-endian. The engine's 25 ms slices are folded four at a time into one set.

use std::time::{Duration, Instant};

use nyamote_protocol::bridge::{EstimLive, EstimStep, ESTIM_FREQ, ESTIM_MAX_STRENGTH};

use super::coyote::{clean_wave, EstimCmd, CHANNELS};

/// The name the box advertises.
pub const DEVICE_NAME: &str = "D-LAB ESTIM01";

/// `955Axxxx-0FE2-F5AA-A094-84B8D4F3E8AD`.
const fn uuid(short: u16) -> u128 {
    (0x955A_0000_0FE2_F5AA_A094_84B8_D4F3_E8AD_u128) | ((short as u128) << 96)
}
pub const BATTERY: u128 = uuid(0x1500);
/// Strength of both channels: read, write and notify.
pub const POWER: u128 = uuid(0x1504);
/// Waveform sets: channel A is written to 1506 and B to 1505.
pub const WAVE: [u128; CHANNELS] = [uuid(0x1506), uuid(0x1505)];

/// The box counts strength in steps of 7 of the app's strength (200 → 1400, at most 2047).
const STEP: u16 = 7;
/// Pulse widths past this sting; the official app stays at or below it too.
const MAX_WIDTH: u32 = 20;
/// A strength the box never confirmed is written again after this.
const RESEND: Duration = Duration::from_millis(500);

/// The 3-byte strength value: A in bits 21–11, B in bits 10–0.
pub fn power_bytes(a: u8, b: u8) -> [u8; 3] {
    let v = (u32::from(u16::from(a) * STEP) << 11) | u32::from(u16::from(b) * STEP);
    le3(v)
}

/// The app strengths in a power value, rounded.
pub fn parse_power(data: &[u8]) -> Option<[u8; CHANNELS]> {
    let [x, y, z, ..] = *data else { return None };
    let v = u32::from(x) | (u32::from(y) << 8) | (u32::from(z) << 16);
    let app = |raw: u32| ((raw + u32::from(STEP) / 2) / u32::from(STEP)).min(255) as u8;
    Some([app((v >> 11) & 0x7FF), app(v & 0x7FF)])
}

/// One 100 ms set: pulse period in ms (10–1000) and intensity 0–100, which sets the pulse width.
/// `X` pulses of 1 ms then a gap of `Y` ms, so X + Y is the period; X follows DG-LAB's rule of thumb.
pub fn wave_bytes(period_ms: u16, intensity: u8) -> [u8; 3] {
    let f = u32::from(period_ms.clamp(ESTIM_FREQ.0, ESTIM_FREQ.1));
    let x = ((f as f32 / 1000.0).sqrt() * 15.0).round().clamp(1.0, 31.0) as u32;
    let y = (f - x.min(f)).min(1023);
    let z = (u32::from(intensity.min(100)) * MAX_WIDTH + 50) / 100;
    le3((z << 15) | (y << 5) | x)
}

fn le3(v: u32) -> [u8; 3] {
    [v as u8, (v >> 8) as u8, (v >> 16) as u8]
}

/// What to write this tick.
#[derive(Debug, Default, PartialEq)]
pub struct Writes {
    pub power: Option<[u8; 3]>,
    pub waves: [Option<[u8; 3]>; CHANNELS],
}

/// The box's state. Pure, so the tests drive it without a device.
#[derive(Debug, Clone)]
pub struct Coyote2 {
    target: [u8; CHANNELS],
    actual: Option<[u8; CHANNELS]>,
    limit: [u8; CHANNELS],
    waves: [Vec<EstimStep>; CHANNELS],
    pos: [usize; CHANNELS],
    /// A strength written and not confirmed yet, and when.
    written: Option<([u8; CHANNELS], Instant)>,
    pub battery: Option<u8>,
}

impl Coyote2 {
    pub fn new(limit: [u8; CHANNELS]) -> Self {
        Self { target: [0; CHANNELS], actual: None, limit, waves: Default::default(), pos: [0; CHANNELS], written: None, battery: None }
    }

    pub fn apply(&mut self, cmd: EstimCmd) {
        let ch = |n: u8| (usize::from(n) < CHANNELS).then_some(usize::from(n));
        match cmd {
            EstimCmd::Strength { channel, strength } => {
                if let Some(c) = ch(channel) {
                    self.target[c] = strength.min(self.limit[c]).min(ESTIM_MAX_STRENGTH);
                }
            }
            EstimCmd::Wave { channel, wave } => {
                if let Some(c) = ch(channel) {
                    self.waves[c] = clean_wave(wave);
                    self.pos[c] = 0;
                }
            }
            EstimCmd::Stop(channel) => {
                for c in 0..CHANNELS {
                    if channel.is_none_or(|n| usize::from(n) == c) {
                        self.target[c] = 0;
                        self.waves[c].clear();
                    }
                }
            }
            EstimCmd::Limits(limit) => {
                for c in 0..CHANNELS {
                    self.limit[c] = limit[c].min(ESTIM_MAX_STRENGTH);
                    self.target[c] = self.target[c].min(self.limit[c]);
                }
            }
        }
    }

    /// Every 100 ms: the strength when it is not what the box has, and one set per playing channel.
    pub fn tick(&mut self, now: Instant) -> Writes {
        let mut w = Writes::default();
        let due = self.written.is_none_or(|(t, at)| t != self.target || now.saturating_duration_since(at) >= RESEND);
        if self.actual != Some(self.target) && due {
            w.power = Some(power_bytes(self.target[0], self.target[1]));
            self.written = Some((self.target, now));
        }
        for c in 0..CHANNELS {
            let wave = &self.waves[c];
            if wave.is_empty() || self.target[c] == 0 {
                continue;
            }
            // Four 25 ms slices make one set: their average period, and their strongest intensity.
            let slices: Vec<EstimStep> = (0..4).map(|k| wave[(self.pos[c] + k) % wave.len()]).collect();
            self.pos[c] = (self.pos[c] + 4) % wave.len();
            let period = slices.iter().map(|s| u32::from(s.0)).sum::<u32>() / 4;
            let intensity = slices.iter().map(|s| s.1).max().unwrap_or(0);
            if intensity > 0 {
                w.waves[c] = Some(wave_bytes(period as u16, intensity));
            }
        }
        w
    }

    /// A power value read or notified. Returns true when it changed. A change while nothing is on its
    /// way is the wearer pressing the box's own buttons, and becomes the target.
    pub fn on_power(&mut self, data: &[u8]) -> bool {
        let Some(now) = parse_power(data) else { return false };
        match self.written {
            Some((asked, _)) if asked == now => self.written = None,
            Some(_) => {}
            None if self.actual.is_some() => self.target = now.map(|s| s.min(ESTIM_MAX_STRENGTH)),
            None => {}
        }
        let changed = self.actual != Some(now);
        self.actual = Some(now);
        changed
    }

    pub fn live(&self) -> EstimLive {
        let a = self.actual.unwrap_or_default();
        EstimLive {
            strength: a.to_vec(),
            playing: (0..CHANNELS).map(|c| !self.waves[c].is_empty() && self.target[c] > 0).collect(),
            battery: self.battery,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuids() {
        assert_eq!(format!("{POWER:032x}"), "955a15040fe2f5aaa09484b8d4f3e8ad");
        assert_eq!(format!("{:032x}", WAVE[0]), "955a15060fe2f5aaa09484b8d4f3e8ad");
    }

    #[test]
    fn power_round_trips() {
        let b = power_bytes(200, 10);
        let v = u32::from(b[0]) | (u32::from(b[1]) << 8) | (u32::from(b[2]) << 16);
        assert_eq!((v >> 11, v & 0x7FF), (1400, 70));
        assert_eq!(parse_power(&b), Some([200, 10]));
        assert_eq!(parse_power(&[1]), None);
    }

    #[test]
    fn wave_sets() {
        // 100 ms period: X = round(sqrt(0.1) * 15) = 5, Y = 95; full intensity is width 20.
        let b = wave_bytes(100, 100);
        let v = u32::from(b[0]) | (u32::from(b[1]) << 8) | (u32::from(b[2]) << 16);
        assert_eq!((v & 0x1F, (v >> 5) & 0x3FF, v >> 15), (5, 95, 20));
        let v = {
            let b = wave_bytes(1000, 50);
            u32::from(b[0]) | (u32::from(b[1]) << 8) | (u32::from(b[2]) << 16)
        };
        assert_eq!((v & 0x1F, (v >> 5) & 0x3FF, v >> 15), (15, 985, 10));
    }

    #[test]
    fn strength_goes_out_until_confirmed_and_waves_every_tick() {
        let mut c = Coyote2::new([50, 50]);
        let t = Instant::now();
        assert_eq!(c.tick(t).power, Some(power_bytes(0, 0)), "zero first");
        assert!(c.on_power(&power_bytes(0, 0)));
        c.apply(EstimCmd::Strength { channel: 0, strength: 120 });
        c.apply(EstimCmd::Wave { channel: 0, wave: vec![EstimStep(100, 80); 4] });
        let w = c.tick(t);
        assert_eq!(w.power, Some(power_bytes(50, 0)), "held to the limit");
        assert_eq!(w.waves, [Some(wave_bytes(100, 80)), None]);
        assert_eq!(c.tick(t + Duration::from_millis(100)).power, None, "waiting for the answer");
        assert!(c.tick(t + RESEND).power.is_some(), "sent again");
        c.on_power(&power_bytes(50, 0));
        assert_eq!(c.live().strength, vec![50, 0]);
        assert!(c.live().playing[0]);
        c.apply(EstimCmd::Stop(None));
        let w = c.tick(t + RESEND * 2);
        assert_eq!(w.waves, [None, None]);
        assert_eq!(w.power, Some(power_bytes(0, 0)));
    }

    #[test]
    fn the_boxs_own_buttons_set_the_target() {
        let mut c = Coyote2::new([200, 200]);
        let t = Instant::now();
        c.tick(t);
        c.on_power(&power_bytes(0, 0));
        assert!(c.on_power(&power_bytes(12, 0)));
        assert_eq!(c.tick(t + RESEND).power, None, "nothing to change");
        assert_eq!(c.live().strength, vec![12, 0]);
    }
}
