//! What the feet sensors of our Unity package say: when someone takes a step, how heavy it is, and whether a foot
//! stands on the wearer. Plain logic; the engine decides what follows. VRChat never says whose foot it is.

/// How far the sensor feels, in metres.
pub const REACH: f32 = 3.0;
/// How tall someone without the mark of our package counts, and at least one with it.
const USUAL: f32 = 1.6;
const GIANT: f32 = crate::kink::GIANT;
/// Someone this many times as tall as the wearer is bigger.
const BIGGER: f32 = 1.5;

/// Faster than this a foot is on its way, and slower than that it rests, in metres a second.
const MOVES: f32 = 0.6;
const RESTS: f32 = 0.25;
/// It rests for this long before it was a step, in ms.
const LANDED: i64 = 80;
/// A step is at least this long, in metres. Swaying is less.
const LENGTH: f32 = 0.08;
/// More at once is someone who respawned.
const JUMP: f32 = 1.5;
/// Two steps are at least this far apart.
const STEP_GAP: i64 = 250;

/// A foot on the wearer for this long is a stomp, and for that long they are trapped.
pub const STOMP: i64 = 500;
pub const TRAPPED: i64 = 3_000;
/// A sensor that says the same for this long is stuck.
pub const STUCK: i64 = 60_000;

/// How much taller the other one is, as far as anyone can tell.
pub fn ratio(own: Option<f32>, giant: bool) -> f32 {
    let own = own.filter(|h| h.is_finite() && *h > 0.0).unwrap_or(USUAL);
    (if giant { GIANT.max(USUAL) } else { USUAL }) / own
}

pub fn bigger(ratio: f32) -> bool {
    ratio >= BIGGER
}

/// How hard a step is felt, 10 to 100: closer and bigger is more. `near` is 1 right here and 0 at [`REACH`].
pub fn weight(near: f32, ratio: f32) -> u8 {
    // Eight times as tall is all of it.
    let size = (ratio.max(1.0).log2() / 3.0).clamp(0.0, 1.0);
    let close = if near.is_finite() { near.clamp(0.0, 1.0) } else { 0.0 };
    (((0.3 + 0.7 * size) * (0.3 + 0.7 * close)) * 100.0).round().clamp(10.0, 100.0) as u8
}

/// Finds the steps of the nearest foot.
#[derive(Debug, Default)]
pub struct Steps {
    /// How far it was last, and when.
    last: Option<(f32, i64)>,
    /// How far it went since it last rested.
    path: f32,
    rest: Option<i64>,
    at: Option<i64>,
}

impl Steps {
    /// True when a foot came down. `near` is 0 when nobody is.
    pub fn step(&mut self, near: f32, now: i64) -> bool {
        if !(near > 0.0) {
            (self.last, self.path, self.rest) = (None, 0.0, None);
            return false;
        }
        let far = (1.0 - near.min(1.0)) * REACH;
        let Some((was, t)) = self.last else {
            self.last = Some((far, now));
            return false;
        };
        let dt = now - t;
        if (0..40).contains(&dt) {
            return false;
        }
        self.last = Some((far, now));
        let by = (far - was).abs();
        if !(0..1_000).contains(&dt) || by > JUMP {
            (self.path, self.rest) = (0.0, None);
            return false;
        }
        let speed = by * 1000.0 / dt as f32;
        if speed >= RESTS {
            if speed >= MOVES || self.path > 0.0 {
                self.path += by;
            }
            self.rest = None;
            return false;
        }
        if now - *self.rest.get_or_insert(now - dt) < LANDED {
            return false;
        }
        let long = std::mem::take(&mut self.path) >= LENGTH;
        if !long || self.at.is_some_and(|a| (0..STEP_GAP).contains(&(now - a))) {
            return false;
        }
        self.at = Some(now);
        true
    }
}

/// What a foot on the wearer just did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tread {
    Stomp,
    Trapped,
    /// It lifted, or its sensor is stuck. For how long it was there, when it was a stomp.
    Off(i64),
}

/// A foot that stands on someone.
#[derive(Debug, Default)]
pub struct Under {
    from: Option<i64>,
    /// What was told of it, how close it was then, and since when that is the same.
    told: u8,
    near: f32,
    same: i64,
    stuck: bool,
}

impl Under {
    pub fn trapped(&self) -> bool {
        self.told >= 2
    }

    /// How long it stands there, once it is a stomp.
    pub fn since(&self) -> Option<i64> {
        self.from.filter(|_| self.told > 0)
    }

    pub fn step(&mut self, on: bool, near: f32, now: i64) -> Option<Tread> {
        if !on {
            self.stuck = false;
        }
        if near != self.near {
            (self.near, self.same, self.stuck) = (near, now, false);
        }
        if !on || self.stuck {
            return self.off(now);
        }
        let from = *self.from.get_or_insert_with(|| {
            self.same = now;
            now
        });
        if now - self.same >= STUCK {
            self.stuck = true;
            return self.off(now);
        }
        // Also when the clock was set back.
        if now < from {
            self.from = Some(now);
            return None;
        }
        let (told, what) = match (self.told, now - from) {
            (0, STOMP..) => (1, Tread::Stomp),
            (1, TRAPPED..) => (2, Tread::Trapped),
            _ => return None,
        };
        self.told = told;
        Some(what)
    }

    fn off(&mut self, now: i64) -> Option<Tread> {
        let from = self.from.take();
        (std::mem::take(&mut self.told) > 0).then(|| Tread::Off((now - from.unwrap_or(now)).max(0)))
    }
}

/// Quick touches fill it in so many ms, and it empties again in so many.
const FILLS: f32 = 8_000.0;
const EMPTIES: f32 = 10_000.0;
/// This many quick touches in a second tickle.
const QUICK: usize = 2;
/// A closer hand has to move this much for one touch. Less than the second at once is only shaking.
const STROKE: f32 = 0.15;
const SHAKES: f32 = 0.02;
/// After laughing they rest.
pub const LAUGH_REST: i64 = 30_000;

/// How ticklish the soles are. A hand that lies still does nothing.
#[derive(Debug, Default)]
pub struct Ticklish {
    level: f32,
    was: Vec<f32>,
    path: f32,
    hits: Vec<i64>,
    rest: Option<i64>,
}

impl Ticklish {
    pub fn level(&self) -> f32 {
        self.level
    }

    /// One quick touch.
    pub fn hit(&mut self, now: i64) {
        self.hits.push(now);
    }

    /// What the sensors say now, always in the same order. True when that was a quick touch.
    pub fn feel(&mut self, now_is: &[f32], now: i64) -> bool {
        let n = self.hits.len();
        for (i, v) in now_is.iter().enumerate() {
            let v = if v.is_finite() { *v } else { 0.0 };
            let d = self.was.get(i).map_or(0.0, |w| (v - w).abs());
            if d >= 0.5 {
                self.hits.push(now);
            } else if d >= SHAKES {
                self.path += d;
            }
        }
        if self.path >= STROKE {
            self.path = 0.0;
            self.hits.push(now);
        }
        self.was = now_is.iter().map(|v| if v.is_finite() { *v } else { 0.0 }).collect();
        self.hits.len() > n
    }

    /// True when it is full: they laugh.
    pub fn step(&mut self, dt: i64, now: i64) -> bool {
        self.hits.retain(|t| (0..1_000).contains(&(now - t)));
        self.rest = self.rest.filter(|t| (0..=LAUGH_REST).contains(&(t - now)));
        let by = if self.hits.len() >= QUICK && self.rest.is_none() { dt as f32 / FILLS } else { -(dt as f32) / EMPTIES };
        self.level = (self.level + by).clamp(0.0, 1.0);
        let full = self.level >= 1.0;
        if full {
            self.rest = Some(now + LAUGH_REST);
        }
        full
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One foot after the other, `long` metres each, `every` ms. The nearest one is felt.
    fn walk(long: f32, every: i64, steps: i64, from: f32) -> usize {
        let mut s = Steps::default();
        let mut n = 0;
        for t in (0..steps * every).step_by(50) {
            let k = t / every;
            // It swings in the first 60 % and stands for the rest.
            let part = ((t % every) as f32 / every as f32 / 0.6).min(1.0);
            let far = from - long * (k as f32 + part);
            n += usize::from(s.step(1.0 - far / REACH, 1_000 + t));
        }
        n
    }

    #[test]
    fn walking_makes_steps_and_standing_makes_none() {
        assert_eq!(walk(0.3, 600, 8, 2.8), 8, "a stroll");
        assert_eq!(walk(0.5, 400, 5, 2.8), 5, "a run");
        assert_eq!(walk(0.9, 1_500, 3, 2.9), 3, "a giant");
        let mut s = Steps::default();
        let sway = |t: i64| 0.5 + (t as f32 / 400.0).sin() * 0.01;
        assert!(!(0..60_000).step_by(50).any(|t| s.step(sway(t), t)), "swaying");
        assert!(!(0..60_000).step_by(50).any(|t| s.step(0.5 + (t % 100) as f32 * 0.0001, t)), "jitter");
        assert!(!(0..5_000).step_by(50).any(|t| s.step(0.0, t)), "nobody");
        // Someone appears right here, stands, and is gone again.
        assert!(!(0..5_000).step_by(50).any(|t| s.step(if t > 2_000 { 0.9 } else { 0.05 }, 10_000 + t)));
        assert!(!s.step(f32::NAN, 1));
    }

    /// So many seconds with a hand that is `near(ms)`. How often they laughed, and how full it is then.
    fn tickle(t: &mut Ticklish, from: i64, secs: i64, near: impl Fn(i64) -> f32) -> (usize, f32) {
        let n = (0..secs * 1000).step_by(50).filter(|ms| { t.feel(&[near(*ms), 0.0], from + ms); t.step(50, from + ms) }).count();
        (n, t.level())
    }

    #[test]
    fn quick_touches_tickle_and_a_still_hand_does_not() {
        let quick = |ms: i64| 0.5 + 0.2 * (ms as f32 / 80.0).sin();
        let mut t = Ticklish::default();
        assert_eq!(tickle(&mut t, 0, 7, quick).0, 0);
        assert_eq!(tickle(&mut t, 7_000, 3, quick).0, 1, "in about eight seconds");
        assert_eq!(tickle(&mut t, 10_000, 20, quick), (0, 0.0), "then they rest");
        assert_eq!(tickle(&mut t, 30_000, 20, quick).0, 1);
        for still in [(|_| 0.7) as fn(i64) -> f32, |ms| 0.7 + (ms % 100) as f32 * 1e-4, |ms| ms as f32 / 60_000.0] {
            assert_eq!(tickle(&mut Ticklish::default(), 0, 60, still), (0, 0.0));
        }
        // The older sensors only say yes or no: a hand that comes and goes.
        assert_eq!(tickle(&mut Ticklish::default(), 0, 10, |ms| f32::from(u8::from(ms / 300 % 2 == 0))).0, 1);
        assert_eq!(tickle(&mut Ticklish::default(), 0, 10, |_| f32::NAN), (0, 0.0));
        let mut t = Ticklish::default();
        tickle(&mut t, 0, 4, quick);
        assert!((0.3..0.6).contains(&t.level()));
        assert_eq!(tickle(&mut t, 4_000, 8, |_| 0.5).1, 0.0, "and it empties");
    }

    #[test]
    fn closer_and_bigger_is_heavier() {
        let r = |own, giant| ratio(Some(own), giant);
        assert!(!bigger(r(1.6, false)) && bigger(r(1.6, true)) && bigger(r(0.5, false)) && !bigger(r(3.0, true)) && !bigger(ratio(None, false)));
        assert!(weight(0.9, 8.0) > weight(0.3, 8.0) && weight(0.9, 8.0) > weight(0.9, 1.0));
        assert_eq!((weight(1.0, 100.0), weight(0.0, 0.01)), (100, 10));
        assert!((10..=100).contains(&weight(f32::NAN, f32::INFINITY)) && !bigger(r(f32::NAN, false)));
    }

    #[test]
    fn a_foot_stomps_traps_and_lifts() {
        let mut u = Under::default();
        let mut go = |on: bool, near: f32, from: i64, to: i64| (from..to).step_by(50).filter_map(|t| u.step(on, near + (t % 100) as f32 * 1e-4, t)).collect::<Vec<_>>();
        assert!(go(true, 0.9, 0, 400).is_empty() && go(false, 0.9, 400, 500).is_empty(), "a brush");
        assert_eq!(go(true, 0.9, 1_000, 2_000), [Tread::Stomp]);
        assert_eq!(go(true, 0.9, 2_000, 9_000), [Tread::Trapped]);
        assert_eq!(go(false, 0.5, 9_000, 9_100), [Tread::Off(8_000)]);
        assert_eq!(go(true, 0.9, 20_000, 120_000).len(), 2, "as long as it moves a little it is real");
    }

    #[test]
    fn a_stuck_sensor_ends_and_stays_out() {
        let mut u = Under::default();
        let all: Vec<_> = (0..200_000).step_by(50).filter_map(|t| u.step(true, 0.9, t)).collect();
        assert_eq!(all, [Tread::Stomp, Tread::Trapped, Tread::Off(STUCK)]);
        assert!(!u.trapped() && u.since().is_none());
        assert_eq!(u.step(false, 0.9, 200_000), None);
        assert_eq!((200_000..201_000).step_by(50).filter_map(|t| u.step(true, 0.8, t)).count(), 1, "and it works again");
    }
}
