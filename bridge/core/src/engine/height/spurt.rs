//! Growth in pulses with a rest after each, instead of one smooth curve. Where it ends and how long it takes stay
//! the same. Each pulse can be felt on the vest and on toys, and heard on avatars with our Unity package.

use super::Way;
use crate::engine::{Action, Engine};
use crate::integrations::vest::{At, VestCmd};
use crate::kink::Felt;
use crate::stream::Level;

/// Someone else hears it on the avatar.
const SOUND: &str = "Nyamote/Spurt";
const SOUND_MS: i64 = 500;
/// The most pulses, and how long one takes where growing is at once otherwise.
const MOST: u8 = 8;
const EACH: i64 = 1_200;
/// This share of each pulse grows, the rest is still.
const MOVES: f32 = 0.55;
const FELT: u8 = 50;

/// Who made them grow. Toys only follow what the wearer did, or feet.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::engine) enum Cause {
    #[default]
    Own,
    /// Someone's voice, or their headpats.
    Others,
    /// A tip or the like. `nsfw`: from a platform that allows it.
    Stream { nsfw: bool },
}

/// How far it is, from 0 to 1, when `t` of the time is over.
pub(super) fn curve(t: f32, pulses: u8) -> f32 {
    if pulses < 2 || t >= 1.0 {
        return t.min(1.0);
    }
    let n = f32::from(pulses);
    let part = (t * n).fract() / MOVES;
    let eased = if part >= 1.0 { 1.0 } else { part * part * (3.0 - 2.0 * part) };
    (((t * n).floor() + eased) / n).min(1.0)
}

/// Which pulse it is in, from 1.
pub(super) fn pulse(t: f32, pulses: u8) -> u8 {
    if pulses < 2 { 0 } else { ((t * f32::from(pulses)) as u8 + 1).min(pulses) }
}

impl Engine {
    /// So many pulses for one growth. 0: it is smooth.
    pub(super) fn spurts(&self, way: Way) -> u8 {
        let n = self.integ.settings.height.spurts;
        if way == Way::Bigger && n >= 2 { n.min(MOST) } else { 0 }
    }

    /// How long a growth takes in ms, with `secs` as the wearer set it.
    pub(super) fn spurts_take(&self, way: Way, secs: u16) -> i64 {
        if secs == 0 { i64::from(self.spurts(way)) * EACH } else { i64::from(secs) * 1000 }
    }

    /// A pulse starts.
    pub(super) fn spurt(&mut self, out: &mut Vec<Action>) {
        self.kink.book.size.spurts = self.kink.book.size.spurts.saturating_add(1);
        if self.avatar.as_ref().is_some_and(|a| a.params.get(SOUND).is_some_and(|p| p.access.writable())) {
            self.own_set(out, SOUND, nyamote_protocol::Value::Bool(true));
            self.size.sound = Some(self.size.clock + SOUND_MS);
        }
        let cause = self.size.cause;
        let (devices, nsfw) = match cause {
            Cause::Stream { nsfw } => (self.integ.settings.streaming.level >= Level::Devices, nsfw),
            _ => (true, true),
        };
        let s = &self.integ.settings;
        if s.height.spurt_vest && devices && self.vest_feels() && (cause == Cause::Own || s.vest.feels_others()) {
            self.felt.pressed = true;
            out.push(Action::Vest(VestCmd::Press { at: At::All, level: FELT, ms: 500 }));
        }
        let k = &s.adult.kink;
        if k.is(|k| k.grow.on && k.grow.toys) && devices && nsfw && cause != Cause::Others {
            let power = k.grow.power;
            self.kink_spurt(out, power, Felt::Spurt);
        }
    }

    /// The sound ends by itself.
    pub(super) fn spurt_tick(&mut self, out: &mut Vec<Action>) {
        if self.size.sound.is_some_and(|t| self.size.clock >= t) {
            self.size.sound = None;
            self.own_set(out, SOUND, nyamote_protocol::Value::Bool(false));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{rig, run, told, with_jackal};
    use super::*;
    use nyamote_protocol::Value;

    #[test]
    fn the_curve_rests_and_ends_where_it_should() {
        for n in 2..=MOST {
            let all: Vec<f32> = (0..=1000).map(|i| curve(i as f32 / 1000.0, n)).collect();
            assert!(all.windows(2).all(|w| w[1] >= w[0] - 1e-6) && all[0] == 0.0 && all[1000] == 1.0);
            let still = all.windows(2).filter(|w| w[1] - w[0] < 1e-6).count();
            assert!((380..480).contains(&still), "{n}: {still}");
        }
        assert_eq!((curve(0.3, 0), pulse(0.0, 3), pulse(0.99, 3), pulse(1.0, 3), pulse(0.5, 0)), (0.3, 1, 3, 3, 0));
    }

    #[test]
    fn it_ends_at_the_same_height_and_never_past_the_limit() {
        for (secs, max) in [(0, 5.0), (6, 5.0), (0, 1.7)] {
            let height = |spurts| {
                let mut e = rig(|h| (h.grow_s, h.max, h.spurts) = (secs, max, spurts));
                e.on_param(nyamote_protocol::rules::HEIGHT_PARAM, Value::Float(1.6));
                let mut out = e.size_pressed(Way::Bigger);
                out.extend((0..200).flat_map(|n| { let mut o = Vec::new(); e.size_watch(&mut o, 1_000_000 + n * 50); o }));
                let all: Vec<f32> = out.iter().filter_map(|a| if let Action::Osc(crate::engine::OscOut::Height(h)) = a { Some(*h) } else { None }).collect();
                assert!(all.iter().all(|h| *h <= max * 1.0001));
                (*all.last().unwrap(), all.len())
            };
            let (smooth, spurts) = (height(0), height(4));
            assert_eq!(smooth.0, spurts.0);
            assert!(spurts.1 > 4);
        }
    }

    #[test]
    fn jackal_gets_the_same_as_before() {
        let sent = |spurts| {
            let mut e = with_jackal(|h| h.spurts = spurts);
            e.size_pressed(Way::Bigger);
            run(&mut e, 5_000).1
        };
        assert_eq!(sent(0), sent(5));
        let _ = told(&[]);
    }
}
