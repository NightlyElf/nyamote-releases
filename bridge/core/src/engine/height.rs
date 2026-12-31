//! The Height integration: the avatar goes a step bigger or smaller when the wearer says so or presses a
//! button, and when someone close to them says so if they allowed that. At once, or slowly over a time.
//!
//! With VRChat's scaling the bridge does the growing itself, a little at a time. On an avatar with the Jackal
//! Scaling System, Jackal's own program does it, and only gets told where to and how fast.

use std::collections::VecDeque;

use nyamote_protocol::rules::{JACKAL_HEIGHTS, JACKAL_SCALE};
use nyamote_protocol::{ParamInfo, ParamKind, Value};
use serde::Serialize;

use super::{Action, Engine, OscOut};
use crate::integrations::{HeightSettings, JackalStep, StepBy};
use crate::speech::size::{Want, Way};
use crate::speech::State;

mod grow;
mod spurt;
mod stages;
pub(super) use grow::Grew;
pub(super) use spurt::Cause;

/// VRChat takes a moment to tell the new height, in ms; until then the next step starts from what was sent.
const SETTLE: i64 = 2_000;
/// Heights VRChat takes, in metres.
const VRCHAT: (f32, f32) = (0.1, 100.0);
/// While it grows slowly, VRChat gets a new height this often, and only for a change one could see.
const RAMP_EVERY: i64 = 100;
const RAMP_LEAST: f32 = 0.0005;
/// The longest slow growth, in seconds.
const RAMP_MOST: u16 = 3600;
/// Jackal's program must see a value before the next one, in ms.
const HOLD: i64 = 300;
/// Values that may wait for that.
const QUEUE: usize = 8;

/// How fast Jackal grows, from 0 (at once) to 9.
const JACKAL_SPEED: &str = "JackalOSCScaleSpeed";
/// Seconds of each of them.
const JACKAL_SECS: [u16; 10] = [0, 3, 5, 10, 30, 60, 120, 180, 300, 600];
/// The slowest growth that someone else can start, since it can't be stopped on the way: 10 seconds.
const JACKAL_OTHERS: u8 = 3;
/// Buttons that change the height by an amount. Held down for a moment, then 0 again.
const JACKAL_FINE: &str = "JackalOSCFineTune";

/// What came of a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Did {
    Moved,
    /// Already as big or small as the wearer allows.
    Limit,
    /// VRChat hasn't told the height yet.
    NoHeight,
    /// Jackal still works on the ones before.
    Busy,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Said {
    /// Unix seconds.
    pub at: i64,
    pub way: Way,
    /// The wearer said it; else someone near them.
    pub mine: bool,
    pub loud: u8,
    pub did: Did,
}

/// Why nobody else is listened to although the wearer turned it on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Paused {
    Safety,
    PanelLock,
}

/// The Height integration as the window shows it.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct HeightLive {
    pub meters: Option<f32>,
    /// The wearer's limits.
    pub min: f32,
    pub max: f32,
    /// Where it is growing or shrinking to, while that takes time.
    pub goal: Option<f32>,
    /// What one step more would make it. None: at the limit, or not known.
    pub up: Option<f32>,
    pub down: Option<f32>,
    /// The avatar has the Jackal Scaling System, so that one is used.
    pub jackal: bool,
    /// It has Jackal's speeds, and its buttons for an amount. Older ones may not.
    pub jackal_speed: bool,
    pub jackal_fine: bool,
    pub paused: Option<Paused>,
    pub state: State,
    pub last: Option<Said>,
}

/// Slow growth with VRChat's scaling.
#[derive(Debug, Clone, PartialEq)]
struct Ramp {
    from: f32,
    to: f32,
    /// What VRChat was sent last.
    cur: f32,
    way: Way,
    start: i64,
    ms: i64,
    sent_at: i64,
    /// The wearer started it.
    mine: bool,
    /// It goes in so many pulses, and is in this one.
    pulses: u8,
    pulse: u8,
}

/// A value for Jackal's program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Send {
    Speed(u8),
    Preset(u8),
    Fine(u8),
}

/// Where Jackal is taking the avatar.
#[derive(Debug, Clone, PartialEq)]
struct Goal {
    to: f32,
    way: Way,
    /// Jackal has a speed above 0.
    slow: bool,
    until: i64,
}

/// The wearer's own speed, to be put back once a faster growth is over.
#[derive(Debug, Clone, PartialEq)]
struct Restore {
    avatar: String,
    to: u8,
    /// What we set. Something else by then is the wearer's doing.
    set: u8,
    at: i64,
}

#[derive(Debug, Default)]
struct Jackal {
    /// The preset seen last, and when it or the height by a button changed.
    preset: usize,
    at: i64,
    slow: bool,
    /// A button changed the height since, so the preset doesn't tell it any more.
    fine: bool,
    goal: Option<Goal>,
    queue: VecDeque<Send>,
    wait: i64,
    /// A button is held down.
    held: bool,
}

#[derive(Debug, Default)]
pub(super) struct Size {
    /// The eye height VRChat told last, and when.
    meters: Option<f32>,
    meters_at: i64,
    sent: Option<(f32, i64)>,
    ramp: Option<Ramp>,
    jackal: Jackal,
    restore: Option<Restore>,
    /// Whom the listener was told to listen to.
    want: Option<Want>,
    /// Milliseconds the bridge ran, whatever happens to the PC's clock, and that clock at the last tick.
    clock: i64,
    wall: i64,
    grow: grow::Grow,
    stages: stages::Stages,
    /// Who made them grow last, and until when that is heard.
    cause: Cause,
    sound: Option<i64>,
    /// Steps grown by themselves that the stats don't have yet.
    steps: u32,
}

impl Size {
    pub fn reported(&mut self, meters: f32) {
        if !meters.is_finite() || meters <= 0.0 {
            return;
        }
        (self.meters, self.meters_at) = (Some(meters), self.clock);
        // VRChat repeats what it was sent a moment ago. Anything else is the wearer, with VRChat's own menu.
        if let Some(r) = self.ramp.as_ref().filter(|r| self.clock - r.start > SETTLE) {
            let (lo, hi) = (r.from.min(r.cur) * 0.97, r.from.max(r.cur) * 1.03);
            if !(lo..=hi).contains(&meters) {
                (self.ramp, self.sent) = (None, None);
            }
        }
    }

    /// Another avatar has its own height.
    pub fn forget(&mut self) {
        (self.meters, self.sent, self.ramp) = (None, None, None);
        self.jackal = Jackal { at: self.clock, ..Jackal::default() };
        self.grow.forget();
        self.stages.forget();
        self.sound = None;
    }

    /// Without Jackal.
    fn now(&self) -> Option<f32> {
        let sent = self.sent.filter(|(_, t)| self.clock - t < SETTLE).map(|s| s.0);
        self.ramp.as_ref().map(|r| r.cur).or(sent).or(self.meters)
    }
}

/// The next height, if there is one inside the wearer's limits. It never jumps back into them the wrong way.
fn next(cur: f32, way: Way, s: &HeightSettings) -> Option<f32> {
    let (by, add) = match s.by {
        StepBy::Percent => (1.0 + f32::from(s.step.clamp(1, 100)) / 100.0, 0.0),
        StepBy::Cm | StepBy::M => (1.0, if s.add.is_finite() { s.add.clamp(0.01, 100.0) } else { 0.1 }),
    };
    let to = match way {
        Way::Bigger => (cur * by + add).max(VRCHAT.0).min(s.max).min(VRCHAT.1),
        Way::Smaller => (cur / by - add).max(s.min).clamp(VRCHAT.0, VRCHAT.1),
    };
    let moves = match way {
        Way::Bigger => to > cur * 1.001,
        Way::Smaller => to < cur * 0.999,
    };
    (moves && (VRCHAT.0..=VRCHAT.1).contains(&to)).then_some(to)
}

/// VRChat hears one height at a time: the last one.
pub(super) fn one_height(out: &mut Vec<Action>, from: usize) {
    let is = |a: &Action| matches!(a, Action::Osc(OscOut::Height(_)));
    let mut more = out[from..].iter().filter(|a| is(a)).count();
    let mut i = 0;
    out.retain(|a| {
        i += 1;
        if i <= from || !is(a) {
            return true;
        }
        more -= 1;
        more == 0
    });
}

/// Jackal's next size preset that way. Not `worn`: a preset that is set already does nothing.
fn next_jackal(cur: f32, way: Way, s: &HeightSettings, worn: usize) -> Option<u8> {
    let ok = |i: usize, h: f32| h >= s.min - 1e-4 && h <= s.max + 1e-4 && i + 1 != worn;
    let all = || JACKAL_HEIGHTS.iter().copied().enumerate();
    let i = match way {
        Way::Bigger => all().find(|(i, h)| *h > cur * 1.01 && ok(*i, *h)),
        Way::Smaller => all().rev().find(|(i, h)| *h < cur * 0.99 && ok(*i, *h)),
    }?;
    Some(i.0 as u8 + 1)
}

/// The button of Jackal for that amount, and what it makes of a height.
fn button(by: JackalStep, way: Way) -> Option<(u8, impl Fn(f32) -> f32)> {
    let n = JackalStep::ALL.iter().position(|b| *b == by)? as u8;
    let (add, times) = match by {
        JackalStep::Next => return None,
        JackalStep::Double => (0.0, 2.0),
        JackalStep::Cm1 => (0.01, 1.0),
        JackalStep::Cm5 => (0.05, 1.0),
        JackalStep::Cm25 => (0.25, 1.0),
        JackalStep::M1 => (1.0, 1.0),
        JackalStep::M5 => (5.0, 1.0),
        JackalStep::M25 => (25.0, 1.0),
    };
    // 1 and 2 are x2 and /2, 3 to 8 make it bigger, 9 to 14 smaller.
    let code = match (way, n) {
        (Way::Bigger, 1) => 1,
        (Way::Smaller, 1) => 2,
        (Way::Bigger, n) => n + 1,
        (Way::Smaller, n) => n + 7,
    };
    Some((code, move |h: f32| if way == Way::Bigger { h * times + add } else { h / times - add }))
}

/// A step, before anything is sent.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    Eye(f32),
    Preset(u8, f32),
    Fine(u8, f32),
}

impl Step {
    fn to(self) -> f32 {
        match self {
            Step::Eye(h) | Step::Preset(_, h) | Step::Fine(_, h) => h,
        }
    }
}

/// For the window, so it isn't redrawn for a hair.
fn round(m: f32) -> f32 {
    let by = if m < 1.0 { 1000.0 } else { 100.0 };
    (m * by).round() / by
}

impl Engine {
    /// How tall the avatar is now, in metres, whatever scaled it. None: VRChat hasn't told yet.
    pub(super) fn tall(&self) -> Option<f32> {
        let (z, j) = (&self.size, &self.size.jackal);
        let worn = self.jackal_preset();
        let told = worn.checked_sub(1).and_then(|i| JACKAL_HEIGHTS.get(i)).copied();
        if worn != j.preset {
            // It changed this moment.
            return told.or_else(|| z.now());
        }
        if let Some(g) = j.goal.as_ref().filter(|g| !g.slow && z.clock < g.until) {
            return Some(g.to);
        }
        let Some(told) = told.filter(|_| !j.fine) else { return z.now() };
        // Jackal's size, until VRChat tells something newer: on the way there, or set in VRChat's own menu.
        let since = z.clock - j.at;
        let newer = z.meters_at > j.at + if j.slow { 0 } else { SETTLE };
        z.meters.filter(|_| newer || (j.slow && since < SETTLE)).or(Some(told))
    }

    /// Why others are not listened to now.
    fn size_paused(&self) -> Option<Paused> {
        if self.safe_mode || self.safety != 0 || self.preg.more.vrc_safe {
            Some(Paused::Safety)
        } else if self.panel_lock {
            Some(Paused::PanelLock)
        } else {
            None
        }
    }

    /// The height listens at all: speech recognition is on, and used for it.
    fn size_voice(&self) -> bool {
        let s = &self.integ.settings;
        s.speech.enabled && s.height.enabled && s.height.voice
    }

    fn others_heard(&self) -> bool {
        self.integ.settings.height.others && self.size_voice() && self.size_paused().is_none()
    }

    /// Called every ~50 ms: slow growth goes on, and the listener hears whom to listen to. A pause closes VRChat's sound.
    pub(super) fn size_watch(&mut self, out: &mut Vec<Action>, now: i64) {
        let z = &mut self.size;
        // A PC that slept, or a clock that was set, moves nothing.
        let ms = (now - z.wall).clamp(0, 1000);
        z.clock += ms;
        z.wall = now;
        self.size_grow(out);
        self.jackal_tick(out);
        self.grow_tick(out);
        self.spurt_tick(out);
        self.stages_tick(out);
        self.size_count(ms);

        let s = &self.integ.settings;
        let (mine, others) = (self.size_voice() && s.height.mic, self.others_heard());
        let words = self.kink_phrases();
        let some = mine || others || words.iter().any(|w| !w.is_empty());
        let want = some.then(|| Want { lang: s.speech.lang, second: s.speech.second(), mine, others, loud: s.height.loud.min(100), ways_too: self.taught_ways(), words_too: self.taught_words(&words), words });
        if self.size.want != want {
            self.size.want = want.clone();
            out.push(Action::SizeVoice(want));
        }
    }

    pub(super) fn on_size_said(&mut self, way: Way, mine: bool, loud: u8, out: &mut Vec<Action>) {
        // It may have been turned off while the word was on its way.
        if !(if mine { self.size_voice() && self.integ.settings.height.mic } else { self.others_heard() }) {
            return;
        }
        self.size.cause = if mine { Cause::Own } else { Cause::Others };
        let did = self.resize(way, mine, out);
        if did == Did::Moved {
            self.size.grow.forget();
        }
        let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        self.status.integrations.height.last = Some(Said { at, way, mine, loud, did });
    }

    /// The window's Bigger and Smaller buttons.
    pub fn size_pressed(&mut self, way: Way) -> Vec<Action> {
        let mut out = Vec::new();
        if self.integ.settings.height.enabled {
            self.size.grow.forget();
            self.size.cause = Cause::Own;
            self.resize(way, true, &mut out);
        }
        out
    }

    /// The Jackal Scaling System on this avatar, if there is one. Its OSC program does the scaling.
    fn jackal(&self) -> Option<&ParamInfo> {
        self.avatar.as_ref()?.params.get(JACKAL_SCALE).filter(|p| p.access.writable())
    }

    /// One of its other parameters.
    fn jackal_has(&self, name: &str) -> bool {
        self.jackal().is_some() && self.avatar.as_ref().and_then(|a| a.params.get(name)).is_some_and(|p| p.access.writable() && p.kind != ParamKind::Bool)
    }

    fn jackal_value(&self, name: &str) -> u8 {
        self.avatar.as_ref().and_then(|a| a.values.get(name)).map_or(0, |v| v.as_f32().clamp(0.0, 255.0) as u8)
    }

    /// 0 is the avatar's own size, which only VRChat knows.
    fn jackal_preset(&self) -> usize {
        usize::from(self.jackal_value(JACKAL_SCALE))
    }

    /// Jackal's buttons can do what the wearer picked. If not, it goes to the next size.
    fn jackal_by(&self) -> JackalStep {
        if self.jackal_has(JACKAL_FINE) { self.integ.settings.height.jackal_by } else { JackalStep::Next }
    }

    /// What one step that way would do now. The limits hold for where it ends, before anything is sent.
    fn step(&self, way: Way) -> Result<Step, Did> {
        let s = &self.integ.settings.height;
        let now = self.tall().ok_or(Did::NoHeight)?;
        if self.jackal().is_none() {
            // More of the same goes on from where it was going, the other way from where it is.
            let from = self.size.ramp.as_ref().filter(|r| r.way == way).map_or(now, |r| r.to);
            return next(from, way, s).map(Step::Eye).ok_or(Did::Limit);
        }
        let goal = self.size.jackal.goal.as_ref().filter(|g| self.size.clock < g.until);
        let from = goal.filter(|g| g.way == way).map_or(now, |g| g.to);
        let Some((code, makes)) = button(self.jackal_by(), way) else {
            let i = next_jackal(from, way, s, self.jackal_preset()).ok_or(Did::Limit)?;
            return Ok(Step::Preset(i, JACKAL_HEIGHTS[usize::from(i) - 1]));
        };
        // Only Jackal knows whether it goes on from here or from where it was going, so both have to fit.
        let ends = [Some(from), goal.map(|g| g.to)].into_iter().flatten().map(&makes).collect::<Vec<_>>();
        let fits = ends.iter().all(|h| h.is_finite() && if way == Way::Bigger { *h <= s.max * 1.0001 } else { *h >= s.min.max(0.01) * 0.9999 });
        if fits { Ok(Step::Fine(code, ends[0])) } else { Err(Did::Limit) }
    }

    fn resize(&mut self, way: Way, mine: bool, out: &mut Vec<Action>) -> Did {
        let step = match self.step(way) {
            Ok(s) => s,
            Err(did) => return did,
        };
        let ms = self.spurts_take(way, self.integ.settings.height.grow_s.min(RAMP_MOST));
        let pulses = self.spurts(way);
        let clock = self.size.clock;
        let Step::Eye(to) = step else { return self.jackal_go(step, way, mine, out) };
        if let (Some(from), 1..) = (self.tall(), ms) {
            // Something else may have made it taller than VRChat takes from us.
            let from = from.clamp(VRCHAT.0, VRCHAT.1);
            self.size.ramp = Some(Ramp { from, to, cur: from, way, start: clock, ms, sent_at: clock, mine, pulses, pulse: 0 });
        } else {
            self.size.ramp = None;
            self.size.sent = Some((to, clock));
            out.push(Action::Osc(OscOut::Height(to)));
        }
        Did::Moved
    }

    /// The next bit of a slow growth, or its end.
    fn size_grow(&mut self, out: &mut Vec<Action>) {
        let Some(r) = &self.size.ramp else { return };
        let (s, clock) = (&self.integ.settings.height, self.size.clock);
        let stop = !s.enabled || self.avatar.is_none() || self.jackal().is_some() || (!r.mine && !self.others_heard());
        let t = ((clock - r.start) as f32 / r.ms as f32).clamp(0.0, 1.0);
        // Rounding must not carry it past either end.
        let h = if t >= 1.0 { r.to } else { (r.from * (r.to / r.from).powf(spurt::curve(t, r.pulses))).max(r.from.min(r.to)).min(r.from.max(r.to)) };
        let pulse = spurt::pulse(t, r.pulses);
        let over = if r.way == Way::Bigger { h > s.max * 1.0001 } else { h < s.min * 0.9999 };
        let (due, least) = (clock - r.sent_at >= RAMP_EVERY, (h / r.cur - 1.0).abs() >= RAMP_LEAST);
        if stop || over || !h.is_finite() {
            self.size.ramp = None;
            self.size.grow.cut();
            return;
        }
        let new = self.size.ramp.as_mut().is_some_and(|r| std::mem::replace(&mut r.pulse, pulse) < pulse);
        if new {
            self.spurt(out);
        }
        if t >= 1.0 || (due && least) {
            if let Some(r) = &mut self.size.ramp {
                (r.cur, r.sent_at) = (h, clock);
            }
            self.size.sent = Some((h, clock));
            out.push(Action::Osc(OscOut::Height(h)));
            if t >= 1.0 {
                self.size.ramp = None;
            }
        }
    }

    // ---- Jackal ----

    /// The speed the wearer wants: picked here, or else the one in the avatar's menu.
    fn jackal_usual(&self) -> u8 {
        let put_back = self.size.restore.as_ref().filter(|r| self.worn_is(&r.avatar) && self.jackal_value(JACKAL_SPEED) == r.set).map(|r| r.to);
        let own = put_back.unwrap_or_else(|| self.jackal_value(JACKAL_SPEED));
        self.integ.settings.height.jackal_speed.unwrap_or(own).min(9)
    }

    fn worn_is(&self, id: &str) -> bool {
        self.avatar.as_ref().is_some_and(|a| a.id == id)
    }

    fn jackal_go(&mut self, step: Step, way: Way, mine: bool, out: &mut Vec<Action>) -> Did {
        if self.size.jackal.queue.len() >= QUEUE {
            return Did::Busy;
        }
        let Some(avatar) = self.avatar.as_ref().map(|a| a.id.clone()) else { return Did::NoHeight };
        let mut secs = 0;
        if self.jackal_has(JACKAL_SPEED) {
            let usual = self.jackal_usual();
            let speed = if mine { usual } else { usual.min(JACKAL_OTHERS) };
            secs = JACKAL_SECS[usize::from(speed)];
            if speed != self.jackal_value(JACKAL_SPEED) {
                self.size.jackal.queue.push_back(Send::Speed(speed));
            }
            let at = self.size.clock + i64::from(secs) * 1000 + SETTLE;
            self.size.restore = (speed != usual).then_some(Restore { avatar, to: usual, set: speed, at });
        }
        let z = &mut self.size;
        match step {
            Step::Preset(i, _) => z.jackal.queue.push_back(Send::Preset(i)),
            Step::Fine(n, _) => z.jackal.queue.extend([Send::Fine(n), Send::Fine(0)]),
            Step::Eye(_) => {}
        }
        let until = z.clock + z.jackal.queue.len() as i64 * HOLD + i64::from(secs) * 1000 + SETTLE;
        z.jackal.goal = Some(Goal { to: step.to(), way, slow: secs > 0, until });
        self.jackal_queue(out);
        Did::Moved
    }

    /// What waits for Jackal's program, one after the other.
    fn jackal_queue(&mut self, out: &mut Vec<Action>) {
        while self.size.clock >= self.size.jackal.wait {
            let Some(next) = self.size.jackal.queue.pop_front() else { return };
            self.jackal_send(next, out);
            let up = self.size.jackal.goal.as_ref().is_some_and(|g| g.way == Way::Bigger);
            if up && self.spurts(Way::Bigger) > 0 && !self.size.grow.going_back() && matches!(next, Send::Preset(_) | Send::Fine(1..)) {
                self.spurt(out);
            }
            let z = &mut self.size;
            z.jackal.wait = z.clock + if matches!(next, Send::Preset(_)) { 0 } else { HOLD };
        }
    }

    fn jackal_send(&mut self, what: Send, out: &mut Vec<Action>) {
        let (name, n) = match what {
            Send::Speed(n) => (JACKAL_SPEED, n),
            Send::Preset(n) => (JACKAL_SCALE, n),
            Send::Fine(n) => (JACKAL_FINE, n),
        };
        let Some(a) = self.avatar.as_mut() else { return };
        let Some(p) = a.params.get(name).filter(|p| p.access.writable()) else { return };
        let value = Value::Int(i32::from(n)).coerce(p.kind);
        // VRChat's echo is then not a change.
        a.values.insert(name.to_owned(), value);
        // A stage may hold it: growing is the newer choice.
        self.holds.taken(a, name, value);
        out.push(Action::Osc(OscOut::Param { name: name.to_owned(), value }));
        let slow = self.jackal_value(JACKAL_SPEED) > 0;
        let (clock, j) = (self.size.clock, &mut self.size.jackal);
        match what {
            Send::Speed(_) => {}
            Send::Preset(n) => (j.preset, j.at, j.slow, j.fine) = (n.into(), clock, slow, false),
            Send::Fine(0) => j.held = false,
            Send::Fine(_) => (j.held, j.at, j.slow, j.fine) = (true, clock, slow, true),
        }
    }

    fn jackal_tick(&mut self, out: &mut Vec<Action>) {
        let (worn, fine, slow) = (self.jackal_preset(), self.jackal_value(JACKAL_FINE) > 0, self.jackal_value(JACKAL_SPEED) > 0);
        let clock = self.size.clock;
        let j = &mut self.size.jackal;
        if worn != j.preset {
            // Picked in the avatar's menu, or by a viewer.
            (j.preset, j.at, j.slow, j.fine, j.goal) = (worn, clock, slow, false, None);
        }
        if fine && !j.held {
            (j.at, j.slow, j.fine, j.goal) = (clock, slow, true, None);
        }
        self.jackal_queue(out);
        // The wearer's own speed comes back once the growth is over.
        if self.size.restore.as_ref().is_some_and(|r| clock >= r.at) && self.size.jackal.queue.is_empty() {
            self.jackal_restore(out);
        }
    }

    fn jackal_restore(&mut self, out: &mut Vec<Action>) {
        let Some(r) = self.size.restore.clone().filter(|r| self.worn_is(&r.avatar)) else { return };
        if !self.jackal_has(JACKAL_SPEED) {
            // The avatar still loads.
            return;
        }
        self.size.restore = None;
        if self.jackal_value(JACKAL_SPEED) == r.set {
            self.jackal_send(Send::Speed(r.to), out);
        }
    }

    /// Nothing more grows by itself: Safety mode went on, or the wearer turned Height off. What Jackal does
    /// already goes on to its end.
    pub(super) fn size_stop(&mut self, out: &mut Vec<Action>) {
        self.size.ramp = None;
        self.size.grow.cut();
        self.size.jackal.queue.clear();
        if self.size.jackal.held {
            self.jackal_send(Send::Fine(0), out);
        }
    }

    /// VRChat closed: there is nobody to tell.
    pub(super) fn size_gone(&mut self) {
        self.size.forget();
    }

    /// They grow right now.
    pub(super) fn size_grows(&self) -> bool {
        self.size.ramp.as_ref().is_some_and(|r| r.way == Way::Bigger) || self.size.jackal.goal.as_ref().is_some_and(|g| g.slow && self.size.clock < g.until)
    }

    /// Someone set the height itself: slow growth doesn't carry on over it.
    pub(super) fn size_given(&mut self, out: &mut Vec<Action>, to: f32) {
        self.size.ramp = None;
        self.size.grow.forget();
        self.size.sent = Some((to, self.size.clock));
        out.push(Action::Osc(OscOut::Height(to)));
    }

    /// The bridge closes: no button stays down, and the wearer's own speed is back.
    pub fn size_end(&mut self, out: &mut Vec<Action>) {
        self.size_stop(out);
        self.grow_end(out);
        self.size.sound = self.size.sound.map(|_| 0);
        self.spurt_tick(out);
        self.stages_end(out);
        self.jackal_restore(out);
    }

    /// For the test with random input: a button is down, and someone else's slow growth goes on.
    #[cfg(test)]
    pub(super) fn size_held(&self) -> bool {
        self.size.jackal.held
    }

    #[cfg(test)]
    pub(super) fn size_by_others(&self) -> bool {
        self.size.ramp.as_ref().is_some_and(|r| !r.mine)
    }

    pub(super) fn height_view(&self) -> HeightLive {
        if !self.integ.settings.height.enabled {
            return HeightLive::default();
        }
        let z = &self.size;
        let goal = z.ramp.as_ref().map(|r| r.to).or_else(|| z.jackal.goal.as_ref().filter(|g| g.slow && z.clock < g.until).map(|g| g.to));
        let meters = self.tall().map(round);
        let to = |way| self.step(way).ok().map(|s| round(s.to()));
        HeightLive {
            meters,
            min: self.integ.settings.height.min,
            max: self.integ.settings.height.max,
            goal: goal.map(round).filter(|g| Some(*g) != meters),
            up: to(Way::Bigger),
            down: to(Way::Smaller),
            jackal: self.jackal().is_some(),
            jackal_speed: self.jackal_has(JACKAL_SPEED),
            jackal_fine: self.jackal_has(JACKAL_FINE),
            paused: self.size_paused().filter(|_| self.integ.settings.height.others),
            ..self.status.integrations.height.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::super::tests::{desc_with, ready};
    use super::super::Vrc;
    use super::*;
    use crate::integrations::Event;
    use crate::speech::SpeechEvent;
    use nyamote_protocol::rules::{jackal_index, HEIGHT_PARAM};
    use nyamote_protocol::ParamKind;

    pub(super) fn rig(f: impl FnOnce(&mut HeightSettings)) -> Engine {
        let mut e = ready();
        let mut s = e.integrations().clone();
        s.height.enabled = true;
        s.height.voice = true;
        s.speech.enabled = true;
        f(&mut s.height);
        e.set_integrations(s);
        e
    }

    pub(super) fn say(e: &mut Engine, way: Way, mine: bool) -> Vec<OscOut> {
        let out = e.on_integration(Event::Speech(SpeechEvent::Size { way, mine, loud: 60 }), Instant::now());
        out.into_iter().filter_map(|a| if let Action::Osc(o) = a { Some(o) } else { None }).collect()
    }

    fn watch(e: &mut Engine) -> Vec<Option<(bool, bool)>> {
        e.sps_tick(1_790_000_000_000).0.into_iter().filter_map(|a| if let Action::SizeVoice(w) = a { Some(w.map(|w| (w.mine, w.others))) } else { None }).collect()
    }

    #[test]
    fn steps_add_up_and_stop_at_the_limits() {
        let mut e = rig(|h| (h.step, h.max) = (50, 4.0));
        assert!(say(&mut e, Way::Bigger, true).is_empty());
        assert_eq!(e.height_view().last.unwrap().did, Did::NoHeight);
        e.on_param(HEIGHT_PARAM, Value::Float(2.0));
        assert_eq!(say(&mut e, Way::Bigger, true), [OscOut::Height(3.0)]);
        // VRChat has not answered yet: the next one goes on from there.
        assert_eq!(say(&mut e, Way::Bigger, true), [OscOut::Height(4.0)]);
        assert!(say(&mut e, Way::Bigger, true).is_empty());
        assert_eq!(e.height_view().last.unwrap().did, Did::Limit);
        assert_eq!(e.size_pressed(Way::Smaller), [Action::Osc(OscOut::Height(4.0 / 1.5))]);
    }

    #[test]
    fn past_a_limit_it_only_goes_back() {
        let s = HeightSettings { min: 1.0, max: 2.0, ..Default::default() };
        assert_eq!(next(5.0, Way::Bigger, &s), None);
        assert!(next(5.0, Way::Smaller, &s).is_some_and(|h| h < 5.0 && h > 2.0));
        assert_eq!(next(0.5, Way::Smaller, &s), None);
        assert_eq!(next_jackal(5.0, Way::Bigger, &s, 0), None);
        assert_eq!(next(f32::NAN, Way::Bigger, &s), None);
    }

    #[test]
    fn the_last_height_counts() {
        let osc = |h| Action::Osc(OscOut::Height(h));
        let mut out = vec![osc(1.0), osc(2.0), Action::SizeVoice(None), osc(3.0)];
        one_height(&mut out, 1);
        assert_eq!(out, [osc(1.0), Action::SizeVoice(None), osc(3.0)]);
        one_height(&mut out, 3);
        assert_eq!(out.len(), 3);
    }

    #[test]
    fn a_tiny_avatar_grows_to_what_vrchat_takes() {
        let s = HeightSettings { min: 0.01, max: 5.0, step: 10, ..Default::default() };
        assert_eq!(next(0.03, Way::Bigger, &s), Some(0.1));
        assert_eq!(next(0.03, Way::Bigger, &HeightSettings { max: 0.05, ..s }), None);
    }

    #[test]
    fn vrchat_never_gets_more_than_it_takes() {
        for (tall, grow_s) in [(500.0, 0), (500.0, 10), (1e30, 10)] {
            let mut e = rig(|h| (h.step, h.max, h.grow_s) = (50, 5.0, grow_s));
            e.on_param(HEIGHT_PARAM, Value::Float(tall));
            run(&mut e, 100);
            let sent = say(&mut e, Way::Smaller, true).into_iter().filter_map(|o| if let OscOut::Height(h) = o { Some(h) } else { None });
            let all: Vec<f32> = sent.chain(run(&mut e, 12_000).0).collect();
            assert!(!all.is_empty() && all.iter().all(|h| (VRCHAT.0..=VRCHAT.1).contains(h)), "{tall} over {grow_s} s: {all:?}");
        }
    }

    #[test]
    fn jackal_goes_to_its_next_size() {
        let mut e = rig(|_| ());
        assert!(!e.height_view().jackal);
        // Found by itself on the avatar.
        e.on_avatar(desc_with(&[(JACKAL_SCALE, ParamKind::Int), (HEIGHT_PARAM, ParamKind::Float)]));
        e.on_param(HEIGHT_PARAM, Value::Float(1.5));
        let set = |i| [OscOut::Param { name: JACKAL_SCALE.into(), value: Value::Int(i) }];
        assert_eq!(say(&mut e, Way::Bigger, true), set(9), "2 m");
        assert_eq!(say(&mut e, Way::Bigger, true), set(10));
        assert_eq!(say(&mut e, Way::Smaller, true), set(9));
        assert_eq!(say(&mut e, Way::Smaller, true), set(8), "0.8 m");
        assert_eq!(e.tall(), Some(0.8), "Jackal's size, not the eye height VRChat tells");
        assert_eq!(jackal_index(0.8, 0.2, 5.0), Some(8));
    }

    const T0: i64 = 1_790_000_000_000;

    /// Seconds go by. The heights VRChat was told, and what went to Jackal.
    pub(super) fn run(e: &mut Engine, ms: i64) -> (Vec<f32>, Vec<(String, i32)>) {
        let (mut eye, mut jackal) = (Vec::new(), Vec::new());
        for _ in 0..ms / 50 {
            let now = e.size.wall.max(T0) + 50;
            split(e.sps_tick(now).0, &mut eye, &mut jackal);
        }
        (eye, jackal)
    }

    fn split(out: Vec<Action>, eye: &mut Vec<f32>, jackal: &mut Vec<(String, i32)>) {
        for a in out {
            match a {
                Action::Osc(OscOut::Height(h)) => eye.push(h),
                Action::Osc(OscOut::Param { name, value }) if name.starts_with("Jackal") => jackal.push((name.replace("JackalOSC", ""), value.as_f32() as i32)),
                _ => {}
            }
        }
    }

    pub(super) fn with_jackal(f: impl FnOnce(&mut HeightSettings)) -> Engine {
        let mut e = rig(f);
        e.on_avatar(desc_with(&[(JACKAL_SCALE, ParamKind::Int), (JACKAL_SPEED, ParamKind::Int), (JACKAL_FINE, ParamKind::Int), (HEIGHT_PARAM, ParamKind::Float)]));
        run(&mut e, 100);
        e
    }

    pub(super) fn told(list: &[(&str, i32)]) -> Vec<(String, i32)> {
        list.iter().map(|(n, v)| ((*n).to_owned(), *v)).collect()
    }

    /// Say it, and what went to Jackal right away.
    fn jackal_say(e: &mut Engine, way: Way, mine: bool) -> Vec<(String, i32)> {
        let (mut eye, mut jackal) = (Vec::new(), Vec::new());
        split(e.on_integration(Event::Speech(SpeechEvent::Size { way, mine, loud: 60 }), Instant::now()), &mut eye, &mut jackal);
        assert!(eye.is_empty());
        jackal
    }

    fn did(e: &Engine) -> Did {
        e.height_view().last.unwrap().did
    }

    #[test]
    fn a_step_can_be_an_amount() {
        let mut e = rig(|h| (h.by, h.add, h.max) = (StepBy::Cm, 0.25, 2.0));
        e.on_param(HEIGHT_PARAM, Value::Float(1.6));
        let v = e.height_view();
        assert_eq!((v.meters, v.up, v.down, v.goal), (Some(1.6), Some(1.85), Some(1.35), None));
        assert_eq!(say(&mut e, Way::Bigger, true), [OscOut::Height(1.85)]);
        assert_eq!(e.height_view().up, Some(2.0), "cut at the limit");
        assert_eq!(say(&mut e, Way::Bigger, true), [OscOut::Height(2.0)]);
        assert_eq!((e.height_view().up, e.height_view().meters), (None, Some(2.0)));
        let s = HeightSettings { by: StepBy::M, add: f32::NAN, ..Default::default() };
        assert!(next(1.0, Way::Bigger, &s).is_some_and(f32::is_finite));
    }

    #[test]
    fn slow_growth_takes_its_time() {
        let mut e = rig(|h| (h.step, h.grow_s) = (100, 10));
        e.on_param(HEIGHT_PARAM, Value::Float(1.0));
        run(&mut e, 100);
        assert!(say(&mut e, Way::Bigger, true).is_empty());
        assert_eq!((e.height_view().goal, e.height_view().up), (Some(2.0), Some(4.0)));
        let (first, _) = run(&mut e, 5_000);
        assert!((40..=50).contains(&first.len()), "ten times a second at most: {}", first.len());
        assert!(first.windows(2).all(|w| w[0] < w[1]) && (first[first.len() - 1] - 2f32.sqrt()).abs() < 0.03, "half the way: {first:?}");
        // What VRChat tells back is behind, and changes nothing.
        e.on_param(HEIGHT_PARAM, Value::Float(1.2));
        assert_eq!(e.height_view().goal, Some(2.0));
        assert!(e.tall().unwrap() > 1.3);
        let (rest, _) = run(&mut e, 6_000);
        assert_eq!(rest.last(), Some(&2.0));
        assert_eq!((e.height_view().goal, e.size.ramp.is_none()), (None, true));
        assert!(run(&mut e, 5_000).0.is_empty(), "nothing more");

        // An hour for a little is not a message every tenth of a second.
        let mut e = rig(|h| (h.step, h.grow_s) = (10, 3600));
        e.on_param(HEIGHT_PARAM, Value::Float(1.0));
        run(&mut e, 100);
        say(&mut e, Way::Bigger, true);
        assert!((1..10).contains(&run(&mut e, 60_000).0.len()));
        assert!(e.tall().is_some_and(|h| h > 1.0 && h < 1.01), "its own height, also between two messages");
    }

    #[test]
    fn a_command_during_slow_growth() {
        let mut e = rig(|h| (h.step, h.grow_s) = (50, 10));
        e.on_param(HEIGHT_PARAM, Value::Float(1.0));
        run(&mut e, 100);
        say(&mut e, Way::Bigger, true);
        run(&mut e, 5_000);
        say(&mut e, Way::Bigger, true);
        assert_eq!(e.height_view().goal, Some(2.25), "the same goes on from where it was going");
        let at = e.tall().unwrap();
        say(&mut e, Way::Smaller, true);
        assert!((e.size.ramp.as_ref().unwrap().to - at / 1.5).abs() < 0.001, "the other way starts from here");
        assert!(run(&mut e, 11_000).0.windows(2).all(|w| w[0] > w[1]));

        // The wearer picks a height in VRChat's own menu: that wins.
        say(&mut e, Way::Bigger, true);
        run(&mut e, 3_000);
        e.on_param(HEIGHT_PARAM, Value::Float(3.0));
        assert_eq!((e.height_view().goal, e.height_view().meters), (None, Some(3.0)));
        assert!(run(&mut e, 2_000).0.is_empty());
    }

    #[test]
    fn slow_growth_stops() {
        let stops: [(&str, fn(&mut Engine)); 6] = [
            ("safety mode", |e| drop(e.set_safe_mode(true))),
            ("VRChat's safe mode", |e| drop(e.on_vrchat_safe_mode(true))),
            ("height off", |e| {
                let mut s = e.integrations().clone();
                s.height.enabled = false;
                e.set_integrations(s);
            }),
            ("another avatar", |e| drop(e.on_avatar_change("avtr_9b0c1d2e-3f40-4a5b-8c6d-7e8f90a1b2c3".into()))),
            ("no avatar", |e| drop(e.on_avatar_unloaded())),
            ("VRChat closed", |e| e.set_vrchat(Vrc::NotFound)),
        ];
        for (what, stop) in stops {
            let mut e = rig(|h| (h.step, h.grow_s) = (100, 10));
            e.on_param(HEIGHT_PARAM, Value::Float(1.0));
            run(&mut e, 100);
            say(&mut e, Way::Bigger, true);
            assert!(!run(&mut e, 1_000).0.is_empty());
            stop(&mut e);
            assert!(run(&mut e, 12_000).0.is_empty(), "{what}");
        }
        // The limit went down in the meantime.
        let mut e = rig(|h| (h.step, h.grow_s) = (100, 10));
        e.on_param(HEIGHT_PARAM, Value::Float(1.0));
        run(&mut e, 100);
        say(&mut e, Way::Bigger, true);
        let mut s = e.integrations().clone();
        s.height.max = 1.5;
        e.set_integrations(s);
        assert!(run(&mut e, 12_000).0.iter().all(|h| *h <= 1.5001));
        // The wearer may still do it in Safety mode.
        e.set_safe_mode(true);
        say(&mut e, Way::Smaller, true);
        assert!(!run(&mut e, 2_000).0.is_empty());
    }

    #[test]
    fn a_height_from_the_panel_ends_slow_growth() {
        let mut e = rig(|h| (h.step, h.grow_s) = (100, 10));
        e.on_param(HEIGHT_PARAM, Value::Float(1.0));
        run(&mut e, 100);
        say(&mut e, Way::Bigger, true);
        run(&mut e, 1_000);
        let out = e.on_server(nyamote_protocol::bridge::ServerMsg::Height { meters: 3.0 }, std::time::Instant::now());
        assert_eq!(out, [Action::Osc(OscOut::Height(3.0))]);
        assert!(run(&mut e, 12_000).0.is_empty());
    }

    #[test]
    fn growth_someone_else_started_ends_with_their_permission() {
        let ends: [fn(&mut Engine); 4] = [
            |e| drop(e.set_safety(1, true)),
            |e| drop(e.set_safe_mode(true)),
            |e| drop(e.on_param(nyamote_protocol::rules::PANEL_LOCK, Value::Bool(true))),
            |e| {
                let mut s = e.integrations().clone();
                s.height.others = false;
                e.set_integrations(s);
            },
        ];
        for (n, end) in ends.into_iter().enumerate() {
            for mine in [false, true] {
                let mut e = rig(|h| (h.others, h.step, h.grow_s) = (true, 100, 10));
                e.on_param(HEIGHT_PARAM, Value::Float(1.0));
                run(&mut e, 100);
                say(&mut e, Way::Bigger, mine);
                assert!(!run(&mut e, 1_000).0.is_empty());
                end(&mut e);
                assert_eq!(run(&mut e, 2_000).0.is_empty(), !mine || n == 1, "{n} {mine}");
            }
        }
    }

    #[test]
    fn jackal_grows_at_the_speed_that_was_picked() {
        let mut e = with_jackal(|_| ());
        e.on_param(HEIGHT_PARAM, Value::Float(1.5));
        e.on_param(JACKAL_SPEED, Value::Int(6));
        assert_eq!(jackal_say(&mut e, Way::Bigger, true), told(&[("Scale", 9)]), "the avatar's own speed stays");
        run(&mut e, 500);
        assert_eq!(e.jackal_value(JACKAL_SPEED), 6);
        let v = e.height_view();
        assert!(v.jackal_speed && v.jackal_fine);
        assert_eq!((v.goal, v.meters), (Some(2.0), Some(1.5)), "on its way");
        e.on_param(HEIGHT_PARAM, Value::Float(1.7));
        assert_eq!((e.tall(), e.height_view().up), (Some(1.7), Some(JACKAL_HEIGHTS[9])));

        let mut s = e.integrations().clone();
        s.height.jackal_speed = Some(3);
        e.set_integrations(s);
        assert_eq!(jackal_say(&mut e, Way::Bigger, true), told(&[("ScaleSpeed", 3)]), "Jackal has to see the speed first");
        assert_eq!(run(&mut e, 1_000).1, told(&[("Scale", 10)]));
        assert_eq!(jackal_say(&mut e, Way::Bigger, true), told(&[("Scale", 11)]));

        // An older one has neither.
        let mut e = rig(|h| (h.jackal_speed, h.jackal_by) = (Some(3), JackalStep::M1));
        e.on_avatar(desc_with(&[(JACKAL_SCALE, ParamKind::Int), (HEIGHT_PARAM, ParamKind::Float)]));
        e.on_param(HEIGHT_PARAM, Value::Float(1.5));
        assert_eq!(jackal_say(&mut e, Way::Bigger, true), told(&[("Scale", 9)]));
        assert!(!e.height_view().jackal_speed && !e.height_view().jackal_fine);
    }

    #[test]
    fn jackals_buttons_go_back_up() {
        let mut e = with_jackal(|h| h.jackal_by = JackalStep::Cm25);
        e.on_param(HEIGHT_PARAM, Value::Float(1.5));
        assert_eq!((e.height_view().up, e.height_view().down), (Some(1.75), Some(1.25)));
        assert_eq!(jackal_say(&mut e, Way::Bigger, true), told(&[("FineTune", 5)]));
        assert!(jackal_say(&mut e, Way::Bigger, true).is_empty(), "after the first");
        assert_eq!(e.tall(), Some(2.0), "both");
        assert_eq!(run(&mut e, 1_500).1, told(&[("FineTune", 0), ("FineTune", 5), ("FineTune", 0)]));
        e.on_param(HEIGHT_PARAM, Value::Float(2.0));
        assert_eq!(jackal_say(&mut e, Way::Smaller, true), told(&[("FineTune", 11)]));

        // Never left down.
        let mut out = e.set_safe_mode(true);
        let (mut eye, mut jackal) = (Vec::new(), Vec::new());
        split(std::mem::take(&mut out), &mut eye, &mut jackal);
        assert_eq!(jackal, told(&[("FineTune", 0)]));
        assert!(run(&mut e, 2_000).1.is_empty());
        (0..20).for_each(|_| drop(jackal_say(&mut e, Way::Bigger, true)));
        assert_eq!(did(&e), Did::Busy, "they don't pile up");
        assert_eq!(run(&mut e, 20_000).1.last(), Some(&("FineTune".to_owned(), 0)));
        jackal_say(&mut e, Way::Smaller, true);
        e.size_end(&mut out);
        assert!(out.contains(&Action::Osc(OscOut::Param { name: JACKAL_FINE.into(), value: Value::Int(0) })));
    }

    #[test]
    fn jackals_buttons_keep_the_limits() {
        for (by, cur, up, down) in [
            (JackalStep::Double, 2.0, Some((1, 4.0)), Some((2, 1.0))),
            (JackalStep::Double, 2.6, None, Some((2, 1.3))),
            (JackalStep::M1, 4.5, None, Some((12, 3.5))),
            (JackalStep::M1, 1.1, Some((6, 2.1)), None),
            (JackalStep::M25, 2.0, None, None),
            (JackalStep::Cm1, 4.0, Some((3, 4.01)), Some((9, 3.99))),
            (JackalStep::M5, 9.0, None, Some((13, 4.0))),
        ] {
            let mut e = with_jackal(|h| h.jackal_by = by);
            e.on_param(HEIGHT_PARAM, Value::Float(cur));
            for (way, want) in [(Way::Bigger, up), (Way::Smaller, down)] {
                match (e.step(way), want) {
                    (Ok(Step::Fine(code, to)), Some((c, h))) => assert!(code == c && (to - h).abs() < 0.001, "{by:?} {way:?} {to}"),
                    (got, None) => assert_eq!(got, Err(Did::Limit), "{by:?} from {cur} {way:?}"),
                    (got, want) => panic!("{by:?} {way:?}: {got:?} {want:?}"),
                }
            }
        }
    }

    #[test]
    fn after_a_button_vrchat_tells_the_height() {
        let mut e = with_jackal(|_| ());
        e.on_param(HEIGHT_PARAM, Value::Float(1.5));
        jackal_say(&mut e, Way::Bigger, true);
        run(&mut e, 3_000);
        assert_eq!(e.tall(), Some(2.0), "preset 9");
        // Pressed in the avatar's own menu: the preset stays 9.
        e.on_param(JACKAL_FINE, Value::Int(5));
        run(&mut e, 100);
        e.on_param(JACKAL_FINE, Value::Int(0));
        e.on_param(HEIGHT_PARAM, Value::Float(1.75));
        assert_eq!((e.tall(), e.height_view().meters), (Some(1.75), Some(1.75)));
        assert_eq!(jackal_say(&mut e, Way::Bigger, true), told(&[("Scale", 10)]), "setting 9 again would do nothing");
        // Set with VRChat's own menu, long after.
        run(&mut e, 3_000);
        e.on_param(HEIGHT_PARAM, Value::Float(4.0));
        assert_eq!(e.tall(), Some(4.0));
    }

    #[test]
    fn someone_else_never_starts_a_long_jackal_growth() {
        let mut e = with_jackal(|h| h.others = true);
        e.on_param(HEIGHT_PARAM, Value::Float(1.5));
        e.on_param(JACKAL_SPEED, Value::Int(9));
        assert_eq!(jackal_say(&mut e, Way::Bigger, false), told(&[("ScaleSpeed", 3)]));
        assert_eq!(run(&mut e, 10_000).1, told(&[("Scale", 9)]));
        assert_eq!(run(&mut e, 5_000).1, told(&[("ScaleSpeed", 9)]), "the wearer's own is back");
        // A faster one stays, and one the wearer set in between too.
        e.on_param(JACKAL_SPEED, Value::Int(1));
        assert_eq!(jackal_say(&mut e, Way::Bigger, false), told(&[("Scale", 10)]));
        e.on_param(JACKAL_SPEED, Value::Int(9));
        jackal_say(&mut e, Way::Bigger, false);
        e.on_param(JACKAL_SPEED, Value::Int(4));
        run(&mut e, 20_000);
        assert_eq!(e.jackal_value(JACKAL_SPEED), 4);
        // The wearer's own step in between goes at their speed.
        e.on_param(JACKAL_SPEED, Value::Int(9));
        jackal_say(&mut e, Way::Smaller, false);
        run(&mut e, 1_000);
        assert_eq!(jackal_say(&mut e, Way::Smaller, true), told(&[("ScaleSpeed", 9)]));
        run(&mut e, 1_000);
        e.on_param(nyamote_protocol::rules::PANEL_LOCK, Value::Bool(true));
        assert!(jackal_say(&mut e, Way::Bigger, false).is_empty());
    }

    #[test]
    fn others_only_when_allowed() {
        let mut e = rig(|_| ());
        e.on_param(HEIGHT_PARAM, Value::Float(1.0));
        assert_eq!(watch(&mut e), [Some((true, false))]);
        assert!(say(&mut e, Way::Bigger, false).is_empty(), "off until the wearer turns it on");
        let mut s = e.integrations().clone();
        s.height.others = true;
        e.set_integrations(s);
        assert_eq!(watch(&mut e), [Some((true, true))]);
        assert_eq!(say(&mut e, Way::Bigger, false).len(), 1);

        e.set_safe_mode(true);
        assert_eq!(watch(&mut e), [Some((true, false))], "a pause closes VRChat's sound");
        assert_eq!(e.height_view().paused, Some(Paused::Safety));
        assert!(say(&mut e, Way::Bigger, false).is_empty());
        assert_eq!(say(&mut e, Way::Bigger, true).len(), 1, "the wearer still can");
        e.set_safe_mode(false);
        assert_eq!(watch(&mut e), [Some((true, true))]);

        let mut s = e.integrations().clone();
        s.speech.enabled = false;
        e.set_integrations(s);
        assert_eq!(watch(&mut e), [None]);
        assert!(say(&mut e, Way::Bigger, true).is_empty());
    }
}
