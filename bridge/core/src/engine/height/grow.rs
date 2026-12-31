//! Growing by itself: what happens to the wearer, or a stream, makes them bigger by some steps of the Height
//! integration, inside its limits. Once it was quiet for a while they slowly go back to the height from before.
//! It only ever changes the height, and never moves a device.

use nyamote_protocol::rules::JACKAL_HEIGHTS;

use super::{button, next_jackal, Cause, Did, Ramp, Send, Step, Way, SETTLE, VRCHAT};
use crate::engine::{Action, Engine};

/// Two triggers are at least this far apart, in ms.
const GAP: i64 = 5_000;
/// One finish is often noticed in more than one way.
const CAME_GAP: i64 = 60_000;
const PULSE_GAP: i64 = 60_000;
/// The pulse has to fall this much below the line before it counts again.
const PULSE_BACK: u16 = 10;
/// So many headpats count once.
const PATS: u32 = 10;
/// Away from where we put it for this long: the wearer changed it, and that is their height now.
const THEIRS: i64 = 3_000;
const NEAR: f32 = 0.05;
/// Jackal goes back size by size, no faster than this.
const LEAST: i64 = 1_000;
const MOST_STEPS: usize = 200;

/// What makes the wearer grow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::engine) enum Grew {
    Came,
    Ate,
    Pats,
    Pulse,
    Worship,
    Stomp,
}

/// How tall they were, and by which of Jackal's sizes. That is none when its buttons made it.
#[derive(Debug, Clone, PartialEq)]
struct Base {
    height: f32,
    preset: Option<u8>,
}

#[derive(Debug, Default)]
pub(super) struct Grow {
    /// From before the first trigger.
    base: Option<Base>,
    /// Where we put it since. `None`: it stopped on the way, so wherever that was counts.
    made: Option<f32>,
    /// When the last trigger was, and whether a stream did it.
    last: i64,
    stream: bool,
    /// On the way back. With Jackal: when the next size comes, and the time between two.
    back: bool,
    next: i64,
    every: i64,
    /// Since when it is somewhere else, and since when it is quiet.
    off: Option<i64>,
    came: Option<i64>,
    pats: u32,
    raced: bool,
    raced_at: Option<i64>,
}

impl Grow {
    /// Another height is theirs now: they picked it, or it is another avatar.
    pub fn forget(&mut self) {
        (self.base, self.made, self.back, self.off) = (None, None, false, None);
    }

    /// Something stopped it on the way.
    pub fn cut(&mut self) {
        (self.made, self.back) = (None, false);
    }

    pub fn going_back(&self) -> bool {
        self.back
    }
}

impl Engine {
    pub(in crate::engine) fn grow_patted(&mut self, n: u32) {
        self.size.grow.pats = self.size.grow.pats.saturating_add(n);
    }

    /// Something happened that may make them grow.
    pub(in crate::engine) fn grow_for(&mut self, out: &mut Vec<Action>, what: Grew) {
        let k = &self.integ.settings.adult.kink;
        if !k.is(|k| k.grow.on) || self.body_quiet() {
            return;
        }
        let (c, clock) = (k.grow.clone(), self.size.clock);
        let g = &mut self.size.grow;
        let since = |t: Option<i64>, gap| t.is_some_and(|t| clock - t < gap);
        let (steps, why) = match what {
            Grew::Came => {
                if since(g.came, CAME_GAP) {
                    return;
                }
                g.came = Some(clock);
                (c.came, "you came")
            }
            Grew::Ate => (c.eat, "you ate someone"),
            Grew::Pats => (c.pats, "you got headpats"),
            Grew::Pulse => (c.pulse, "your heart races"),
            Grew::Worship => (c.worship, "you are worshipped"),
            Grew::Stomp => (c.stomp, "you stomped someone"),
        };
        if steps == 0 || (g.base.is_some() && !g.back && clock - g.last < GAP) {
            return;
        }
        let cause = if what == Grew::Pats { Cause::Others } else { Cause::Own };
        if self.grow_by(out, steps, Way::Bigger, cause) {
            self.kink_news(out, 60, "Growing", format!("You grow because {why}."));
        }
    }

    /// So many steps bigger or smaller, and later back. False: it can't go further that way, or not at all.
    pub(in crate::engine) fn grow_by(&mut self, out: &mut Vec<Action>, steps: u8, way: Way, cause: Cause) -> bool {
        let Some(now) = self.tall().filter(|_| self.integ.settings.height.enabled) else { return false };
        if std::mem::take(&mut self.size.grow.back) {
            // From where it is, not from where it was going.
            self.size.ramp = None;
        }
        let preset = u8::try_from(self.jackal_preset()).ok().filter(|_| self.jackal().is_some() && !self.size.jackal.fine);
        self.size.cause = cause;
        let (mut moved, sent) = (0, out.len());
        for _ in 0..steps.min(20) {
            if self.resize(way, true, out) != Did::Moved {
                break;
            }
            moved += 1;
        }
        super::one_height(out, sent);
        if moved == 0 {
            return false;
        }
        let made = self.size_heading();
        let z = &mut self.size;
        z.grow.base.get_or_insert(Base { height: now, preset });
        (z.grow.made, z.grow.off, z.grow.last, z.grow.stream) = (made, None, z.clock, matches!(cause, Cause::Stream { .. }));
        z.steps += u32::from(way == Way::Bigger) * moved;
        true
    }

    /// Where it is going, or is.
    fn size_heading(&self) -> Option<f32> {
        let z = &self.size;
        let goal = z.jackal.goal.as_ref().filter(|g| z.clock < g.until).map(|g| g.to);
        z.ramp.as_ref().map(|r| r.to).or(goal).or_else(|| self.tall())
    }

    pub(super) fn grow_tick(&mut self, out: &mut Vec<Action>) {
        let h = &self.integ.settings.height;
        if !h.enabled {
            return self.size.grow.forget();
        }
        let (on, after, over) = (h.back, i64::from(h.back_after.clamp(1, 600)) * 60_000, i64::from(h.back_over.clamp(1, 60)) * 60_000);
        self.grow_pulse(out);
        if self.size.grow.pats >= PATS {
            self.size.grow.pats = 0;
            self.grow_for(out, Grew::Pats);
        }
        let clock = self.size.clock;
        let Some(base) = self.size.grow.base.clone() else { return };
        let busy = self.size.ramp.is_some() || !self.size.jackal.queue.is_empty() || self.size.jackal.goal.as_ref().is_some_and(|g| clock < g.until) || self.size.sent.is_some_and(|s| clock - s.1 < SETTLE);
        let Some(tall) = self.tall() else { return };
        if !busy {
            let g = &mut self.size.grow;
            let made = *g.made.get_or_insert(tall);
            if (tall / made - 1.0).abs() > NEAR {
                if clock - *g.off.get_or_insert(clock) >= THEIRS {
                    self.size.grow.forget();
                }
                return;
            }
            g.off = None;
        }
        if self.size.grow.back {
            if self.jackal().is_some() {
                if clock >= self.size.grow.next && self.size.jackal.queue.is_empty() {
                    self.grow_jackal_back(out, &base);
                }
            } else if self.size.ramp.is_none() {
                self.size.grow.forget();
            }
            return;
        }
        if self.size.grow.stream && self.show.live.running {
            self.size.grow.last = clock;
        }
        if !on || busy || clock - self.size.grow.last < after || self.body_quiet() {
            return;
        }
        self.size.grow.back = true;
        if self.jackal().is_some() {
            let n = self.grow_steps_back(tall, &base) as i64;
            self.size.grow.every = (over / n.max(1)).max(LEAST);
            self.size.grow.next = clock;
            return;
        }
        let h = &self.integ.settings.height;
        let to = base.height.clamp(h.min.min(h.max), h.max).clamp(VRCHAT.0, VRCHAT.1);
        // Limits that changed since must not turn the way back round.
        let way = if base.height < tall { Way::Smaller } else { Way::Bigger };
        if (way == Way::Smaller) != (to < tall) || (to / tall - 1.0).abs() < 0.001 {
            return self.size.grow.forget();
        }
        let from = tall.clamp(VRCHAT.0, VRCHAT.1);
        self.size.ramp = Some(Ramp { from, to, cur: from, way, start: clock, ms: over, sent_at: clock, mine: true, pulses: 0, pulse: 0 });
        self.size.grow.made = Some(to);
    }

    /// The heart gets over the wearer's line.
    fn grow_pulse(&mut self, out: &mut Vec<Action>) {
        let line = self.integ.settings.adult.kink.grow.pulse_at.clamp(80, 200);
        let bpm = self.status.integrations.heart_rate;
        let (g, clock) = (&mut self.size.grow, self.size.clock);
        match bpm {
            Some(b) if b >= line && !g.raced => {
                g.raced = true;
                if g.raced_at.is_none_or(|t| clock - t >= PULSE_GAP) {
                    g.raced_at = Some(clock);
                    self.grow_for(out, Grew::Pulse);
                }
            }
            Some(b) if b + PULSE_BACK < line => g.raced = false,
            _ => {}
        }
    }

    /// Jackal's next size on the way back. `None`: only the last one is left.
    fn grow_step_back(&self, from: f32, base: &Base) -> Option<Step> {
        let way = if base.height < from { Way::Smaller } else { Way::Bigger };
        let past = |h: f32| if way == Way::Smaller { h < base.height * 1.01 } else { h > base.height * 0.99 };
        let step = match button(self.jackal_by(), way) {
            Some((code, makes)) => Step::Fine(code, makes(from)),
            None => {
                let i = next_jackal(from, way, &self.integ.settings.height, self.jackal_preset())?;
                Step::Preset(i, JACKAL_HEIGHTS[usize::from(i) - 1])
            }
        };
        (step.to().is_finite() && !past(step.to())).then_some(step)
    }

    fn grow_steps_back(&self, mut from: f32, base: &Base) -> usize {
        let mut n = 1;
        while let Some(s) = self.grow_step_back(from, base).filter(|_| n < MOST_STEPS) {
            (from, n) = (s.to(), n + 1);
        }
        n
    }

    fn grow_jackal_back(&mut self, out: &mut Vec<Action>, base: &Base) {
        let Some(tall) = self.size_heading() else { return };
        let way = if base.height < tall { Way::Smaller } else { Way::Bigger };
        self.size.grow.next = self.size.clock + self.size.grow.every;
        if let Some(step) = self.grow_step_back(tall, base) {
            self.jackal_go(step, way, true, out);
            self.size.grow.made = Some(step.to());
            return;
        }
        if let Some(last) = self.grow_last(base, tall, way) {
            self.jackal_go(last, way, true, out);
        }
        self.size.grow.forget();
    }

    /// The end of the way back: the size they had, or with the buttons one more press if that comes closer.
    fn grow_last(&self, base: &Base, tall: f32, way: Way) -> Option<Step> {
        // One that is set already does nothing, so then only the buttons get there.
        if let Some(p) = base.preset.filter(|p| usize::from(*p) != self.jackal_preset()) {
            return Some(Step::Preset(p, base.height));
        }
        let (code, makes) = button(self.jackal_by(), way)?;
        let to = makes(tall);
        ((to - base.height).abs() < (tall - base.height).abs()).then_some(Step::Fine(code, to))
    }

    /// How tall they are, for the stats.
    pub(super) fn size_count(&mut self, ms: i64) {
        let steps = std::mem::take(&mut self.size.steps);
        if !self.sizes_count() {
            return;
        }
        if let Some(m) = self.tall() {
            self.kink.book.size.tall(m, ms);
        }
        self.kink.book.size.grown = self.kink.book.size.grown.saturating_add(steps);
    }

    /// The bridge closes: nobody would bring them back.
    pub(super) fn grow_end(&mut self, out: &mut Vec<Action>) {
        let back = self.integ.settings.height.back;
        let base = self.size.grow.base.take().filter(|_| back);
        self.size.grow.forget();
        let Some(base) = base else { return };
        if self.jackal().is_none() {
            let h = &self.integ.settings.height;
            let to = base.height.clamp(h.min.min(h.max), h.max).clamp(VRCHAT.0, VRCHAT.1);
            out.push(Action::Osc(super::OscOut::Height(to)));
        } else if let Some(p) = base.preset.filter(|p| usize::from(*p) != self.jackal_preset()) {
            self.jackal_send(Send::Preset(p), out);
        }
    }
}

#[cfg(test)]
mod tests {
    use nyamote_protocol::rules::{HEIGHT_PARAM, JACKAL_SCALE};
    use nyamote_protocol::Value;

    use super::super::tests::{rig, run, say, told, with_jackal};
    use super::*;
    use crate::engine::OscOut;
    use crate::integrations::JackalStep;
    use crate::kink::GrowCfg;

    const MIN: i64 = 60_000;

    fn kinky(e: &mut Engine, f: impl FnOnce(&mut GrowCfg)) {
        let mut s = e.integrations().clone();
        s.adult.kink.enabled = true;
        s.adult.kink.grow.on = true;
        f(&mut s.adult.kink.grow);
        e.set_integrations(s);
    }

    /// VRChat says it.
    fn is(e: &mut Engine, m: f32) {
        e.on_param(HEIGHT_PARAM, Value::Float(m));
    }

    fn grow(e: &mut Engine, what: Grew) -> Vec<f32> {
        let mut out = Vec::new();
        e.grow_for(&mut out, what);
        let eye: Vec<f32> = out.into_iter().filter_map(|a| if let Action::Osc(OscOut::Height(h)) = a { Some(h) } else { None }).collect();
        if let Some(h) = eye.last() {
            is(e, *h);
        }
        eye
    }

    /// Time goes by, and VRChat does what it is told.
    fn live(e: &mut Engine, ms: i64) -> Vec<f32> {
        let mut all = Vec::new();
        for _ in 0..ms / 500 {
            let eye = run(e, 500).0;
            if let Some(h) = eye.last() {
                is(e, *h);
            }
            all.extend(eye);
        }
        all
    }

    fn tall(e: &Engine) -> f32 {
        (e.tall().unwrap() * 100.0).round() / 100.0
    }

    #[test]
    fn it_grows_and_slowly_goes_back() {
        let mut e = rig(|h| (h.step, h.max) = (10, 5.0));
        is(&mut e, 2.0);
        assert!(grow(&mut e, Grew::Came).is_empty(), "off at first");
        kinky(&mut e, |g| (g.came, g.eat, g.stomp) = (2, 1, 0));
        let two = grow(&mut e, Grew::Came);
        assert!(two.len() == 1 && (two[0] - 2.42).abs() < 0.001, "two steps, one message: {two:?}");
        assert_eq!(tall(&e), 2.42);
        assert!(grow(&mut e, Grew::Ate).is_empty(), "not so soon");
        live(&mut e, 6_000);
        assert!(grow(&mut e, Grew::Came).is_empty(), "the same finish");
        assert!(grow(&mut e, Grew::Stomp).is_empty(), "no steps picked");
        assert_eq!(grow(&mut e, Grew::Ate).len(), 1);
        assert_eq!(tall(&e), 2.66);
        assert!(live(&mut e, 9 * MIN).is_empty(), "it stays for ten minutes");
        let back = live(&mut e, 4 * MIN);
        assert!(back.len() > 20 && back.windows(2).all(|w| w[1] <= w[0]), "{back:?}");
        assert!(tall(&e) > 2.0 && tall(&e) < 2.5);
        // Something new on the way: from where it is, and the first height still counts.
        let half = tall(&e);
        assert_eq!(grow(&mut e, Grew::Ate).len(), 1);
        assert!((tall(&e) / half - 1.1).abs() < 0.01);
        live(&mut e, 16 * MIN);
        assert_eq!(tall(&e), 2.0);
        assert!(live(&mut e, 20 * MIN).is_empty());
        assert_eq!(e.kink.book.size.grown, 4);
        assert!(e.kink.book.size.tallest > 2.6 && e.kink.book.size.smallest == 2.0);
    }

    #[test]
    fn never_past_the_limits_and_not_without_height() {
        let mut e = rig(|h| (h.step, h.max) = (50, 2.5));
        is(&mut e, 2.0);
        kinky(&mut e, |g| g.came = 5);
        assert_eq!(grow(&mut e, Grew::Came), [2.5]);
        live(&mut e, 6_000);
        assert!(grow(&mut e, Grew::Ate).is_empty() && tall(&e) == 2.5);
        let mut s = e.integrations().clone();
        s.height.enabled = false;
        e.set_integrations(s);
        live(&mut e, 6_000);
        assert!(grow(&mut e, Grew::Ate).is_empty());
        assert!(live(&mut e, 30 * MIN).is_empty(), "with Height off nothing moves it");
    }

    #[test]
    fn what_the_wearer_picks_is_their_height() {
        for voice in [true, false] {
            let mut e = rig(|_| ());
            is(&mut e, 2.0);
            kinky(&mut e, |_| ());
            grow(&mut e, Grew::Came);
            live(&mut e, 5_000);
            if voice {
                say(&mut e, Way::Bigger, true);
                is(&mut e, 2.42);
            } else {
                // In VRChat's own menu.
                is(&mut e, 3.0);
            }
            assert!(live(&mut e, 30 * MIN).is_empty(), "voice: {voice}");
        }
    }

    #[test]
    fn nothing_in_safety_mode_and_on_with_it_after() {
        let mut e = rig(|h| h.back_after = 1);
        is(&mut e, 2.0);
        kinky(&mut e, |_| ());
        e.set_safe_mode(true);
        assert!(grow(&mut e, Grew::Came).is_empty());
        e.set_safe_mode(false);
        assert_eq!(grow(&mut e, Grew::Came).len(), 1);
        live(&mut e, 3 * MIN);
        let half = tall(&e);
        assert!(half < 2.19 && half > 2.0);
        e.set_safe_mode(true);
        assert!(live(&mut e, 10 * MIN).is_empty());
        assert_eq!(tall(&e), half);
        e.set_safe_mode(false);
        live(&mut e, 6 * MIN);
        assert_eq!(tall(&e), 2.0);
    }

    #[test]
    fn it_can_stay_and_the_bridge_closing_brings_it_back() {
        let mut e = rig(|h| h.back = false);
        is(&mut e, 2.0);
        kinky(&mut e, |_| ());
        grow(&mut e, Grew::Came);
        assert!(live(&mut e, 30 * MIN).is_empty());
        let end = |e: &mut Engine| {
            let mut out = Vec::new();
            e.size_end(&mut out);
            out
        };
        assert_eq!(end(&mut e), []);
        let mut e = rig(|_| ());
        is(&mut e, 2.0);
        kinky(&mut e, |_| ());
        grow(&mut e, Grew::Came);
        assert_eq!(end(&mut e), [Action::Osc(OscOut::Height(2.0))]);
        assert_eq!(end(&mut e), []);
    }

    #[test]
    fn the_pulse_and_headpats() {
        let mut e = rig(|h| h.max = 50.0);
        is(&mut e, 2.0);
        kinky(&mut e, |g| (g.pulse, g.pats) = (1, 1));
        e.status.integrations.heart_rate = Some(140);
        assert_eq!(live(&mut e, 2 * MIN).len(), 1, "once, not all the time");
        e.status.integrations.heart_rate = Some(125);
        live(&mut e, 1_000);
        e.status.integrations.heart_rate = Some(131);
        assert!(live(&mut e, 2_000).is_empty(), "it never really calmed down");
        e.status.integrations.heart_rate = Some(90);
        e.kink_patted(9);
        assert!(live(&mut e, 2_000).is_empty());
        e.kink_patted(1);
        assert_eq!(live(&mut e, 2_000).len(), 1);
    }

    #[test]
    fn jackal_goes_back_size_by_size() {
        let mut e = with_jackal(|h| (h.max, h.back_after, h.back_over) = (100.0, 1, 1));
        is(&mut e, 1.5);
        kinky(&mut e, |g| g.came = 3);
        let mut out = Vec::new();
        e.grow_for(&mut out, Grew::Came);
        assert_eq!(e.tall(), Some(JACKAL_HEIGHTS[10]));
        assert!(run(&mut e, 50_000).1.is_empty());
        assert_eq!(run(&mut e, 90_000).1, told(&[("Scale", 10), ("Scale", 9), ("Scale", 0)]), "the last is the avatar's own size");
        assert!(run(&mut e, 200_000).1.is_empty());
    }

    #[test]
    fn jackals_buttons_go_back_as_often_as_they_went() {
        let mut e = with_jackal(|h| (h.max, h.back_after, h.back_over, h.jackal_by) = (100.0, 1, 1, JackalStep::M1));
        e.on_param(JACKAL_SCALE, Value::Int(9));
        run(&mut e, 5_000);
        assert_eq!(e.tall(), Some(2.0));
        kinky(&mut e, |g| g.came = 3);
        let mut out = Vec::new();
        e.grow_for(&mut out, Grew::Came);
        run(&mut e, 3_000);
        is(&mut e, 5.0);
        let mut presses = 0;
        for _ in 0..200 {
            for (name, n) in run(&mut e, 1_000).1 {
                if n == 0 {
                    continue;
                }
                presses += 1;
                assert_eq!(name, "FineTune");
                is(&mut e, 5.0 - presses as f32);
            }
        }
        assert_eq!(presses, 3);
        assert!((e.tall().unwrap() - 2.0).abs() < 0.1, "{:?}", e.tall());
    }
}
