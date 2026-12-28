//! Did the partner finish inside? The avatar can't say, so the bridge guesses from how it ends: thrusts,
//! often faster ones, then deep and still, then out. The older rule, deep enough for long enough, is
//! still there, and so is a parameter the wearer turns on themself.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use crate::engine::Strokes;
use crate::pregnancy::Plan;

/// What happens when it looks like it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Came {
    /// Ask the wearer. No answer doesn't count.
    Ask,
    #[default]
    Auto,
    /// No guessing: only the wearer's own parameter.
    Param,
}

/// How the bridge guesses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Guess {
    /// From how it ends.
    #[default]
    Ending,
    /// Deep enough for long enough, once per session.
    Hold,
}

/// What their avatar said, next to what the bridge guessed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Heard {
    New,
    /// The guess was about this one.
    Same,
    /// Another one right after: a second cock, or someone else.
    More,
}

/// This many a minute, at most, however often it is said.
pub const MANY: usize = 8;

/// Less than this is not in.
pub const IN: f32 = 0.02;
/// Everything starts over after this long without contact.
const SESSION_GAP: i64 = 120_000;
/// Two in a row are at least this far apart.
pub const AGAIN: i64 = 60_000;
/// The run-up: this many thrusts in this time, right before it goes still.
const RUN_UP: usize = 8;
const RUN_UP_MS: i64 = 30_000;
/// Faster at the end: the last moments against what came before them.
const LAST_MS: i64 = 6_000;
const FASTER: f32 = 1.2;
/// Still: the depth moves less than this.
const SWING: f32 = 0.12;
/// Still for this long, then out; or, after a faster end, still for a little longer.
const STILL_MS: i64 = 3_000;
const STILL_FAST_MS: i64 = 5_000;
/// Out for this long is really out.
const OUT_MS: i64 = 1_500;
/// Pulling out comes this soon after being still.
const OUT_BY: i64 = 30_000;
/// The wearer's own parameter counts this long after the last contact.
pub const NEAR_MS: i64 = 30_000;

#[derive(Debug, Clone, Copy)]
struct Still {
    since: i64,
    low: f32,
    high: f32,
    faster: bool,
}

/// Follows the deepest socket that counts.
#[derive(Debug, Default)]
pub struct Finish {
    strokes: Strokes,
    /// When the last thrusts were.
    thrusts: VecDeque<i64>,
    peak: f32,
    still: Option<Still>,
    /// It was still, until then: pulling out now is the end.
    waited: Option<i64>,
    last: i64,
    last_in: Option<i64>,
    held: i64,
    held_counted: bool,
    counted_at: Option<i64>,
    /// When their avatar said so, in the last minute.
    told: Vec<i64>,
}

impl Finish {
    /// The depth now, 0..1. True when it looks like they just finished.
    pub fn step(&mut self, depth: f32, plan: &Plan, now: i64) -> bool {
        let dt = if self.last == 0 { 0 } else { (now - self.last).clamp(0, 2000) };
        self.last = now;
        if depth > IN {
            self.last_in = Some(now);
        } else if self.last_in.is_some_and(|t| now - t > SESSION_GAP) {
            *self = Self { last: now, counted_at: self.counted_at, ..Self::default() };
        }
        let deep = depth * 100.0 >= f32::from(plan.depth.clamp(5, 100));
        match plan.guess {
            Guess::Hold => self.hold(deep, plan, dt) && self.count(now),
            Guess::Ending => self.ending(depth, deep, now) && self.count(now),
        }
    }

    fn hold(&mut self, deep: bool, plan: &Plan, dt: i64) -> bool {
        if !deep {
            return false;
        }
        self.held += dt;
        if self.held_counted || self.held < i64::from(plan.hold_s.max(1)) * 1000 {
            return false;
        }
        self.held_counted = true;
        true
    }

    fn ending(&mut self, depth: f32, deep: bool, now: i64) -> bool {
        self.peak = self.peak.max(depth);
        if self.strokes.feed(depth) {
            self.thrusts.push_back(now);
            // They go on: that was a pause.
            (self.still, self.waited) = (None, None);
        }
        while self.thrusts.front().is_some_and(|t| now - t > RUN_UP_MS) {
            self.thrusts.pop_front();
        }
        if !deep || depth < self.peak * 0.6 {
            self.still = None;
            let out = self.last_in.map_or(0, |t| now - t);
            return out >= OUT_MS && self.waited.is_some_and(|t| now - t < OUT_BY);
        }
        if let Some(s) = &mut self.still {
            (s.low, s.high) = (s.low.min(depth), s.high.max(depth));
            if s.high - s.low <= SWING {
                let len = now - s.since;
                if len >= STILL_MS {
                    self.waited = Some(now);
                }
                return s.faster && len >= STILL_FAST_MS;
            }
        }
        self.still = (self.thrusts.len() >= RUN_UP).then(|| Still { since: now, low: depth, high: depth, faster: self.faster(now) });
        false
    }

    /// Whether the last thrusts came faster than the ones before them.
    fn faster(&self, now: i64) -> bool {
        let end = self.thrusts.back().copied().unwrap_or(now);
        let cut = end - LAST_MS;
        let (before, last): (Vec<i64>, Vec<i64>) = self.thrusts.iter().partition(|t| **t < cut);
        // Thrusts per millisecond, from the first to the last of them.
        let pace = |t: &[i64]| match (t.first(), t.last()) {
            (Some(a), Some(b)) if b > a => (t.len() - 1) as f32 / (b - a) as f32,
            _ => 0.0,
        };
        before.len() >= 4 && last.len() >= 4 && pace(&last) >= pace(&before) * FASTER
    }

    /// The wearer's own parameter came on. True when it counts; `sensed`: the avatar can tell whether
    /// someone is in, so someone has to be.
    pub fn told(&mut self, sensed: bool, now: i64) -> bool {
        (!sensed || self.near(NEAR_MS, now)) && self.count(now)
    }

    /// The avatar of whoever is in says that they finished. Each time it does is one of its own, but the first can be
    /// about the one just guessed. None when nobody is in, or it was said too often.
    pub fn heard(&mut self, now: i64) -> Option<Heard> {
        if !self.near(NEAR_MS, now) {
            return None;
        }
        self.told.retain(|t| (0..AGAIN).contains(&(now - t)));
        let heard = match self.counted_at.filter(|t| (0..AGAIN).contains(&(now - t))) {
            None => {
                self.count(now);
                Heard::New
            }
            Some(t) if !self.told.iter().any(|x| *x >= t) => Heard::Same,
            Some(_) if self.told.len() >= MANY => return None,
            Some(_) => {
                // What is guessed next is most likely about this one.
                self.counted_at = Some(now);
                Heard::More
            }
        };
        self.told.push(now);
        Some(heard)
    }

    /// It went deep and still after thrusts, now or a moment ago: whoever is in most likely just finished.
    pub fn ended(&self, now: i64) -> bool {
        self.still.is_some_and(|s| now - s.since >= STILL_MS) || [self.waited, self.counted_at].into_iter().flatten().any(|t| (0..OUT_BY).contains(&(now - t)))
    }

    /// When someone was last in.
    pub fn last_in(&self) -> Option<i64> {
        self.last_in
    }

    /// Someone is in, or was until `ms` ago.
    pub fn near(&self, ms: i64, now: i64) -> bool {
        self.last_in.is_some_and(|t| now - t <= ms)
    }

    /// The wearer said so themself. True when it counts, false when this one was counted already.
    pub fn said(&mut self, now: i64) -> bool {
        self.held_counted = true;
        self.count(now)
    }

    /// What it just noticed went unused, so the next sign still counts.
    pub fn unused(&mut self) {
        self.counted_at = None;
    }

    /// Once per finish, however many ways it was noticed. The next one needs its own run-up.
    fn count(&mut self, now: i64) -> bool {
        self.thrusts.clear();
        self.peak = 0.0;
        (self.still, self.waited) = (None, None);
        if self.counted_at.is_some_and(|t| (0..AGAIN).contains(&(now - t))) {
            return false;
        }
        self.counted_at = Some(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Rig {
        f: Finish,
        plan: Plan,
        now: i64,
        n: usize,
    }

    impl Rig {
        fn new(guess: Guess) -> Self {
            Self { f: Finish::default(), plan: Plan { guess, ..Plan::default() }, now: 1_000_000, n: 0 }
        }

        fn at(&mut self, depth: f32) {
            self.now += 50;
            self.n += usize::from(self.f.step(depth, &self.plan, self.now));
        }

        /// Thrusts between 0.2 and 0.9, each `ms` long.
        fn thrust(&mut self, times: usize, ms: i64) -> &mut Self {
            for _ in 0..times {
                let steps = ms / 50;
                for i in 0..steps {
                    let x = i as f32 / steps as f32;
                    self.at(0.55 - 0.35 * (x * std::f32::consts::TAU).cos());
                }
            }
            self
        }

        /// Stay there, with a little shaking.
        fn stay(&mut self, depth: f32, secs: i64) -> &mut Self {
            for i in 0..secs * 20 {
                self.at(if depth > 0.0 { depth + 0.02 * (i % 3) as f32 } else { 0.0 });
            }
            self
        }
    }

    #[test]
    fn faster_then_deep_and_still_counts() {
        let mut r = Rig::new(Guess::Ending);
        r.thrust(20, 1000).thrust(12, 500);
        assert_eq!(r.n, 0);
        assert_eq!(r.stay(0.85, 8).n, 1, "still inside: it counts already");
        assert_eq!(r.stay(0.0, 10).n, 1, "pulling out is the same one");
    }

    #[test]
    fn deep_still_and_out_counts_without_a_faster_end() {
        let mut r = Rig::new(Guess::Ending);
        r.thrust(20, 800);
        assert_eq!(r.stay(0.85, 10).n, 0);
        assert_eq!(r.stay(0.0, 3).n, 1);
    }

    #[test]
    fn pauses_and_leaving_do_not_count() {
        let mut r = Rig::new(Guess::Ending);
        assert_eq!(r.thrust(20, 800).stay(0.85, 10).thrust(20, 800).n, 0, "a pause, and on it goes");
        assert_eq!(r.stay(0.0, 60).n, 0, "out in the middle of it");
        let mut r = Rig::new(Guess::Ending);
        assert_eq!(r.stay(0.9, 300).stay(0.0, 60).n, 0, "only sitting there");
        assert_eq!(r.thrust(20, 800).stay(0.25, 10).stay(0.0, 10).n, 0, "not deep");
    }

    #[test]
    fn it_can_happen_again_after_a_new_run_up() {
        let mut r = Rig::new(Guess::Ending);
        r.thrust(20, 1000).thrust(12, 500).stay(0.85, 8);
        assert_eq!(r.stay(0.85, 120).n, 1);
        assert_eq!(r.thrust(20, 1000).thrust(12, 500).stay(0.85, 8).n, 2);
        // Right after it: too soon.
        assert_eq!(r.thrust(20, 1000).thrust(12, 500).stay(0.85, 8).n, 2);
    }

    #[test]
    fn holding_counts_once_a_session() {
        let mut r = Rig::new(Guess::Hold);
        assert_eq!(r.stay(0.2, 60).n, 0, "not deep enough");
        assert_eq!(r.stay(0.8, 10).n, 0, "not long enough");
        assert_eq!(r.stay(0.0, 10).n, 0);
        assert_eq!(r.stay(0.8, 11).n, 1, "pulling out for a moment is the same session");
        assert_eq!(r.stay(0.8, 300).n, 1);
        assert_eq!(r.stay(0.0, 130).n, 1);
        assert_eq!(r.stay(0.8, 21).n, 2, "a new session");
    }

    #[test]
    fn the_wearers_parameter_needs_someone_there() {
        let mut r = Rig::new(Guess::Ending);
        assert!(!r.f.told(true, r.now), "nobody is in");
        r.thrust(3, 800);
        assert!(r.f.told(true, r.now));
        assert!(!r.f.told(true, r.now + 5_000), "the same one");
        assert!(Rig::new(Guess::Ending).f.told(false, 5), "an avatar that can't tell");
    }
}
