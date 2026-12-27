//! Pregnancy on an avatar with the VRChat Pregnancy System. While its companion app runs, Nyamote only
//! reads what that app writes, and can press its Start, Pause and Stop. Without it, and if the wearer
//! wants, the bridge runs the pregnancy itself (see [`crate::pregnancy`]) and writes the same
//! parameters. Never both: two apps writing one belly would fight.

use std::collections::BTreeMap;

use nyamote_protocol::bridge::{Pregnancy, PregnancySource, MAX_KIN};
use nyamote_protocol::rules::*;
use nyamote_protocol::{cycle, Value};
use rand::Rng;
use serde::{Deserialize, Serialize};

use super::check::{trial, TRIAL_MS};
use super::pregmore::{day_time, Hole, More};
use super::robot;
use super::{Action, Engine, OscOut, UiEvent, Vrc};
use crate::depth::{Zone, ZoneKind};
use crate::finish::{Came, Finish, IN};
use crate::integrations::xsoverlay::Topic;
use crate::integrations::ToySource;
use crate::pregnancy::{vaginal, Book, Chance, Happened, Kin, Mood, Moves, Now, Past, Plan, Slot, BORN, LABOR_FROM};
use crate::speech::{phrases, Heard, Kind, Outcome, Pack, Quiet, SpeechEvent, SpeechLive, SpeechSettings};
use crate::species::{Body, Species};
use crate::vrclog::Instance;

/// The app's sign of life counts for this long.
const BEAT_TIMEOUT: i64 = 5000;
/// VRChat reports an avatar's saved values while it loads; the wearer changed nothing then.
const LOAD_GRACE: i64 = 5000;
/// A switch must stay this long before it follows the wearer: VRChat reports the next avatar's values a
/// moment before it says the avatar changed.
const SETTLE: i64 = 2000;
/// When to send the wearer's switches again after a load, in case the avatar was not ready.
const RESEND: [i64; 2] = [3000, 10_000];
/// Start (labor) and Stop count after a hold.
const HOLD: i64 = 2000;
/// The baby count stays a surprise until this week.
pub(super) const COUNT_FROM: f64 = 12.0;
/// The question whether someone finished inside goes away after this.
const ASK_FOR: i64 = 30 * 60_000;
/// The speech test listens this long after the last contact.
const LISTEN_FOR: i64 = 15_000;
/// Two phrases that count are at least this far apart.
const SAID_AGAIN: i64 = 60_000;
/// The recogniser may need this long to tell what was said.
const SAY_LATE: i64 = 5_000;
/// Phrases the window lists.
const HEARD_KEPT: usize = 20;

/// What the wearer can do from the window.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum PregCmd {
    Start { week: f64 },
    Pause,
    Stop,
    Jump { week: f64 },
    /// A new length in minutes; how far along it is stays.
    Length { minutes: u32 },
    Labor,
    Birth,
    FindOut,
    Protected,
    /// The answer to "Did they finish inside?", or with `mine` to whether the wearer did.
    Came {
        yes: bool,
        #[serde(default)]
        mine: bool,
    },
    /// The wearer finished in someone, and says so.
    Sired,
    /// Play a kick, to try how it feels.
    Kick,
    /// Grow the belly for a few seconds, to see that it works. Not while there is a real pregnancy.
    Trial,
    Hatch,
    /// The other parent, of this one or of the one born then. Empty: nobody.
    Partner {
        name: String,
        #[serde(default)]
        born: Option<i64>,
    },
    /// What the wearer and the other parent are, for this one's babies.
    Kin { own: Option<Species>, other: Option<Species> },
    /// Delete the names saved with this pregnancy, a past one, or someone else's (`id`).
    Forget {
        #[serde(default)]
        born: Option<i64>,
        #[serde(default)]
        id: Option<i64>,
    },
    Note {
        text: String,
        #[serde(default)]
        born: Option<i64>,
    },
    /// Delete the journal entry of that time.
    Erase {
        at: i64,
        #[serde(default)]
        born: Option<i64>,
    },
    Scan,
    DropPast { born: i64 },
    OtherName { id: i64, name: String },
    OtherFindOut { id: i64 },
    OtherDrop { id: i64 },
    /// Name one of the little ones; empty: no name.
    KidName { id: i64, name: String },
    KidDrop { id: i64 },
    Cuddle { id: i64 },
    /// What the wearer says about someone.
    Person {
        name: String,
        #[serde(default)]
        species: Option<Species>,
        #[serde(default)]
        fav: bool,
    },
    /// The wearer's ideas for names, for viewers to vote on.
    Names { names: Vec<String> },
    /// Someone's name changed. Empty: forget them everywhere.
    PersonName { name: String, to: String },
    /// Show the belly in this public instance after all.
    ShowHere,
}

/// Pregnancy as the window shows it, besides the status the panels get.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct PregView {
    /// The avatar has the Pregnancy System.
    pub system: bool,
    /// The companion app runs (or something else holds the avatar's app switch).
    pub companion: bool,
    /// The bridge runs the pregnancy now.
    pub running: bool,
    /// The companion's menu buttons are on the avatar, so Nyamote can press them.
    pub buttons: bool,
    /// SPS sockets on the avatar that count.
    pub sockets: usize,
    /// In a public instance, with the belly hidden for it.
    pub hiding: bool,
    /// Waiting for an answer: did they finish inside?
    pub asking: bool,
    pub partner: Option<String>,
    /// What the parents of this one are.
    pub kin: Option<Kin>,
    /// What the bridge keeps going while this avatar has no pregnancy system, or VRChat is closed.
    pub kept: Option<Pregnancy>,
    /// While waiting to find out: how often someone finished inside. Only for the bridge window.
    pub times: u8,
    /// And how much that is, in ml.
    pub ml: f64,
    /// The last 20, newest first.
    pub past: Vec<Past>,
    /// Over everything that is kept.
    pub births: usize,
    pub babies: u32,
    pub eggs: u32,
    /// Did the wearer finish in someone?
    pub asking_mine: bool,
    /// The belly test runs now, or could.
    pub trying: bool,
    pub can_try: bool,
    /// Every socket on the avatar, and whether it counts.
    pub holes: Vec<Hole>,
    /// How lively it is in there.
    pub mood: Mood,
    /// Nobody is picked as the other parent yet, though there are names to pick from.
    pub unnamed: bool,
    /// The other parent is only Nyamote's guess.
    pub guessed: bool,
    /// Others carrying the wearer's baby now.
    pub others: usize,
    /// The hours the wearer picked are now.
    pub fertile_hour: bool,
    /// Goes up when the journal, the names or anything else in the book changed.
    pub rev: u32,
}

#[derive(Debug, Default)]
pub(super) struct Preg {
    pub book: Book,
    pub(super) more: More,
    pub(super) moves: Moves,
    finish: Finish,
    /// The wearer's own plug in someone else.
    pub(super) finish_out: Finish,
    rev: u32,
    /// Asked the wearer whether someone finished inside, then.
    asked: Option<i64>,
    /// The belly test began then.
    trial: Option<i64>,
    /// Someone was last in a socket that counts.
    pub(super) touched: Option<i64>,
    /// What the speech listener was last told.
    speech: (Option<SpeechSettings>, bool),
    /// When a phrase last would have counted.
    said_at: Option<i64>,
    /// The same for the wearer's own voice, while their plug is in someone.
    said_out: Option<i64>,
    /// The last contact in a socket that counts, and of the wearer's plug, for the listener.
    in_at: Option<i64>,
    out_at: Option<i64>,
    /// The time of the last look at the zones.
    heard_now: i64,
    pub(super) now: i64,
    beat: bool,
    beat_at: i64,
    /// Beats that were not ours.
    foreign: Vec<i64>,
    pub(super) running: bool,
    /// What we last wrote on this avatar.
    sent: BTreeMap<&'static str, Value>,
    stage_at: i64,
    pub(super) loading: bool,
    loaded_at: i64,
    loaded: Option<String>,
    resent: usize,
    pub(super) instance: Option<Instance>,
    shown_here: bool,
    /// We hid the belly for this instance.
    hid: bool,
    /// The wearer's own switches, waiting to settle.
    changed: Vec<(&'static str, Value, i64)>,
    start_held: Option<i64>,
    stop_held: Option<i64>,
    /// Buttons we hold down for the companion, and until when.
    pressing: Vec<(&'static str, i64)>,
    /// Kicks seen from the companion.
    kicks: u32,
    pub(super) felt: f64,
    pub(super) dirty: bool,
}

fn on(v: Option<Value>) -> bool {
    v.is_some_and(|v| v.as_f32() != 0.0)
}

impl Engine {
    pub fn set_pregnancy_book(&mut self, book: Book) {
        self.preg.book = book;
        // Births from before there was a nursery.
        let worn = self.worn();
        self.preg.dirty |= self.preg.book.raise(worn);
    }

    pub(super) fn plan(&self) -> &Plan {
        &self.integ.settings.adult.pregnancy.plan
    }

    /// The avatar's stage parameter, under its name or its old one.
    pub(super) fn stage_param(&self) -> Option<&'static str> {
        [VPS_STAGE, "PregSys_Pregnancy_Stage"].into_iter().find(|n| self.avatar_has(n))
    }

    /// Something else runs the pregnancy on this avatar.
    pub(super) fn companion(&self) -> bool {
        self.status.integrations.apps.pregnancy || self.preg.foreign.len() >= 3
    }

    pub(super) fn running(&self) -> bool {
        self.integ.settings.pregnancy_on() && self.plan().run && self.stage_param().is_some() && !self.companion()
    }

    /// The shared pregnancy (empty), a group's, or this avatar's own. With VRChat closed: as it was last.
    pub(super) fn slot_key(&self) -> String {
        self.slot_key_of(self.avatar.as_ref().map_or(&self.preg.book.worn, |a| &a.id))
    }

    fn slot_key_of(&self, id: &str) -> String {
        match self.plan().groups.iter().find(|g| g.avatars.contains_key(id)) {
            Some(g) => format!("g:{}", g.id),
            None if self.plan().per_avatar => id.to_owned(),
            None => String::new(),
        }
    }

    pub(super) fn slot(&self) -> Option<&Slot> {
        self.preg.book.slots.get(&self.slot_key())
    }

    /// The pregnancy that goes with any avatar of theirs, when the bridge runs it.
    pub(super) fn slot_of(&self, id: &str) -> Option<&Slot> {
        self.plan().run.then(|| self.preg.book.slots.get(&self.slot_key_of(id))).flatten()
    }

    /// How fertile the wearer's Nyamote cycle says they are. Without a cycle: medium.
    fn fertile_now(&self) -> u8 {
        if let Some(level) = self.fertile_by_hour(self.plan()) {
            return level;
        }
        let (start, length, _) = self.cycle;
        cycle::fertile_level(start, length, self.preg.now / 1000).unwrap_or(1)
    }

    /// Write one parameter, if the avatar has it. Sent when it changed, or `again`.
    fn preg_write(&mut self, out: &mut Vec<Action>, name: &'static str, value: Value, again: bool) {
        let Some(a) = self.avatar.as_mut() else { return };
        let Some(p) = a.params.get(name).filter(|p| p.access.writable()) else { return };
        let value = value.coerce(p.kind).sanitized();
        if !again && self.preg.sent.get(name) == Some(&value) {
            return;
        }
        // VRChat's echo is then not a change.
        a.values.insert(name.to_owned(), value);
        self.preg.sent.insert(name, value);
        out.push(Action::Osc(OscOut::Param { name: name.to_owned(), value }));
    }

    /// The avatar is changing: what it reports until it has loaded is not the wearer's doing.
    pub(super) fn preg_leaving(&mut self) {
        let p = &mut self.preg;
        p.loading = true;
        p.changed.clear();
        p.sent.clear();
        p.foreign.clear();
        p.pressing.clear();
        (p.start_held, p.stop_held) = (None, None);
        p.finish = Finish::default();
        p.finish_out = Finish::default();
        // The birth was the other avatar's.
        p.moves.birth = None;
        p.trial = None;
    }

    pub(super) fn preg_loaded(&mut self) {
        let id = self.avatar.as_ref().map(|a| a.id.clone());
        if self.preg.loading || self.preg.loaded != id {
            let p = &mut self.preg;
            (p.loading, p.loaded, p.loaded_at, p.resent) = (false, id, p.now, 0);
            p.sent.clear();
            p.running = false;
            if let Some(id) = p.loaded.clone().filter(|id| *id != p.book.worn) {
                p.book.worn = id;
                p.dirty = true;
            }
        }
    }

    /// The instance VRChat joined, from its log.
    pub fn on_instance(&mut self, i: Instance) -> Vec<Action> {
        self.chat_loads(true);
        self.preg.instance = Some(i);
        self.preg.shown_here = false;
        let mut out = Vec::new();
        self.new_company();
        self.nobody_here();
        self.preg_hide(&mut out, false);
        self.push_apps(&mut out);
        out
    }

    pub(super) fn hide_here(&self) -> bool {
        self.plan().hide_public && self.preg.instance == Some(Instance::Public) && !self.preg.shown_here
    }

    /// Put Hide Belly where it should be: on in a public instance, else as the wearer left it.
    fn preg_hide(&mut self, out: &mut Vec<Action>, again: bool) {
        if !self.running() {
            return;
        }
        let here = self.hide_here();
        let was = std::mem::replace(&mut self.preg.hid, here);
        let want = match (here, self.plan().follow, self.preg.book.follow.hide) {
            (true, ..) => Some(true),
            (_, true, Some(h)) => Some(h),
            // Only undo what we did.
            _ => was.then_some(false),
        };
        if let Some(h) = want {
            if again || was != here {
                self.preg_write(out, PREG_HIDE, Value::Bool(h), true);
            }
        }
    }

    fn preg_follow(&mut self, out: &mut Vec<Action>) {
        self.preg_hide(out, true);
        if self.plan().follow {
            let f = self.preg.book.follow;
            if let Some(v) = f.sounds {
                self.preg_write(out, PREG_SOUNDS, Value::Bool(v), true);
            }
            if let Some(v) = f.visibility {
                self.preg_write(out, PREG_VISIBILITY, Value::Int(v), true);
            }
        }
    }

    /// VRChat's Safe Mode: hide the belly, and keep it hidden until the wearer shows it again.
    pub(super) fn preg_panic(&mut self, out: &mut Vec<Action>) {
        if !self.running() {
            return;
        }
        self.preg.book.follow.hide = Some(true);
        self.preg.dirty = true;
        self.preg_write(out, PREG_HIDE, Value::Bool(true), true);
    }

    /// A parameter VRChat reported (a real change, not our echo).
    pub(super) fn preg_param(&mut self, name: &str, before: Option<Value>, value: Value, out: &mut Vec<Action>) {
        if !self.integ.settings.pregnancy_on() {
            return;
        }
        let now = self.preg.now;
        let is = value.as_f32() != 0.0;
        if [PREG_HEARTBEAT, "Pregnancy/Heartbeat", "PregnancyOSC/Heartbeat"].contains(&name) {
            // Ours is recorded before it is sent, so any other value came from another app. The avatar
            // resets it once while it loads.
            if now - self.preg.loaded_at > LOAD_GRACE || !self.preg.running {
                self.preg.foreign.push(now);
            }
            return;
        }
        if name == PREG_MOVEMENT && !self.preg.running && (1.0..=3.0).contains(&value.as_f32()) {
            self.preg.kicks += 1;
        }
        if !self.running() {
            return;
        }
        if self.stage_param() == Some(match name {
            VPS_STAGE => VPS_STAGE,
            "PregSys_Pregnancy_Stage" => "PregSys_Pregnancy_Stage",
            _ => "",
        }) {
            // An older avatar without the app switch began one by itself: carry on from there.
            let begun = value.as_f32() >= 0.005 && before.map_or(0.0, |v| v.as_f32()) < 0.005;
            if begun && !self.avatar_has(PREG_ACTIVE) && now - self.preg.loaded_at > LOAD_GRACE && self.preg.moves.birth.is_none() {
                let week = f64::from(value.as_f32()) * 40.0;
                self.with_slot(out, |s, plan, _, now, rng| s.start(plan, week, None, now, rng).into_iter().collect());
            }
            return;
        }
        // Their own sign that someone finished inside: a menu toggle, or the partner's contact.
        if name == self.plan().came_param && is && !on(before) && !self.preg.loading && now - self.preg.loaded_at > LOAD_GRACE {
            let sensed = self.avatar_has(PREG_DEPTH) || self.sps.zones.iter().any(|z| self.counts(z));
            if self.plan().sps && self.preg.finish.told(sensed, now) {
                self.preg_came(out);
            }
        }
        for own in [PREG_HIDE, PREG_SOUNDS, PREG_VISIBILITY] {
            if name == own && !self.preg.loading && now - self.preg.loaded_at > LOAD_GRACE {
                self.preg.changed.retain(|(n, ..)| *n != own);
                self.preg.changed.push((own, value, now));
            }
        }
        let fresh = !on(before);
        match name {
            PREG_START => {
                self.preg.start_held = is.then_some(now);
                if is && fresh {
                    let people = self.company();
                    self.with_slot(out, |s, plan, _, now, rng| begin(s, plan, 0.0, people, now, rng));
                }
            }
            PREG_PAUSE if is && fresh => {
                self.with_slot(out, |s, _, _, now, _| {
                    s.pause(now);
                    Vec::new()
                });
            }
            PREG_STOP => self.preg.stop_held = is.then_some(now),
            _ => {}
        }
    }

    /// Change the pregnancy, tell the wearer what happened, and remember it.
    fn with_slot(
        &mut self,
        out: &mut Vec<Action>,
        f: impl FnOnce(&mut Slot, &Plan, &mut Moves, i64, &mut rand::rngs::ThreadRng) -> Vec<Happened>,
    ) {
        let key = self.slot_key();
        let plan = self.plan().clone();
        let worn = self.body().and_then(|b| b.species);
        let p = &mut self.preg;
        let slot = p.book.slots.entry(key).or_default();
        let before = slot.clone();
        let happened = f(slot, &plan, &mut p.moves, p.now, &mut rand::thread_rng());
        // It stays what they were then, whatever they wear later.
        if let Some(k) = slot.now.as_mut().map(|n| &mut n.kin).filter(|k| k.own.is_none()) {
            k.own = worn;
        }
        // Time spent in labor changes twice a second; it is saved with the next real change.
        let labor_only = |s: &Slot| {
            let mut s = s.clone();
            if let Some(l) = s.now.as_mut().and_then(|n| n.labor.as_mut()) {
                l.done = l.done / 60_000 * 60_000;
            }
            s
        };
        p.dirty |= labor_only(slot) != labor_only(&before);
        self.announce(out, happened);
    }

    /// The wearer pressed something in the window.
    pub fn preg_command(&mut self, cmd: PregCmd) -> Vec<Action> {
        let mut out = Vec::new();
        if !self.integ.settings.pregnancy_on() {
            return out;
        }
        if self.book_command(&cmd, &mut out) {
            return out;
        }
        match cmd {
            PregCmd::Sired if self.sires() => {
                self.sired(&mut out);
                return out;
            }
            PregCmd::Came { yes, mine: true } => {
                if self.preg.more.asked.take().is_some() && yes {
                    self.sired(&mut out);
                }
                self.push_apps(&mut out);
                return out;
            }
            _ => {}
        }
        if self.companion() {
            // The app decides; Nyamote only presses its buttons.
            let hold = match cmd {
                PregCmd::Start { .. } => Some((PREG_START, 400)),
                PregCmd::Labor => Some((PREG_START, HOLD + 600)),
                PregCmd::Pause => Some((PREG_PAUSE, 400)),
                PregCmd::Stop => Some((PREG_STOP, HOLD + 600)),
                _ => None,
            };
            if let Some((name, ms)) = hold {
                self.preg_write(&mut out, name, Value::Bool(true), true);
                let until = self.preg.now + ms;
                self.preg.pressing.retain(|(n, _)| *n != name);
                self.preg.pressing.push((name, until));
            }
            return out;
        }
        if !self.running() {
            return out;
        }
        match cmd {
            PregCmd::ShowHere => {
                self.preg.shown_here = true;
                self.preg.book.follow.hide = Some(false);
                self.preg.dirty = true;
                self.preg_hide(&mut out, true);
            }
            PregCmd::Trial => {
                if self.can_try() {
                    self.preg.trial = Some(self.preg.now);
                }
            }
            PregCmd::Kick => {
                let now = self.preg.now;
                self.preg.moves.play(2, now);
                self.preg_moved(&mut out);
            }
            PregCmd::Came { yes, .. } => {
                if self.preg.asked.take().is_some() && yes {
                    self.preg_came(&mut out);
                }
            }
            PregCmd::Start { week } => {
                let people = self.company();
                self.with_slot(&mut out, |s, plan, _, now, rng| begin(s, plan, if week.is_finite() { week } else { 0.0 }, people, now, rng));
            }
            cmd => self.with_slot(&mut out, |s, plan, m, now, rng| match cmd {
                PregCmd::Pause => {
                    s.pause(now);
                    Vec::new()
                }
                PregCmd::Stop => {
                    s.stop();
                    Vec::new()
                }
                PregCmd::Jump { week } if week.is_finite() => {
                    s.jump(week, now);
                    Vec::new()
                }
                PregCmd::Length { minutes } => {
                    s.set_length(i64::from(minutes) * 60_000, now);
                    Vec::new()
                }
                PregCmd::Labor => s.begin_labor(plan, now, rng).into_iter().collect(),
                PregCmd::Birth => s.give_birth(plan, m, now).into_iter().collect(),
                PregCmd::FindOut => s.reveal(plan, false, now, rng).into_iter().collect(),
                PregCmd::Protected => s.reveal(plan, true, now, rng).into_iter().collect(),
                PregCmd::Hatch => s.hatch(now, true),
                _ => Vec::new(),
            }),
        }
        self.preg_drive(&mut out);
        self.preg_save(&mut out);
        self.push_apps(&mut out);
        out
    }

    /// About twice a second, with the wall clock in milliseconds.
    pub fn preg_tick(&mut self, now: i64) -> Vec<Action> {
        let mut out = Vec::new();
        let dt = (now - self.preg.now).clamp(0, 2000);
        self.preg.now = now;
        self.preg.foreign.retain(|t| now - t < BEAT_TIMEOUT);
        let mut done = Vec::new();
        self.preg.pressing.retain(|(n, until)| {
            let keep = now < *until;
            if !keep {
                done.push(*n);
            }
            keep
        });
        for name in done {
            self.preg_write(&mut out, name, Value::Bool(false), true);
        }
        if self.integ.settings.pregnancy_on() {
            let told = self.preg.book.step_others(now);
            self.preg.dirty |= !told.is_empty();
            self.announce(&mut out, told);
            if self.preg.more.asked.is_some_and(|t| now - t > ASK_FOR) {
                self.preg.more.asked = None;
            }
            if (self.sires() || self.speech_on()) && !self.preg.loading {
                self.sps_wake(&mut out);
            }
        }
        let running = self.running();
        if !running {
            self.preg_save(&mut out);
            if std::mem::replace(&mut self.preg.running, false) {
                self.preg_release(&mut out);
            }
            // Also when the avatar went away in the middle of a kick, and nothing runs any more.
            self.preg_feel(&mut out);
            self.push_apps(&mut out);
            return out;
        }
        if !std::mem::replace(&mut self.preg.running, true) {
            self.preg.sent.clear();
            self.preg.resent = 0;
            self.preg_follow(&mut out);
        }
        if self.preg.resent < RESEND.len() && now - self.preg.loaded_at >= RESEND[self.preg.resent] {
            self.preg.resent += 1;
            self.preg_follow(&mut out);
        }
        self.preg_settle(now);

        // Held menu buttons.
        let held = |t: Option<i64>| t.is_some_and(|t| now - t >= HOLD);
        if held(self.preg.stop_held) {
            self.preg.stop_held = None;
            self.with_slot(&mut out, |s, _, _, _, _| {
                s.stop();
                Vec::new()
            });
        }
        if held(self.preg.start_held) {
            self.preg.start_held = None;
            self.with_slot(&mut out, |s, plan, _, now, rng| {
                let late = s.now.as_ref().is_some_and(|p| p.week(now) >= LABOR_FROM);
                late.then(|| s.begin_labor(plan, now, rng)).flatten().into_iter().collect()
            });
        }

        // Some avatars tell how deep someone is only after this is on.
        if self.plan().sps {
            for flag in ["OGB_ENABLED", "OGB/Enabled"] {
                if self.avatar_has(flag) && !on(self.avatar_value(flag)) {
                    self.preg_write(&mut out, flag, Value::Bool(true), true);
                }
            }
        }
        let moot = self.slot().is_some_and(|s| s.now.is_some());
        if self.preg.asked.is_some_and(|t| moot || now - t > ASK_FOR) {
            self.preg.asked = None;
        }

        let hidden = on(self.avatar_value(PREG_HIDE)) || self.preg.loading;
        let public = self.hide_here();
        let step = Now {
            ms: now,
            dt,
            labor_ok: self.status.vrchat != Vrc::NotFound && !self.preg.loading && !public && !on(self.avatar_value("AFK")),
            kicks_ok: !hidden,
            hour: day_time(now).0,
        };
        self.with_slot(&mut out, |s, plan, m, _, rng| s.step(plan, m, step, rng));
        self.preg_moved(&mut out);
        self.preg_drive(&mut out);
        self.preg_feel(&mut out);
        self.preg_save(&mut out);
        self.push_apps(&mut out);
        out
    }

    /// A kick or a contraction that just began.
    fn preg_moved(&mut self, out: &mut Vec<Action>) {
        if let Some(m) = self.preg.moves.fresh.take() {
            self.preg_fresh(out, m);
        }
        if let Some(r) = self.preg.moves.right.take() {
            self.guessed_right(out, &r);
        }
    }

    /// The wearer's own switches that stayed put now follow them.
    fn preg_settle(&mut self, now: i64) {
        let (done, wait): (Vec<_>, Vec<_>) = std::mem::take(&mut self.preg.changed).into_iter().partition(|(.., at)| now - at >= SETTLE);
        self.preg.changed = wait;
        for (name, value, _) in done {
            let is = value.as_f32() != 0.0;
            match name {
                PREG_HIDE if self.hide_here() => {
                    if is {
                        continue;
                    }
                    // Turned off in game, in a public instance: they mean it.
                    self.preg.shown_here = true;
                    self.preg.hid = false;
                    self.preg.book.follow.hide = Some(false);
                }
                PREG_HIDE => self.preg.book.follow.hide = Some(is),
                PREG_SOUNDS => self.preg.book.follow.sounds = Some(is),
                _ => self.preg.book.follow.visibility = Some(value.as_f32() as i32),
            }
            self.preg.dirty = true;
        }
    }

    /// Write the state of the pregnancy to the avatar.
    fn preg_drive(&mut self, out: &mut Vec<Action>) {
        if !self.running() || self.preg.loading {
            return;
        }
        let now = self.preg.now;
        self.preg_write(out, PREG_ACTIVE, Value::Bool(true), false);
        if now - self.preg.beat_at >= 1000 {
            self.preg.beat_at = now;
            self.preg.beat = !self.preg.beat;
            let beat = self.preg.beat;
            self.preg_write(out, PREG_HEARTBEAT, Value::Bool(beat), true);
        }
        let Some(stage_name) = self.stage_param() else { return };
        let Some(id) = self.avatar.as_ref().map(|a| a.id.clone()) else { return };
        let slot = self.slot().cloned().unwrap_or_default();
        let grow = self.plan().grow_extra;
        let labor = slot.labor(&self.preg.moves);
        let again = now - self.preg.stage_at >= 1000;
        let deflating = self.preg.moves.deflating(now);
        // The test ends by itself, or when something real begins.
        self.preg.trial = self.preg.trial.filter(|t| (0..TRIAL_MS).contains(&(now - t)) && slot.now.is_none() && deflating.is_none());
        let test = self.preg.trial.map(|t| trial(now - t));

        // Paused: the belly is the wearer's to set in game.
        let size = match (&slot.now, deflating) {
            _ if test.is_some() => test.map(|(size, _)| (size, 0.0)),
            (_, Some(left)) => {
                let from = self.preg.moves.birth.map_or(0.0, |(_, s)| f64::from(s) / 100.0);
                Some((from * left, 0.0))
            }
            (Some(p), _) if p.paused.is_none() => Some((p.stage(now), if grow { p.extra(now) } else { 0.0 })),
            (Some(_), _) => None,
            (None, _) if slot.wait.is_some() || self.preg.book.grown.contains(&id) => Some((0.0, 0.0)),
            _ => None,
        };
        if let Some((stage, extra)) = size {
            if stage > 0.0 && self.preg.book.grown.insert(id.clone()) {
                self.preg.dirty = true;
            }
            if again {
                self.preg.stage_at = now;
            }
            // Finer than VRChat syncs; steps it can't show are not worth a message.
            let r = |v: f64| Value::Float((v * 1000.0).round() as f32 / 1000.0);
            self.preg_write(out, stage_name, r(stage), again);
            // While someone is in the same belly, that part moves it, on top of this.
            if !self.vore_on_extra(extra as f32) {
                self.preg_write(out, PREG_EXTRA, r(extra), false);
            }
            // Flat again and loaded: leave it to the avatar's menu from now on.
            if stage == 0.0 && slot.now.is_none() && slot.wait.is_none() && deflating.is_none() && now - self.preg.loaded_at > RESEND[1] {
                self.preg.book.grown.remove(&id);
                self.preg.dirty = true;
            }
        }
        let babies = slot.now.as_ref().map_or(0, |p| p.babies);
        let fertile = if slot.now.is_some() || slot.wait.is_some() { 0 } else { self.fertile_now() };
        let movement = test.map_or(self.preg.moves.movement, |(_, m)| m);
        // The avatar shows them in its belly: 1 to 15 is the first baby's species, 16 more when it is in an egg.
        let first = slot.now.as_ref().map(|p| p.kin.of(1, self.worn()).first().map_or(1, |s| *s as i32 + 1) + if p.eggs { 16 } else { 0 });
        self.preg_write(out, PREG_SPECIES, Value::Int(first.unwrap_or(0)), false);
        self.preg_write(out, PREG_BABIES, Value::Int(babies.into()), false);
        self.preg_write(out, PREG_LABOR, Value::Int(labor.into()), false);
        self.preg_write(out, PREG_MOVEMENT, Value::Int(movement.into()), false);
        self.preg_write(out, PREG_FERTILE_LEVEL, Value::Int(fertile.into()), false);
        self.preg_write(out, PREG_WAITING, Value::Bool(slot.wait.is_some()), false);
    }

    /// Let go of the avatar: its own counter carries on. Not when another app has it.
    pub fn preg_release(&mut self, out: &mut Vec<Action>) {
        if !self.companion() && self.stage_param().is_some() {
            self.preg_write(out, PREG_MOVEMENT, Value::Int(0), false);
            self.preg_write(out, PREG_ACTIVE, Value::Bool(false), true);
        }
        self.preg.moves.movement = 0;
        self.preg.sent.clear();
    }

    /// The bridge closes.
    pub fn preg_close(&mut self) -> Vec<Action> {
        let mut out = Vec::new();
        if std::mem::replace(&mut self.preg.running, false) {
            self.preg_release(&mut out);
        }
        self.preg.dirty = true;
        self.preg_save(&mut out);
        out
    }

    pub(super) fn preg_save(&mut self, out: &mut Vec<Action>) {
        if std::mem::take(&mut self.preg.dirty) {
            let worn = self.worn();
            self.preg.book.raise(worn);
            self.preg.rev = self.preg.rev.wrapping_add(1);
            self.preg_awards(out);
            out.push(Action::SavePregnancy(Box::new(self.preg.book.clone())));
        }
    }

    /// Kicks and contractions on the wearer's own toys, over whatever a viewer set, under the wearer's cap.
    fn preg_feel(&mut self, out: &mut Vec<Action>) {
        let share = f64::from(self.plan().feel.min(100)) / 100.0;
        let live = self.preg.running && !self.body_quiet();
        let raw = if live { self.preg.moves.feel(self.preg.now) } else { 0.0 };
        self.preg_feel_more(out, raw);
        let level = raw * share;
        if (level - self.preg.felt).abs() < 0.02 && (level != 0.0 || self.preg.felt == 0.0) {
            return;
        }
        self.preg.felt = level;
        self.preg_toys(out);
    }

    /// Every toy runs at the kick felt now, or at what a viewer set when that is more.
    pub(super) fn preg_toys(&self, out: &mut Vec<Action>) {
        let level = self.preg.felt;
        for t in &self.status.integrations.toys {
            let cap = match ToySource::of(&t.id) {
                Some((ToySource::Intiface, _)) => self.integ.settings.adult.toys.max_level,
                Some((ToySource::Lovense, _)) => self.integ.settings.adult.lovense.max_level,
                None => 0,
            };
            for f in 0..t.functions.len() as u8 {
                let viewer = self.integ.toy_levels.get(&(t.id.clone(), f)).copied().unwrap_or(0.0);
                let level = (level as f32 * f32::from(cap.min(100)) / 100.0).max(viewer);
                out.push(Action::Toy { toy: t.id.clone(), function: f, level });
            }
        }
    }

    /// The avatar's zones are read for a pregnancy.
    pub(super) fn preg_wants_zones(&self) -> bool {
        let i = &self.integ.settings;
        self.preg_tries() || self.sires() || (i.pregnancy_on() && i.speech.enabled && i.adult.pregnancy.speech.enabled)
    }

    /// Someone finishing in the wearer counts.
    fn preg_tries(&self) -> bool {
        self.integ.settings.pregnancy_on() && self.plan().run && self.plan().sps
    }

    /// A socket that counts.
    pub(super) fn counts(&self, z: &Zone) -> bool {
        z.kind == ZoneKind::Socket && self.hole_pick(z).unwrap_or(self.plan().any_socket || vaginal(&z.name))
    }

    /// Called every ~50 ms with the depth of every zone: did someone finish inside?
    pub(super) fn preg_watch(&mut self, out: &mut Vec<Action>, zones: &[Zone], depths: &[[f32; 2]], now: i64) {
        if self.preg.loading {
            return;
        }
        self.sire_watch(out, zones, depths, now);
        if !self.preg_tries() || !self.running() {
            return;
        }
        let own = self.avatar_value(PREG_DEPTH).map(|v| v.as_f32()).filter(|v| v.is_finite()).unwrap_or(0.0);
        let depth = zones.iter().zip(depths).filter(|(z, _)| self.counts(z)).map(|(_, d)| d[1]).fold(own, f32::max).clamp(0.0, 1.0);
        if depth > IN {
            self.preg.touched = Some(now);
        }
        self.preg_stir(depth, now);
        let plan = self.plan().clone();
        if !self.preg.finish.step(depth, &plan, now) {
            return;
        }
        match plan.came {
            Came::Auto => self.preg_came(out),
            Came::Ask => self.preg_ask(out),
            Came::Param => {}
        }
    }

    /// The speech test may run: switched on, and allowed.
    fn speech_on(&self) -> bool {
        self.integ.settings.speech.enabled && self.integ.settings.adult.pregnancy.speech.enabled && self.status.experiment && self.integ.settings.pregnancy_on()
    }

    /// Tell the listener when it is wanted, and when someone is in, or the wearer in someone.
    pub(super) fn speech_watch(&mut self, out: &mut Vec<Action>, zones: &[Zone], depths: &[[f32; 2]], now: i64) {
        let v = self.integ.settings.speech;
        let cfg = self.integ.settings.adult.pregnancy.speech.clone();
        let own = self.avatar_value(PREG_DEPTH).map(|v| v.as_f32()).is_some_and(|d| d > IN);
        let touch = |want: &dyn Fn(&Zone) -> bool| zones.iter().zip(depths).any(|(z, d)| d[1] > IN && want(z));
        let (into, plug) = (own || touch(&|z| self.counts(z)), touch(&|z| z.kind == ZoneKind::Plug));
        let quiet = if self.preg.loading || self.avatar.is_none() {
            Quiet::NoAvatar
        } else if plug && !cfg.plug {
            Quiet::PlugOff
        } else if touch(&|_| true) {
            Quiet::OtherSocket
        } else if !self.avatar_has(PREG_DEPTH) && !zones.iter().any(|z| self.counts(z) || (cfg.plug && z.kind == ZoneKind::Plug)) {
            Quiet::NoZones
        } else {
            Quiet::NoContact
        };
        let on = self.speech_on();
        let p = &mut self.preg;
        p.heard_now = now;
        if p.loading || !on {
            (p.in_at, p.out_at) = (None, None);
        } else {
            p.in_at = if into { Some(now) } else { p.in_at };
            p.out_at = if plug && cfg.plug { Some(now) } else { p.out_at };
        }
        let near = [p.in_at, p.out_at].into_iter().flatten().any(|t| now - t <= LISTEN_FOR);
        // What the listener has no use for would only start it again.
        let settings = on.then(|| SpeechSettings { lang: v.lang, second: v.second(), plug: false, counts: false, ..cfg });
        if self.preg.speech != (settings.clone(), near) {
            self.preg.speech = (settings.clone(), near);
            if settings.is_none() {
                // The language pack is not only for the test.
                let was = std::mem::take(&mut self.status.integrations.speech);
                self.status.integrations.speech = SpeechLive { pack: was.pack, mb: was.mb, pack2: was.pack2, mb2: was.mb2, ..SpeechLive::default() };
            }
            out.push(Action::Speech { settings, near });
        }
        if on && self.status.integrations.speech.quiet != quiet {
            self.status.integrations.speech.quiet = quiet;
            self.push_apps(out);
        }
    }

    /// What comes of a phrase that counts.
    fn said(&mut self, mic: bool, out: &mut Vec<Action>) -> Outcome {
        let now = self.preg.heard_now;
        let since = |t: Option<i64>| t.is_some_and(|t| now - t <= LISTEN_FOR + SAY_LATE);
        let again = |t: Option<i64>| t.is_some_and(|t| now - t < SAID_AGAIN);
        // The wearer's own voice, while they are in someone: that is them finishing.
        if mic && since(self.preg.out_at) {
            if !self.sires() && !self.sps_cock() {
                return Outcome::No;
            }
            if self.integ.settings.adult.pregnancy.speech.mine_counts() {
                let more = self.vore_boost() > 1.0;
                let (stats, sired) = (self.sps_said(out, now), self.sire_said(out, now));
                self.cum_start(out, true, more);
                return if stats || sired { Outcome::Counted } else { Outcome::Already };
            }
            if again(self.preg.said_out) {
                return Outcome::No;
            }
            self.preg.said_out = Some(now);
            return Outcome::Would;
        }
        // For anyone else it is only a test.
        let can = since(self.preg.in_at) && self.preg_tries() && self.running() && self.slot().is_none_or(|s| s.now.is_none());
        if !can || again(self.preg.said_at) {
            return Outcome::No;
        }
        self.preg.said_at = Some(now);
        Outcome::Would
    }

    /// The speech test for the window, with the usual phrases of the picked language.
    pub(super) fn speech_view(&self) -> SpeechLive {
        let lang = self.integ.settings.speech.lang;
        SpeechLive {
            count: phrases::usual(lang, Kind::Count).to_vec(),
            close: phrases::usual(lang, Kind::Close).to_vec(),
            ..self.status.integrations.speech.clone()
        }
    }

    /// The listener has nothing to work with yet, or gave up.
    pub fn speech_waits_for_pack(&self, lang: crate::speech::Lang) -> bool {
        {
            let live = &self.status.integrations.speech;
            self.preg.speech.0.as_ref().is_some_and(|s| (s.lang == lang && live.pack != Pack::Ready) || (s.second == Some(lang) && live.pack2 != Pack::Ready))
        }
    }

    pub(super) fn on_speech(&mut self, ev: SpeechEvent, out: &mut Vec<Action>) {
        match ev {
            SpeechEvent::State(s) => self.status.integrations.speech.state = s,
            SpeechEvent::Pack(lang, p, mb) => {
                let (v, live) = (self.integ.settings.speech, &mut self.status.integrations.speech);
                if v.lang == lang {
                    (live.pack, live.mb) = (p, mb);
                } else if v.second() == Some(lang) {
                    (live.pack2, live.mb2) = (p, mb);
                }
            }
            SpeechEvent::SizeState(s) => {
                self.kink_ear(s.clone());
                self.status.integrations.height.state = s;
            }
            SpeechEvent::Word(n) => self.on_kink_word(n, out),
            SpeechEvent::WordsUnknown(list) => self.kink_unknown(list),
            SpeechEvent::Size { way, mine, loud } => self.on_size_said(way, mine, loud, out),
            SpeechEvent::CaptionState(s) => self.status.integrations.caption.state = s,
            SpeechEvent::Caption { text, end } => self.on_caption(&text, end),
            SpeechEvent::Unknown(list) => self.status.integrations.speech.unknown = list,
            SpeechEvent::Heard { kind, phrase, mic } => {
                if !self.speech_on() {
                    return;
                }
                let outcome = if kind == Kind::Count { self.said(mic, out) } else { Outcome::No };
                let list = &mut self.status.integrations.speech.heard;
                list.insert(0, Heard { at: self.preg.heard_now, kind, phrase: phrase.clone(), mic, outcome });
                list.truncate(HEARD_KEPT);
                match outcome {
                    Outcome::Counted => self.vr(out, Topic::Speech, 0, "Counted", format!("Heard \"{phrase}\".")),
                    Outcome::Would => self.vr(out, Topic::Speech, 0, "Speech test", format!("Heard \"{phrase}\". It would have counted.")),
                    Outcome::Already | Outcome::No => {}
                }
            }
        }
        self.push_apps(out);
    }

    /// What changed in the pregnancy, for XSOverlay. When Nyamote runs it, [`tell`] says the big things.
    /// To the headset, in the words of what is worn.
    fn preg_vr(&mut self, out: &mut Vec<Action>, topic: Topic, gap: u64, title: &'static str, text: &str) {
        match self.robot_words() {
            true => self.vr(out, topic, gap, robot::title(title), robot::body(text)),
            false => self.vr(out, topic, gap, title, text),
        }
    }

    pub(super) fn preg_news(&mut self, out: &mut Vec<Action>, was: &Pregnancy, now: &Pregnancy) {
        // While an avatar loads, its values are old news.
        if self.preg.loading || self.preg.now - self.preg.loaded_at < LOAD_GRACE || was.source != now.source {
            return;
        }
        if was.movement == 0 && (1..=3).contains(&now.movement) && !self.preg.moves.patted() {
            self.preg_vr(out, Topic::Kicks, 20, "A kick", "Someone is awake in there.");
        }
        if was.pregnant && now.pregnant {
            let (a, b) = (was.week10.unwrap_or(0), now.week10.unwrap_or(0));
            // A bigger step is a jump, not time going by.
            let reached = |w: u16| a < w && b >= w && b - a <= 10;
            if reached(120) {
                let body = match (now.children, now.eggs) {
                    (0, _) => "The first trimester is over.".to_owned(),
                    (1, true) => "One egg is on the way.".into(),
                    (n, true) => format!("{n} eggs are on the way."),
                    (1, _) => "One baby is on the way.".into(),
                    (n, _) => format!("{n} babies are on the way."),
                };
                self.preg_vr(out, Topic::Pregnancy, 60, "Week 12", &body);
            }
            if reached(280) {
                self.preg_vr(out, Topic::Pregnancy, 60, "Week 28", "The last trimester begins.");
            }
        }
        if now.source == PregnancySource::Nyamote {
            return;
        }
        if now.pregnant && !was.pregnant {
            self.preg_vr(out, Topic::Pregnancy, 60, "You're pregnant", "How many is a surprise until week 12.");
        }
        if now.waiting && !was.waiting {
            self.preg_vr(out, Topic::Pregnancy, 60, "Will it take?", "You find out when the wait is over.");
        }
        if now.labor > was.labor {
            let (title, body) = match now.labor {
                1 => ("Labor has started", "The first contractions are here."),
                2 => ("Your water broke", "It won't be long now."),
                3 => ("Time to push", "Almost there."),
                _ => ("Born", "Congratulations!"),
            };
            self.preg_vr(out, Topic::Pregnancy, 60, title, body);
        }
    }

    /// The avatar of whoever is inside says that they finished, with this much.
    pub(super) fn preg_told(&mut self, out: &mut Vec<Action>, ml: f64, who: String) {
        let now = self.preg.now;
        if self.preg.loading || !self.preg_tries() || !self.running() || !self.preg.finish.told(true, now) {
            return;
        }
        // Anyone's avatar can say so.
        if self.plan().came == Came::Ask {
            return self.preg_ask(out);
        }
        let people = if who.is_empty() { self.company() } else { vec![who] };
        self.preg_came_with(out, people, Some(ml));
    }

    /// Someone finished inside: the chance they had.
    fn preg_came(&mut self, out: &mut Vec<Action>) {
        let people = self.company();
        self.preg_came_with(out, people, None);
    }

    fn preg_came_with(&mut self, out: &mut Vec<Action>, people: Vec<String>, ml: Option<f64>) {
        self.preg.asked = None;
        let (fertile, [least, most]) = (self.fertile_now(), self.tune().inside);
        self.with_slot(out, |s, plan, _, now, rng| {
            let before = s.wait.as_ref().map_or(0, |w| w.times);
            let happened = s.try_now(plan, fertile, people, now, rng);
            if let Some(w) = s.wait.as_mut().filter(|w| w.times != before) {
                w.ml += ml.unwrap_or_else(|| f64::from(rng.gen_range(least..=most)));
            }
            happened.into_iter().collect()
        });
        self.preg_save(out);
        self.push_apps(out);
    }

    fn preg_ask(&mut self, out: &mut Vec<Action>) {
        // Nothing would come of a yes.
        if self.slot().is_some_and(|s| s.now.is_some()) || self.plan().chance == Chance::Never {
            return;
        }
        self.preg.asked = Some(self.preg.now);
        out.push(Action::Ui(UiEvent::Came));
        self.push_apps(out);
    }

    /// The pregnancy the bridge runs, from its book.
    fn slot_status(&self) -> Pregnancy {
        let now = self.preg.now;
        let slot = self.slot().cloned().unwrap_or_default();
        let next = slot.clutches.iter().map(|c| c.hatch).min();
        let mut s = Pregnancy {
            source: PregnancySource::Nyamote,
            labor: slot.labor(&self.preg.moves),
            movement: self.preg.moves.movement,
            kicks: self.preg.moves.kicks,
            clutch: slot.clutches.iter().map(|c| c.eggs).fold(0, u8::saturating_add),
            hatch_at: next.map(|t| t / 1000),
            eggs: self.plan().eggs,
            waiting: slot.wait.is_some(),
            wait_until: slot.wait.as_ref().map(|w| w.until / 1000),
            ..Pregnancy::default()
        };
        match &slot.now {
            Some(p) => {
                let week = p.week(now);
                s.pregnant = true;
                s.progress = (p.stage(now) * 100.0).round() as u8;
                s.week10 = Some((week * 10.0) as u16);
                // The picture shows an embryo for each egg, so their number is no surprise.
                s.children = if p.eggs || week >= COUNT_FROM { p.babies } else { 0 };
                s.due_at = p.due().map(|t| t / 1000);
                s.paused = p.paused.is_some();
                s.eggs = p.eggs;
                s.extra = if self.plan().grow_extra { (p.extra(now) * 100.0).round() as u8 } else { 0 };
                // A guess is not for others to see.
                s.play = p.plays.open(&self.plan().join, week, p.labor.is_some()).filter(|_| self.running());
                s.partner = if self.plan().show_partner && !p.guessed { p.partner.clone() } else { None };
            }
            None if s.waiting => {}
            None => s.fertile = Some(self.fertile_now()),
        }
        let worn = self.worn();
        s.kin = tidy(match (&slot.now, slot.past.last()) {
            // While how many is a surprise, only one shows.
            (Some(p), _) => p.kin.of(s.children.max(1), worn),
            (None, Some(p)) if s.labor == BORN && !p.eggs => p.kin.of(p.babies, worn),
            _ => slot.clutches.iter().flat_map(|c| c.kin.of(c.eggs, worn)).take(MAX_KIN).collect(),
        });
        s
    }

    /// What the wearer is now.
    pub(super) fn worn(&self) -> Species {
        self.body().map(Body::kind).unwrap_or_default()
    }

    /// What the panels show for an avatar with the Pregnancy System.
    pub(super) fn preg_status(&self) -> Option<Pregnancy> {
        let stage_name = self.stage_param()?;
        let num = |n: &str| self.avatar_value(n).map(|v| v.as_f32()).filter(|v| v.is_finite());
        // Its own name, or the older one with the other prefix.
        let either = |n: &'static str| num(n).or_else(|| num(&n.replacen("Pregnancy/", "PregnancyOSC/", 1)));
        let int = |n| either(n).map(|v| v.round().clamp(0.0, 255.0) as u8);
        let hidden = num(PREG_HIDE).is_some_and(|v| v != 0.0);
        if self.running() {
            return Some(Pregnancy { hidden, ..self.slot_status() });
        }
        let stage = num(stage_name).unwrap_or(0.0).clamp(0.0, 1.0);
        let companion = self.companion();
        let labor = int(PREG_LABOR).unwrap_or(0).min(4);
        let waiting = either(PREG_WAITING).is_some_and(|v| v != 0.0);
        // The app counts babies from the first second, when the stage still rounds to nothing.
        let babies = int(PREG_BABIES).unwrap_or(0);
        let pregnant = stage >= 0.01 || (companion && babies > 0);
        let week = f64::from(stage) * 40.0;
        Some(Pregnancy {
            pregnant,
            progress: (stage * 100.0).round() as u8,
            children: if pregnant && week >= COUNT_FROM { babies } else { 0 },
            source: if companion { PregnancySource::Companion } else { PregnancySource::Avatar },
            week10: pregnant.then_some((week * 10.0).round() as u16),
            waiting: waiting && !pregnant,
            fertile: if companion && !pregnant && !waiting { int(PREG_FERTILE_LEVEL).map(|v| v.min(3)) } else { None },
            labor,
            extra: (num(PREG_EXTRA).unwrap_or(0.0).clamp(0.0, 1.0) * 100.0).round() as u8,
            movement: int(PREG_MOVEMENT).unwrap_or(0).min(4),
            kicks: self.preg.kicks,
            hidden,
            kin: tidy(vec![self.worn(); usize::from(babies.max(1)).min(MAX_KIN)]),
            ..Pregnancy::default()
        })
    }

    pub(super) fn preg_view(&self) -> PregView {
        if !self.integ.settings.pregnancy_on() {
            return PregView::default();
        }
        let slot = self.slot();
        let past = slot.map(|s| s.past.as_slice()).unwrap_or_default();
        let born = |eggs| past.iter().filter(|p| p.eggs == eggs).map(|p| u32::from(p.babies)).sum();
        let going = slot.is_some_and(|s| s.now.is_some() || s.wait.is_some() || !s.clutches.is_empty());
        PregView {
            system: self.stage_param().is_some(),
            companion: self.companion(),
            running: self.running(),
            buttons: self.avatar_has(PREG_START) && self.avatar_has(PREG_STOP),
            sockets: self.sps.zones.iter().filter(|z| self.counts(z)).count(),
            hiding: self.running() && self.hide_here(),
            asking: self.running() && self.preg.asked.is_some(),
            partner: slot.and_then(|s| s.now.as_ref()?.partner.clone()),
            kin: slot.and_then(|s| Some(s.now.as_ref()?.kin)),
            // Nobody feels it move meanwhile.
            kept: (going && self.plan().run && self.stage_param().is_none() && !self.companion()).then(|| Pregnancy { movement: 0, ..self.slot_status() }),
            times: slot.and_then(|s| s.wait.as_ref()).map_or(0, |w| w.times),
            ml: slot.and_then(|s| s.wait.as_ref()).map_or(0.0, |w| w.ml),
            past: past.iter().rev().take(20).map(Past::brief).collect(),
            births: past.len(),
            babies: born(false),
            eggs: born(true),
            asking_mine: self.preg.more.asked.is_some(),
            trying: self.preg.trial.is_some(),
            can_try: self.can_try(),
            holes: self.holes(),
            mood: if self.running() { self.preg.moves.mood(self.preg.now) } else { Mood::Usual },
            unnamed: slot.and_then(|s| s.now.as_ref()).is_some_and(|p| p.partner.is_none() && !p.people.is_empty()),
            guessed: slot.and_then(|s| s.now.as_ref()).is_some_and(|p| p.guessed),
            others: self.preg.book.others.iter().filter(|o| o.pregnant()).count(),
            fertile_hour: self.fertile_by_hour(self.plan()) == Some(3),
            rev: self.preg.rev,
        }
    }
}

/// Nothing to say when all are humanoid.
fn tidy(kin: Vec<Species>) -> Vec<Species> {
    if kin.iter().all(|k| *k == Species::Humanoid) { Vec::new() } else { kin }
}

/// The wearer starts one themself: whoever is there now could be the other parent.
fn begin(s: &mut Slot, plan: &Plan, week: f64, people: Vec<String>, now: i64, rng: &mut impl Rng) -> Vec<Happened> {
    let happened = s.start(plan, week, None, now, rng);
    if let (Some(_), Some(p)) = (&happened, &mut s.now) {
        p.people = people;
    }
    happened.into_iter().collect()
}

pub(super) fn tell(h: &Happened) -> (&'static str, String) {
    let n = |n: u8, one: &str, many: &str| if n == 1 { format!("One {one}") } else { format!("{n} {many}") };
    match h {
        Happened::Waiting => ("Will it take?", "Nyamote tells you when the wait is over.".into()),
        Happened::Conceived { eggs: true, .. } => ("You're pregnant", "There will be eggs.".into()),
        Happened::Conceived { .. } => ("You're pregnant", "How many is a surprise until week 12.".into()),
        Happened::NotThisTime => ("Not pregnant", "It didn't take this time.".into()),
        Happened::LaborBegan => ("Labor has started", "The first contractions are here.".into()),
        Happened::WaterBroke => ("Your water broke", "It won't be long now.".into()),
        Happened::Born { babies, eggs: true } => ("The eggs are laid", format!("{}, keeping warm.", n(*babies, "egg", "eggs"))),
        Happened::Born { babies, .. } => ("Born", format!("{}. Congratulations!", n(*babies, "baby", "babies"))),
        Happened::TheyConceived => ("It took", "Someone is carrying your baby. The Pregnancy page has more.".into()),
        Happened::TheyDidNot => ("It didn't take", "Nobody got pregnant from you this time.".into()),
        Happened::TheyHad { babies } => ("You're a parent", format!("{} of yours, born just now.", n(*babies, "baby", "babies"))),
        Happened::Hatched { eggs } => ("The eggs hatched", format!("{}.", n(*eggs, "little one", "little ones"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::finish::Guess;
    use crate::engine::tests::{desc_with, ready};
    use crate::integrations::{apps::OtherApps, Event, IntegrationSettings};
    use nyamote_protocol::bridge::BridgeMsg;
    use nyamote_protocol::tuning::Tuning;
    use nyamote_protocol::ParamKind::{self, Bool, Float, Int};
    use std::time::Instant;

    const T0: i64 = 1_800_000_000_000;

    /// What version 1.0.6 of the system puts on an avatar, with an SPS socket.
    const FULL: &[(&str, ParamKind)] = &[
        (VPS_STAGE, Float),
        (PREG_EXTRA, Float),
        (PREG_HIDE, Bool),
        (PREG_SOUNDS, Bool),
        (PREG_ACTIVE, Bool),
        (PREG_HEARTBEAT, Bool),
        (PREG_MOVEMENT, Int),
        (PREG_LABOR, Int),
        (PREG_BABIES, Int),
        (PREG_FERTILE_LEVEL, Int),
        (PREG_WAITING, Bool),
        (PREG_START, Bool),
        (PREG_PAUSE, Bool),
        (PREG_STOP, Bool),
        ("OGB_ENABLED", Bool),
        ("OGB/Orf/Pussy/PenOthers", Float),
        ("OGB/Orf/Anal/PenOthers", Float),
    ];

    fn settings(run: bool) -> IntegrationSettings {
        let mut s = IntegrationSettings::default();
        s.adult.pregnancy.enabled = true;
        s.adult.pregnancy.plan = Plan { run, length_min: 40 * 60, chance: crate::pregnancy::Chance::Always, ..Plan::default() };
        s
    }

    struct Rig {
        e: Engine,
        now: i64,
    }

    impl Rig {
        fn new(run: bool, params: &[(&str, ParamKind)]) -> Self {
            let mut e = ready();
            e.set_vrchat(Vrc::Files);
            e.set_integrations(settings(run));
            e.preg_tick(T0);
            e.on_avatar(desc_with(params));
            let mut r = Self { e, now: T0 };
            r.run(11);
            r
        }

        /// Seconds of ticks, and everything they did.
        fn run(&mut self, secs: i64) -> Vec<Action> {
            (0..secs * 2)
                .flat_map(|_| {
                    let mut out = Vec::new();
                    for _ in 0..10 {
                        self.now += 50;
                        out.extend(self.e.sps_tick(self.now).0);
                    }
                    out.extend(self.e.preg_tick(self.now));
                    out
                })
                .collect()
        }

        fn val(&self, name: &str) -> f32 {
            self.e.avatar_value(name).unwrap().as_f32()
        }

        fn status(&self) -> Pregnancy {
            self.e.status.integrations.pregnancy.clone().unwrap()
        }
    }

    fn writes(out: &[Action], name: &str) -> Vec<f32> {
        out.iter()
            .filter_map(|a| match a {
                Action::Osc(OscOut::Param { name: n, value }) if n == name => Some(value.as_f32()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn off_means_hands_off() {
        let mut r = Rig::new(false, FULL);
        let out = r.run(20);
        assert!(!out.iter().any(|a| matches!(a, Action::Osc(_))), "{out:?}");
        assert_eq!(r.status().source, PregnancySource::Avatar);
        assert!(r.e.preg_command(PregCmd::Start { week: 0.0 }).is_empty());
    }

    #[test]
    fn it_grows_the_belly_and_shows_life() {
        let mut r = Rig::new(true, FULL);
        assert_eq!(r.val(PREG_ACTIVE), 1.0);
        let out = r.run(6);
        let beats = writes(&out, PREG_HEARTBEAT);
        assert!((5..=7).contains(&beats.len()) && beats.windows(2).all(|w| w[0] != w[1]), "{beats:?}");
        assert!(writes(&out, VPS_STAGE).is_empty(), "not pregnant: the menu still works");

        let out = r.e.preg_command(PregCmd::Start { week: 20.0 });
        assert_eq!(writes(&out, VPS_STAGE), [0.5]);
        assert!(out.iter().any(|a| matches!(a, Action::SavePregnancy(_))));
        let s = r.status();
        assert_eq!((s.pregnant, s.progress, s.week10, s.source), (true, 50, Some(200), PregnancySource::Nyamote));
        assert_eq!(s.due_at, Some((r.now + 20 * 3_600_000) / 1000));
        assert!(s.children >= 1 && r.val(PREG_BABIES) >= 1.0);

        // The wearer's menu can't fight it, until it is paused.
        r.e.on_param(VPS_STAGE, Value::Float(0.9));
        r.run(2);
        assert_eq!(r.val(VPS_STAGE), 0.5);
        r.e.on_param(PREG_PAUSE, Value::Bool(true));
        assert!(r.e.slot().unwrap().now.as_ref().unwrap().paused.is_some());
        r.e.on_param(VPS_STAGE, Value::Float(0.9));
        assert!(writes(&r.run(3), VPS_STAGE).is_empty());

        let out = r.e.preg_close();
        assert_eq!(writes(&out, PREG_ACTIVE), [0.0], "the avatar takes over again");
    }

    #[test]
    fn eggs_are_counted_from_the_start_and_babies_are_not() {
        for eggs in [true, false] {
            let mut r = Rig::new(true, FULL);
            let mut s = settings(true);
            s.adult.pregnancy.plan.eggs = eggs;
            r.e.set_integrations(s);
            r.e.preg_command(PregCmd::Start { week: 5.0 });
            r.run(1);
            assert_eq!((r.status().eggs, r.status().children > 0), (eggs, eggs));
        }
    }

    #[test]
    fn the_companion_app_goes_first() {
        let mut r = Rig::new(true, FULL);
        r.e.preg_command(PregCmd::Start { week: 10.0 });
        r.e.on_integration(Event::Apps(OtherApps { pregnancy: true, ..Default::default() }), Instant::now());
        let out = r.run(5);
        assert!(!out.iter().any(|a| matches!(a, Action::Osc(_))), "{out:?}");

        // What it writes is what the panel shows.
        for (n, v) in [
            (VPS_STAGE, Value::Float(1.0)),
            (PREG_BABIES, Value::Int(2)),
            (PREG_LABOR, Value::Int(2)),
            (PREG_EXTRA, Value::Float(0.35)),
            (PREG_MOVEMENT, Value::Int(3)),
        ] {
            r.e.on_param(n, v);
        }
        let s = r.status();
        assert_eq!((s.source, s.children, s.labor, s.extra, s.movement, s.kicks), (PregnancySource::Companion, 2, 2, 35, 3, 1));

        // Its buttons: pressed, then let go. Stop needs a hold.
        assert_eq!(writes(&r.e.preg_command(PregCmd::Stop), PREG_STOP), [1.0]);
        assert!(writes(&r.run(2), PREG_STOP).is_empty());
        assert_eq!(writes(&r.run(1), PREG_STOP), [0.0]);
    }

    #[test]
    fn a_foreign_heartbeat_is_a_companion_too() {
        let mut r = Rig::new(true, FULL);
        assert!(r.e.running());
        for i in 0..4 {
            // Another app's beat, against whatever ours was.
            let v = r.val(PREG_HEARTBEAT) == 0.0;
            r.e.on_param(PREG_HEARTBEAT, Value::Bool(v));
            if i < 3 {
                r.run(1);
            }
        }
        assert!(r.e.companion() && !r.e.running());
        r.run(7);
        assert!(r.e.running(), "it closed: ours again");
    }

    fn change(r: &mut Rig, f: impl Fn(&mut Plan)) {
        let mut s = r.e.integrations().clone();
        f(&mut s.adult.pregnancy.plan);
        r.e.set_integrations(s);
    }

    /// Thrusts into the socket, the last ones faster, then deep and still.
    fn finish_inside(r: &mut Rig) -> Vec<Action> {
        let mut out = Vec::new();
        for ms in std::iter::repeat_n(500, 20).chain(std::iter::repeat_n(250, 16)) {
            for d in [0.9, 0.3] {
                r.e.on_param("OGB/Orf/Pussy/PenOthers", Value::Float(d));
                for _ in 0..ms / 50 {
                    r.now += 50;
                    out.extend(r.e.sps_tick(r.now).0);
                }
                out.extend(r.e.preg_tick(r.now));
            }
        }
        r.e.on_param("OGB/Orf/Pussy/PenOthers", Value::Float(0.9));
        out.extend(r.run(8));
        r.e.on_param("OGB/Orf/Pussy/PenOthers", Value::Float(0.0));
        out.extend(r.run(3));
        out
    }

    #[test]
    fn the_ending_counts_or_asks() {
        let mut r = Rig::new(true, FULL);
        assert_eq!(r.e.preg_view().times, 0);
        finish_inside(&mut r);
        assert!(r.status().waiting);
        assert_eq!(r.e.preg_view().times, 1);
        r.run(60);
        finish_inside(&mut r);
        assert_eq!(r.e.preg_view().times, 2, "another one in the same wait adds up");
        assert!((72.0..=256.0).contains(&r.e.preg_view().ml), "36 to 128 ml each");

        let asks = |out: &[Action]| out.iter().filter(|a| matches!(a, Action::Ui(UiEvent::Came))).count();
        let mut r = Rig::new(true, FULL);
        change(&mut r, |p| p.came = Came::Ask);
        assert_eq!(asks(&finish_inside(&mut r)), 1);
        assert!(r.e.preg_view().asking && !r.status().waiting);
        r.e.preg_command(PregCmd::Came { yes: false, mine: false });
        assert!(!r.e.preg_view().asking && !r.status().waiting);
        r.e.preg_command(PregCmd::Came { yes: true, mine: false });
        assert!(!r.status().waiting, "only an answer to a question");
        r.run(60);
        assert_eq!(asks(&finish_inside(&mut r)), 1);
        r.e.preg_command(PregCmd::Came { yes: true, mine: false });
        assert!(r.status().waiting);

        let mut r = Rig::new(true, FULL);
        change(&mut r, |p| p.came = Came::Ask);
        finish_inside(&mut r);
        r.run(31 * 60);
        assert!(!r.e.preg_view().asking && !r.status().waiting, "no answer doesn't count");

        let mut r = Rig::new(true, FULL);
        change(&mut r, |p| p.came = Came::Param);
        finish_inside(&mut r);
        assert!(!r.status().waiting && !r.e.preg_view().asking);
    }

    #[test]
    fn the_belly_test_shows_and_leaves_nothing() {
        let mut r = Rig::new(true, FULL);
        r.run(20);
        assert!(r.e.preg_view().can_try);
        r.e.preg_command(PregCmd::Trial);
        assert!(r.e.preg_view().trying);
        let out = r.run(4);
        assert!(writes(&out, VPS_STAGE).iter().any(|v| *v > 0.95) && writes(&out, PREG_MOVEMENT).contains(&2.0), "{out:?}");
        assert!(!out.iter().any(|a| matches!(a, Action::Shock { .. } | Action::Toy { .. })));
        assert!(!r.status().pregnant, "panels don't see it");
        r.run(20);
        assert!(!r.e.preg_view().trying);
        assert_eq!((r.val(VPS_STAGE), r.val(PREG_MOVEMENT)), (0.0, 0.0));
        assert!(r.e.preg_book().past.is_empty() && r.e.preg_book().now.is_none());

        r.e.preg_command(PregCmd::Start { week: 20.0 });
        r.e.preg_command(PregCmd::Trial);
        assert!(!r.e.preg_view().trying && r.status().pregnant, "never over a real one");
    }

    #[test]
    fn the_check_says_what_is_wrong() {
        use crate::engine::check::State;
        let find = |r: &Rig, id: &str| r.e.preg_check().into_iter().find(|c| c.id == id).map(|c| c.state);
        let r = Rig::new(true, FULL);
        assert!(!r.e.preg_check().iter().any(|c| c.state == State::Bad), "{:?}", r.e.preg_check());
        assert_eq!((find(&r, "belly"), find(&r, "sockets"), find(&r, "contact")), (Some(State::Ok), Some(State::Ok), Some(State::Off)));
        let mut r = Rig::new(true, &[("Hat", Bool)]);
        assert_eq!(find(&r, "belly"), Some(State::Bad));
        r.e.set_vrchat(Vrc::NotFound);
        assert_eq!(find(&r, "vrchat"), Some(State::Bad));
        assert_eq!(r.e.preg_check().len(), 1, "nothing else can be known");
        let mut r = Rig::new(false, &[(VPS_STAGE, Float), (PREG_HIDE, Bool)]);
        r.e.on_param(PREG_HIDE, Value::Bool(true));
        assert_eq!((find(&r, "runs"), find(&r, "parts"), find(&r, "shown")), (Some(State::Bad), Some(State::Warn), Some(State::Warn)));
    }

    #[test]
    fn who_guessed_right_is_not_named_on_a_stream() {
        use nyamote_protocol::bridge::{PlayAct, ServerMsg};
        let mut r = Rig::new(true, FULL);
        change(&mut r, |p| p.join.guess = true);
        let mut s = r.e.integrations().clone();
        s.stream = crate::integrations::StreamMode::On;
        r.e.set_integrations(s);
        r.e.preg_command(PregCmd::Start { week: 5.0 });
        r.run(1);
        r.e.on_server(ServerMsg::WombPlay { who: "x".into(), name: "Foxy".into(), act: PlayAct::Day { day: 280 } }, Instant::now());
        let out: Vec<_> = r.e.preg_command(PregCmd::Birth).into_iter().chain(r.run(2)).collect();
        let said = out.iter().find_map(|a| if let Action::Ui(UiEvent::Notice { title, body, .. }) = a { (title == "They guessed it").then_some(body) } else { None }).unwrap();
        assert!(!said.contains("Foxy") && said.contains("one of them"), "{said}");
    }

    #[test]
    fn viewers_join_in_and_a_pat_shocks_nobody() {
        use nyamote_protocol::bridge::{PlayAct, ServerMsg};
        let play = |r: &mut Rig, who: &str, act: PlayAct| r.e.on_server(ServerMsg::WombPlay { who: who.into(), name: who.into(), act }, Instant::now());
        let mut r = Rig::new(true, FULL);
        change(&mut r, |p| p.shock.kicks = true);
        r.e.preg_command(PregCmd::Start { week: 5.0 });
        assert!(r.status().play.is_none(), "off until the wearer turns it on");
        assert!(play(&mut r, "x", PlayAct::Pat).is_empty());
        change(&mut r, |p| (p.join.pat, p.join.guess, p.join.vote, p.feel) = (true, true, true, 100));
        r.e.preg_command(PregCmd::Names { names: vec!["Momo".into(), "Kiki".into()] });
        let open = r.status().play.unwrap();
        assert!(open.pat && open.count && open.day && open.names == ["Momo", "Kiki"]);

        r.run(1);
        play(&mut r, "x", PlayAct::Pat);
        assert_eq!(r.status().movement, 1);
        let out = r.run(1);
        assert_eq!(r.val(PREG_MOVEMENT), 1.0);
        assert!(!out.iter().any(|a| matches!(a, Action::Shock { .. } | Action::Toy { .. } | Action::Haptic(_) | Action::Ogb(_))), "{out:?}");
        assert_eq!((r.status().kicks, r.e.preg_view().mood != Mood::Awake), (0, true), "it is no kick, and wakes nobody while kicks shock");

        play(&mut r, "x", PlayAct::Vote { name: "Kiki".into() });
        play(&mut r, "x", PlayAct::Count { n: 8 });
        play(&mut r, "y", PlayAct::Day { day: 280 });
        assert_eq!(r.status().play.map(|p| (p.votes, p.guesses)), Some((vec![0, 1], 2)));
        // Safe Mode stops all of it.
        r.e.set_safe_mode(true);
        play(&mut r, "z", PlayAct::Vote { name: "Momo".into() });
        r.e.set_safe_mode(false);
        assert_eq!(r.status().play.map(|p| p.votes), Some(vec![0, 1]));

        let out = r.e.preg_command(PregCmd::Birth);
        let out: Vec<_> = out.into_iter().chain(r.run(2)).collect();
        assert!(out.iter().any(|a| matches!(a, Action::Ui(UiEvent::Notice { title, body, .. }) if title == "They guessed it" && body.contains("y."))), "{out:?}");
        let b = r.e.preg_book();
        assert_eq!(b.past[0].names, ["Kiki", "Momo"]);
        assert_eq!(b.kids[0].ideas, ["Kiki", "Momo"]);
        assert!(!serde_json::to_string(&r.e.preg.book).unwrap().contains("guesses"), "nobody's guess is kept");
        let id = b.kids[0].kid.id;
        r.e.preg_command(PregCmd::KidName { id, name: "Kiki".into() });
        r.e.preg_command(PregCmd::Cuddle { id });
        let k = r.e.preg_book().kids[0].clone();
        assert_eq!((k.kid.name.as_deref(), k.kid.cuddles, k.ideas.len()), (Some("Kiki"), 1, 0));
    }

    #[test]
    fn the_wearers_own_parameter_counts_at_once() {
        let with: Vec<_> = FULL.iter().copied().chain([("Cum", Bool)]).collect();
        let mut r = Rig::new(true, &with);
        change(&mut r, |p| (p.came, p.came_param) = (Came::Param, "Cum".into()));
        r.e.on_param("Cum", Value::Bool(true));
        r.run(1);
        assert!(!r.status().waiting, "nobody is there");
        r.e.on_param("Cum", Value::Bool(false));
        r.e.on_param("OGB/Orf/Pussy/PenOthers", Value::Float(0.5));
        r.run(2);
        r.e.on_param("Cum", Value::Bool(true));
        assert!(r.status().waiting);
    }

    #[test]
    fn the_speech_test_listens_only_while_someone_is_in() {
        let mut r = Rig::new(true, FULL);
        let told = |out: &[Action]| {
            out.iter().filter_map(|a| if let Action::Speech { settings, near } = a { Some((settings.is_some(), *near)) } else { None }).collect::<Vec<_>>()
        };
        let mut s = r.e.integrations().clone();
        s.adult.pregnancy.speech.enabled = true;
        s.speech.enabled = true;
        r.e.set_integrations(s);
        assert!(told(&r.run(1)).is_empty(), "their group may not");
        r.e.on_server(nyamote_protocol::bridge::ServerMsg::Features { experiment: true }, Instant::now());
        assert_eq!(told(&r.run(1)), [(true, false)]);
        r.e.on_param("OGB/Orf/Pussy/PenOthers", Value::Float(0.5));
        assert_eq!(told(&r.run(5)), [(true, true)]);

        let say = |r: &mut Rig, kind| {
            let ev = SpeechEvent::Heard { kind, phrase: "I came".into(), mic: false };
            r.e.on_integration(Event::Speech(ev), Instant::now());
            r.e.status.integrations.speech.heard[0].outcome == Outcome::Would
        };
        assert!(!say(&mut r, Kind::Close));
        assert!(say(&mut r, Kind::Count));
        assert!(!say(&mut r, Kind::Count), "the same one");
        assert!(!r.status().waiting && !r.e.preg_view().asking, "only a test");

        r.e.on_param("OGB/Orf/Pussy/PenOthers", Value::Float(0.0));
        assert!(told(&r.run(10)).is_empty());
        assert_eq!(told(&r.run(10)), [(true, false)]);
        r.e.on_server(nyamote_protocol::bridge::ServerMsg::Features { experiment: false }, Instant::now());
        assert_eq!(told(&r.run(1)), [(false, false)]);
    }

    fn heard(r: &mut Rig, mic: bool) -> Outcome {
        let ev = SpeechEvent::Heard { kind: Kind::Count, phrase: "I'm cumming".into(), mic };
        r.e.on_integration(Event::Speech(ev), Instant::now());
        r.e.status.integrations.speech.heard[0].outcome
    }

    /// An avatar with a plug and no pregnancy system, in someone.
    fn in_someone(change: impl Fn(&mut IntegrationSettings)) -> Rig {
        let mut r = Rig::new(true, &[("OGB/Pen/Pop/PenOthers", Float), ("OGB/Orf/Hand/PenOthers", Float)]);
        let mut s = r.e.integrations().clone();
        s.speech.enabled = true;
        s.adult.sps.enabled = true;
        s.adult.pregnancy.speech = SpeechSettings { enabled: true, mic: true, plug: true, counts: true, ..Default::default() };
        s.adult.pregnancy.plan.sire = true;
        change(&mut s);
        r.e.set_integrations(s);
        r.e.try_tuning(Some(Tuning { sire: 100, ..Tuning::default() }));
        r.e.on_server(nyamote_protocol::bridge::ServerMsg::Features { experiment: true }, Instant::now());
        r.run(1);
        r.e.on_param("OGB/Pen/Pop/PenOthers", Value::Float(0.6));
        r.run(2);
        r
    }

    fn came(r: &Rig) -> u64 {
        u64::from(r.e.sps_view(r.now).total.came)
    }

    #[test]
    fn the_wearers_own_voice_counts_while_they_are_in_someone() {
        let mut r = in_someone(|_| {});
        assert!(r.e.preg.speech.1, "it listens without a pregnancy system");
        assert_eq!(heard(&mut r, false), Outcome::No, "someone else saying it is only listed");
        assert_eq!((came(&r), r.e.preg_book().others.len()), (0, 0));
        assert_eq!(heard(&mut r, true), Outcome::Counted);
        assert_eq!((came(&r), r.e.preg_book().others.len()), (1, 1));
        assert_eq!(heard(&mut r, true), Outcome::Already);
        r.run(61);
        assert_eq!(heard(&mut r, true), Outcome::Counted);
        assert_eq!(came(&r), 2);

        r.e.on_param("OGB/Pen/Pop/PenOthers", Value::Float(0.0));
        r.run(14);
        assert!(r.e.preg.speech.1);
        r.run(80);
        assert!(!r.e.preg.speech.1);
        assert_eq!(heard(&mut r, true), Outcome::No, "long out");
        assert_eq!(r.e.status.integrations.speech.quiet, Quiet::NoContact);
    }

    #[test]
    fn only_the_wearers_own_voice_starts_the_effect() {
        let on = |r: &Rig| r.e.avatar_value("Cock_Shoot").is_some_and(|v| v.as_f32() > 0.5);
        for counts in [true, false] {
            let mut r = in_someone(|s| (s.adult.sps.effect.on, s.adult.pregnancy.speech.counts) = (true, counts));
            r.e.on_avatar(desc_with(&[("OGB/Pen/Pop/PenOthers", Float), ("Cock_Shoot", nyamote_protocol::value::ParamKind::Bool)]));
            r.run(6);
            r.e.on_param("OGB/Pen/Pop/PenOthers", Value::Float(0.6));
            r.run(1);
            heard(&mut r, false);
            assert!(!on(&r), "someone else said it");
            heard(&mut r, true);
            assert_eq!(on(&r), counts, "only with My voice counts");
            r.run(6);
            assert!(!on(&r));
        }
    }

    #[test]
    fn a_guess_and_the_voice_are_one_time() {
        // The guess first, then the voice, and the other way around.
        for voice_first in [false, true] {
            let mut r = in_someone(|_| {});
            for d in [0.9, 0.3].repeat(16).into_iter().chain([0.9]) {
                r.e.on_param("OGB/Pen/Pop/PenOthers", Value::Float(d));
                r.now += 200;
                r.e.sps_tick(r.now);
            }
            if voice_first {
                assert_eq!(heard(&mut r, true), Outcome::Counted);
            }
            r.run(4);
            r.e.on_param("OGB/Pen/Pop/PenOthers", Value::Float(0.0));
            r.run(3);
            assert_eq!((came(&r), r.e.preg_book().others.len()), (1, 1), "{voice_first}");
            assert_eq!(heard(&mut r, true), Outcome::Already);
        }
    }

    #[test]
    fn the_voice_is_only_a_test_until_it_is_switched_on() {
        let mut r = in_someone(|s| s.adult.pregnancy.speech.counts = false);
        assert_eq!(heard(&mut r, true), Outcome::Would);
        assert_eq!((came(&r), r.e.preg_book().others.len()), (0, 0));

        // Turned on before 0.14, when the question only named sockets.
        let mut r = in_someone(|s| s.adult.pregnancy.speech.plug = false);
        assert!(!r.e.preg.speech.1);
        assert_eq!(r.e.status.integrations.speech.quiet, Quiet::PlugOff);
        assert_eq!(heard(&mut r, true), Outcome::No);
        r.e.on_param("OGB/Pen/Pop/PenOthers", Value::Float(0.0));
        r.e.on_param("OGB/Orf/Hand/PenOthers", Value::Float(0.6));
        r.run(1);
        assert_eq!((r.e.preg.speech.1, r.e.status.integrations.speech.quiet), (false, Quiet::OtherSocket));

        // Without anything to count in.
        let mut r = in_someone(|s| (s.adult.sps.enabled, s.adult.pregnancy.plan.sire) = (false, false));
        assert_eq!(heard(&mut r, true), Outcome::No);
    }

    #[test]
    fn saying_it_answers_the_question() {
        let mut r = in_someone(|s| s.adult.pregnancy.plan.came = Came::Ask);
        r.e.preg.finish_out.said(r.now);
        r.e.preg.more.asked = Some(r.now);
        assert_eq!(heard(&mut r, true), Outcome::Counted);
        assert!(r.e.preg.more.asked.is_none());
        assert_eq!(r.e.preg_book().others.len(), 1);
    }

    #[test]
    fn near_is_not_in_on_newer_sps() {
        let (root, tip) = ("OGB/Orf/Pussy/PenOthersNewRoot", "OGB/Orf/Pussy/PenOthersNewTip");
        let with: Vec<_> = FULL.iter().copied().chain([(root, Float), (tip, Float)]).collect();
        let mut r = Rig::new(true, &with);
        change(&mut r, |p| p.guess = Guess::Hold);
        for (t, len) in [(0.7, 0.2), (0.75, 0.201), (0.8, 0.199), (0.9, 0.2)] {
            r.e.on_param(root, Value::Float(t - len));
            r.e.on_param(tip, Value::Float(t));
            r.run(1);
        }
        r.run(60);
        assert!(!r.status().waiting, "in front of it");
        r.e.on_param(root, Value::Float(0.95));
        r.e.on_param(tip, Value::Float(1.0));
        r.run(25);
        assert!(r.status().waiting);
    }

    #[test]
    fn a_try_on_a_socket_starts_the_wait() {
        let mut r = Rig::new(true, FULL);
        change(&mut r, |p| p.guess = Guess::Hold);
        assert_eq!(r.val("OGB_ENABLED"), 1.0, "SPS reports only when asked");
        r.e.on_param("OGB/Orf/Anal/PenOthers", Value::Float(0.9));
        r.run(30);
        assert!(!r.status().waiting, "that one doesn't count");
        r.e.on_param("OGB/Orf/Pussy/PenOthers", Value::Float(0.6));
        r.run(25);
        let s = r.status();
        assert!(s.waiting && !s.pregnant && s.fertile.is_none());
        assert_eq!((r.val(PREG_WAITING), r.val(PREG_FERTILE_LEVEL)), (1.0, 0.0));
        r.e.preg_command(PregCmd::FindOut);
        assert!(r.status().pregnant);
        assert_eq!(r.val(PREG_WAITING), 0.0);
    }

    #[test]
    fn hidden_in_public_and_back_as_it_was() {
        let mut r = Rig::new(true, FULL);
        let out = r.e.on_instance(Instance::Public);
        assert_eq!(writes(&out, PREG_HIDE), [1.0]);
        assert!(r.status().hidden && r.e.preg_view().hiding);
        r.run(20);
        assert_eq!(r.e.preg.book.follow.hide, None, "our own doing is not remembered");
        assert_eq!(writes(&r.e.on_instance(Instance::Private), PREG_HIDE), [0.0]);

        // Shown in game anyway: it stays shown here.
        r.e.on_instance(Instance::Public);
        r.e.on_param(PREG_HIDE, Value::Bool(false));
        assert!(writes(&r.run(20), PREG_HIDE).is_empty());
        assert!(!r.status().hidden);

        // The wearer's own choice follows them to the next avatar.
        r.e.on_instance(Instance::Private);
        r.e.on_param(PREG_HIDE, Value::Bool(true));
        r.run(3);
        r.e.on_avatar_change("avtr_00000000-0000-0000-0000-000000000002".into());
        r.e.on_param(PREG_HIDE, Value::Bool(false));
        let mut d = desc_with(FULL);
        d.id = Some("avtr_00000000-0000-0000-0000-000000000002".into());
        r.e.on_avatar(d);
        r.run(4);
        assert_eq!(r.val(PREG_HIDE), 1.0);
    }

    #[test]
    fn menu_buttons_start_and_hold_to_stop() {
        let mut r = Rig::new(true, FULL);
        r.e.on_param(PREG_START, Value::Bool(true));
        r.run(1);
        assert!(r.status().pregnant);
        r.e.on_param(PREG_STOP, Value::Bool(true));
        r.run(1);
        r.e.on_param(PREG_STOP, Value::Bool(false));
        r.run(3);
        assert!(r.status().pregnant, "a tap is not a hold");
        r.e.on_param(PREG_STOP, Value::Bool(true));
        r.run(3);
        assert!(!r.status().pregnant);
        assert_eq!(r.val(VPS_STAGE), 0.0);
    }

    #[test]
    fn birth_goes_down_and_lets_go() {
        let mut r = Rig::new(true, FULL);
        r.e.preg_command(PregCmd::Start { week: 40.0 });
        r.e.preg_command(PregCmd::Birth);
        assert_eq!((r.val(PREG_LABOR), r.status().labor), (4.0, 4));
        let out = r.run(14);
        let sizes = writes(&out, VPS_STAGE);
        assert!(sizes.windows(2).all(|w| w[1] <= w[0]) && sizes.last() == Some(&0.0), "{sizes:?}");
        assert_eq!(r.val(PREG_LABOR), 0.0);
        assert_eq!(r.e.preg_view().past.len(), 1);
        r.run(3);
        assert!(writes(&r.run(5), VPS_STAGE).is_empty());
    }

    #[test]
    fn an_old_avatar_starts_one_itself() {
        // The 2.2 package: no app switch, no count, no labor.
        let mut r = Rig::new(true, &[(VPS_STAGE, Float), (PREG_HIDE, Bool), (PREG_MOVEMENT, Int), (VPS_FERTILE, Bool)]);
        r.e.on_param(VPS_STAGE, Value::Float(0.01));
        r.run(1);
        let s = r.status();
        assert!(s.pregnant && s.source == PregnancySource::Nyamote);
        // A newer one leaves that to the app; a stage from its menu is just a stage.
        let mut r = Rig::new(true, FULL);
        r.e.on_param(VPS_STAGE, Value::Float(0.4));
        r.run(1);
        assert!(!r.status().pregnant);
    }

    #[test]
    fn each_avatar_or_all_of_them() {
        let two = "avtr_00000000-0000-0000-0000-000000000002";
        let wear = |r: &mut Rig| {
            r.e.on_avatar_change(two.into());
            r.e.on_avatar(nyamote_protocol::oscquery::AvatarDesc { id: Some(two.into()), ..desc_with(FULL) });
            r.run(1);
        };
        let mut r = Rig::new(true, FULL);
        r.e.preg_command(PregCmd::Start { week: 10.0 });
        wear(&mut r);
        assert_eq!(r.val(VPS_STAGE), 0.25);

        let mut r = Rig::new(true, FULL);
        let mut s = settings(true);
        s.adult.pregnancy.plan.per_avatar = true;
        r.e.set_integrations(s);
        r.e.preg_command(PregCmd::Start { week: 10.0 });
        wear(&mut r);
        assert!(!r.status().pregnant);
    }

    #[test]
    fn the_window_keeps_showing_it_on_other_avatars_and_adds_up_the_births() {
        let mut r = Rig::new(true, FULL);
        r.e.preg_command(PregCmd::Start { week: 0.0 });
        r.e.preg_command(PregCmd::Birth);
        let v = r.e.preg_view();
        assert_eq!((v.births, v.eggs), (1, 0));
        assert_eq!(v.babies, u32::from(v.past[0].babies));
        r.e.preg_command(PregCmd::Start { week: 10.0 });
        assert_eq!(r.e.preg_view().kept, None, "the status has it");
        let two = "avtr_00000000-0000-0000-0000-000000000002";
        r.e.on_avatar_change(two.into());
        r.e.on_avatar(nyamote_protocol::oscquery::AvatarDesc { id: Some(two.into()), ..desc_with(&[("Hat", Bool)]) });
        r.run(1);
        assert_eq!(r.e.preg_status(), None);
        let kept = r.e.preg_view().kept.unwrap();
        assert!(kept.pregnant && kept.week10 == Some(100));
    }

    #[test]
    fn the_other_parent_shows_only_when_asked() {
        let mut r = Rig::new(true, FULL);
        r.e.preg_command(PregCmd::Start { week: 10.0 });
        r.e.preg_command(PregCmd::Partner { name: format!("  Luna\n{}", "x".repeat(99)), born: None });
        assert_eq!(r.status().partner, None);
        assert_eq!(r.e.preg_view().partner.unwrap().chars().count(), nyamote_protocol::bridge::MAX_PARTNER - 2);
        let mut s = settings(true);
        s.adult.pregnancy.plan.show_partner = true;
        r.e.set_integrations(s);
        assert!(r.status().partner.unwrap().starts_with("Luna"));
    }

    #[test]
    fn kicks_reach_the_wearers_toys_under_their_cap() {
        let mut r = Rig::new(true, FULL);
        let mut s = settings(true);
        s.adult.pregnancy.plan.feel = 50;
        s.adult.toys.enabled = true;
        s.adult.toys.max_level = 40;
        r.e.set_integrations(s);
        r.e.on_integration(Event::Toys { source: ToySource::Intiface, toys: vec![crate::engine::integ::vibe("bp:1")] }, Instant::now());
        r.e.preg_command(PregCmd::Start { week: 10.0 });
        let now = r.now;
        r.e.preg.moves.play(3, now);
        let level = |out: &[Action]| {
            out.iter().rev().find_map(|a| if let Action::Toy { level, .. } = a { Some((level * 100.0).round()) } else { None })
        };
        assert_eq!(level(&r.run(1)), Some(20.0));
        assert_eq!(level(&r.run(2)), Some(0.0), "and stop");
        r.e.preg.moves.play(3, r.now);
        r.e.set_safe_mode(true);
        assert_eq!(level(&r.run(1)), None, "never in safety mode");
        r.e.set_safe_mode(false);
        r.run(5);
        // The dashboard's Panic turns the triggers on in the middle of one.
        r.e.preg.moves.play(3, r.now);
        assert_eq!(level(&r.run(1)), Some(20.0));
        r.e.preg.moves.play(3, r.now);
        r.e.on_server(nyamote_protocol::bridge::ServerMsg::Set { name: "Nyamote/Safety/1".into(), value: Value::Bool(true) }, Instant::now());
        assert_eq!(level(&r.run(1)), Some(0.0), "nor with a safety trigger on");
    }

    #[test]
    fn a_kick_ends_when_the_avatar_goes_away_in_the_middle() {
        // The last one is a usual change: the next avatar is there before the next tick.
        let ways: [fn(&mut Rig) -> Vec<Action>; 3] = [
            |r| r.e.on_avatar_unloaded(),
            |r| r.e.on_avatar(desc_with(&[])),
            |r| {
                let mut out = r.e.on_avatar_unloaded();
                out.extend(r.e.on_avatar(desc_with(&[])));
                out
            },
        ];
        for (i, leave) in ways.into_iter().enumerate() {
            let mut r = Rig::new(true, FULL);
            let mut s = settings(true);
            s.adult.pregnancy.plan.feel = 50;
            s.adult.pregnancy.plan.feel_vr = 50;
            s.adult.pregnancy.plan.feel_ogb = 50;
            s.adult.toys.enabled = true;
            s.adult.toys.max_level = 40;
            r.e.set_integrations(s);
            r.e.on_integration(Event::Toys { source: ToySource::Intiface, toys: vec![crate::engine::integ::vibe("bp:1")] }, Instant::now());
            r.e.preg_command(PregCmd::Start { week: 10.0 });
            r.e.preg.moves.play(3, r.now);
            let out = r.run(1);
            assert!(out.iter().any(|a| matches!(a, Action::Toy { level, .. } if *level > 0.0)), "{i}: {out:?}");
            r.e.preg.moves.play(3, r.now);
            let mut out = leave(&mut r);
            r.e.status.vrchat = Vrc::Files;
            out.extend(r.run(1));
            assert!(out.iter().any(|a| matches!(a, Action::Toy { level: 0.0, .. })), "{i}: the toy stops: {out:?}");
            assert!(out.contains(&Action::Haptic(0.0)) && out.contains(&Action::Ogb(0.0)), "{i}: {out:?}");
            assert_eq!(r.e.felt.kick, 0.0, "{i}: the vest too");
        }
    }

    #[test]
    fn the_heartbeat_never_goes_to_the_server() {
        let mut r = Rig::new(false, FULL);
        r.e.on_param(PREG_HEARTBEAT, Value::Bool(true));
        assert!(!matches!(r.e.flush(), Some(Action::Server(BridgeMsg::Params { .. }))));
    }

    fn meet(r: &mut Rig, name: &str, here: bool) {
        r.e.on_people(crate::vrclog::LogEvent::Player { name: name.into(), id: None, here });
    }

    #[test]
    fn who_was_there_can_be_picked_after_the_reveal_and_after_a_restart() {
        let mut r = Rig::new(true, FULL);
        r.e.on_people(crate::vrclog::LogEvent::Me("Me".into()));
        for n in ["Me", "Luna", "ash", "Gone"] {
            meet(&mut r, n, true);
        }
        meet(&mut r, "Gone", false);
        r.run(150);
        finish_inside(&mut r);
        assert!(r.status().waiting);
        assert!(!serde_json::to_string(&(r.e.preg_view(), r.e.preg_book())).unwrap().contains("Luna"), "not before the answer");
        r.e.on_instance(Instance::Private);
        let out = r.e.preg_command(PregCmd::FindOut);
        assert!(out.iter().any(|a| matches!(a, Action::Ui(UiEvent::Notice { title, .. }) if title == "Who was it?")));
        let b = r.e.preg_book().now.unwrap();
        assert_eq!((b.people, b.partner), (vec!["ash".to_owned(), "Luna".into()], None));
        assert!(r.e.preg_view().unnamed);

        // Another run of the bridge, with VRChat closed.
        let book: Book = serde_json::from_str(&serde_json::to_string(&r.e.preg.book).unwrap()).unwrap();
        let mut e = ready();
        e.set_integrations(settings(true));
        e.set_pregnancy_book(book);
        e.preg_tick(r.now + 1000);
        assert_eq!(e.preg_book().now.unwrap().people.len(), 2);
        let out = e.preg_command(PregCmd::Partner { name: "Luna".into(), born: None });
        assert!(out.iter().any(|a| matches!(a, Action::SavePregnancy(_))));
        assert_eq!(e.preg_view().partner.as_deref(), Some("Luna"));
        assert!(!e.preg_view().unnamed);
        assert!(e.preg_book().now.unwrap().people.is_empty(), "picked, so the list is gone");
        // Their names go nowhere but the file.
        assert!(!out.iter().any(|a| matches!(a, Action::Server(_) | Action::Osc(_)) && format!("{a:?}").contains("Luna")));
        // Or they don't know: also gone.
        e.set_pregnancy_book(serde_json::from_str(&serde_json::to_string(&r.e.preg.book).unwrap()).unwrap());
        assert!(e.preg_view().unnamed);
        e.preg_command(PregCmd::Forget { born: None, id: None });
        assert!(e.preg_book().now.unwrap().people.is_empty() && !e.preg_view().unnamed);
    }

    #[test]
    fn alone_with_one_is_a_guess_and_the_switch_saves_nobody() {
        let mut r = Rig::new(true, FULL);
        meet(&mut r, "Luna", true);
        change(&mut r, |p| p.show_partner = true);
        finish_inside(&mut r);
        let out = r.e.preg_command(PregCmd::FindOut);
        assert!(!out.iter().any(|a| matches!(a, Action::Ui(UiEvent::Notice { title, .. }) if title == "Who was it?")));
        assert_eq!((r.e.preg_view().partner.as_deref(), r.e.preg_view().guessed), (Some("Luna"), true));
        assert_eq!(r.status().partner, None, "panels don't see a guess");
        r.e.preg_command(PregCmd::Partner { name: "Luna".into(), born: None });
        assert_eq!((r.status().partner.as_deref(), r.e.preg_view().guessed), (Some("Luna"), false));

        let mut r = Rig::new(true, FULL);
        change(&mut r, |p| p.people = false);
        meet(&mut r, "Luna", true);
        finish_inside(&mut r);
        r.e.preg_command(PregCmd::FindOut);
        assert!(r.e.preg_book().now.unwrap().people.is_empty());
        // Turned on again, nobody from before is known.
        change(&mut r, |p| p.people = true);
        assert!(r.e.company().is_empty());
    }

    #[test]
    fn babies_take_after_either_parent() {
        use Species::{Dragon, Equine};
        let be = |r: &mut Rig, species| {
            let mut s = r.e.integrations().clone();
            s.adult.bodies.insert(crate::engine::tests::AV.into(), Body { species: Some(species), ..Body::default() });
            r.e.set_integrations(s);
        };
        let mut r = Rig::new(true, FULL);
        r.e.try_tuning(Some(Tuning { litter: 8, ..Tuning::default() }));
        r.e.preg_command(PregCmd::Start { week: 20.0 });
        assert!(r.status().kin.is_empty(), "not picked: humanoid");
        be(&mut r, Equine);
        r.run(4);
        let n = usize::from(r.status().children);
        assert_eq!((n >= 7, r.status().kin), (true, vec![Equine; n]), "picked later");
        be(&mut r, Dragon);
        r.run(4);
        assert_eq!(r.status().kin, vec![Equine; n], "it doesn't change with the avatar");
        r.e.preg_command(PregCmd::Kin { own: Some(Equine), other: Some(Dragon) });
        let kin = r.status().kin;
        assert!(kin.len() == n && kin.iter().all(|k| [Equine, Dragon].contains(k)));
        r.e.preg_command(PregCmd::Jump { week: 5.0 });
        assert_eq!(r.status().kin, kin[..1], "how many is still a surprise");

        // Eggs keep it in the nest.
        let mut r = Rig::new(true, FULL);
        be(&mut r, Dragon);
        change(&mut r, |p| p.eggs = true);
        r.e.preg_command(PregCmd::Start { week: 39.0 });
        r.e.preg_command(PregCmd::Birth);
        let s = r.status();
        assert_eq!(s.kin, vec![Dragon; usize::from(s.clutch)]);
    }

    #[test]
    fn my_plug_gets_someone_pregnant() {
        // An avatar without the pregnancy system.
        let mut r = Rig::new(false, &[("OGB/Pen/Dick/PenOthers", Float)]);
        change(&mut r, |p| (p.sire, p.wait_min) = (true, 1));
        r.e.try_tuning(Some(Tuning { sire: 100, ..Tuning::default() }));
        assert_eq!(r.e.sps.zones.len(), 1);
        meet(&mut r, "Luna", true);
        for ms in std::iter::repeat_n(500, 20).chain(std::iter::repeat_n(250, 16)) {
            for d in [0.9, 0.3] {
                r.e.on_param("OGB/Pen/Dick/PenOthers", Value::Float(d));
                for _ in 0..ms / 50 {
                    r.now += 50;
                    r.e.sps_tick(r.now);
                }
                r.e.preg_tick(r.now);
            }
        }
        r.e.on_param("OGB/Pen/Dick/PenOthers", Value::Float(0.9));
        r.run(8);
        r.e.on_param("OGB/Pen/Dick/PenOthers", Value::Float(0.0));
        r.run(3);
        let o = r.e.preg_book().others[0].clone();
        assert!(!o.known && !o.missed && o.babies == 0, "whether it took is still a secret");
        assert_eq!((o.name.as_deref(), o.guessed), (Some("Luna"), true), "who it was is not");
        assert_eq!(r.e.preg_view().others, 0);
        r.run(70);
        let o = r.e.preg_book().others[0].clone();
        assert_eq!((o.known, o.name.as_deref(), o.guessed), (true, Some("Luna"), true));
        assert_eq!(r.e.preg_view().others, 1);
        r.e.preg_command(PregCmd::OtherName { id: o.id, name: "Luna".into() });
        let o = r.e.preg_book().others[0].clone();
        assert!(o.name.as_deref() == Some("Luna") && o.people.is_empty());
        r.e.preg_command(PregCmd::OtherDrop { id: o.id });
        assert!(r.e.preg_book().others.is_empty());
        r.e.preg_command(PregCmd::Sired);
        assert_eq!(r.e.preg_book().others.len(), 1, "or they say so themself");

        // Finding out about one that didn't take: it says so, until the wearer closes it.
        r.e.preg.book.others.clear();
        r.e.try_tuning(Some(Tuning { sire: 0, ..Tuning::default() }));
        r.e.preg_command(PregCmd::Sired);
        let id = r.e.preg_book().others[0].id;
        r.e.preg_command(PregCmd::OtherFindOut { id });
        let o = r.e.preg_book().others[0].clone();
        assert!(o.known && o.missed && o.babies == 0 && o.name.is_none() && o.people.is_empty(), "{o:?}");
        assert_eq!(r.e.preg_view().others, 0);
        r.e.preg_command(PregCmd::OtherDrop { id });
        assert!(r.e.preg_book().others.is_empty());
    }

    #[test]
    fn each_hole_can_count_or_not() {
        let mut r = Rig::new(true, FULL);
        let counts = |r: &Rig| r.e.preg_view().holes.iter().map(|h| (h.name.clone(), h.counts, h.picked)).collect::<Vec<_>>();
        assert_eq!(counts(&r).iter().filter(|h| h.1).count(), 1);
        let id = r.e.avatar.as_ref().unwrap().id.clone();
        change(&mut r, |p| {
            p.holes.insert(id.clone(), [("Pussy".to_owned(), false), ("Anal".to_owned(), true)].into());
        });
        assert!(counts(&r).iter().all(|h| h.2 && h.1 == (h.0 == "Anal")), "{:?}", counts(&r));
        finish_inside(&mut r);
        assert!(!r.status().waiting);
        // Another avatar keeps the usual rule.
        change(&mut r, |p| p.holes = [("avtr_other".to_owned(), [("Pussy".to_owned(), false)].into())].into());
        assert!(counts(&r).iter().all(|h| !h.2));
    }

    #[test]
    fn a_group_of_avatars_shares_one() {
        let two = "avtr_00000000-0000-0000-0000-000000000002";
        let mut r = Rig::new(true, FULL);
        let one = r.e.avatar.as_ref().unwrap().id.clone();
        r.e.preg_command(PregCmd::Start { week: 30.0 });
        change(&mut r, |p| {
            p.groups = vec![crate::pregnancy::Group { id: "7".into(), name: "Foxes".into(), avatars: [(one.clone(), "A".into()), (two.to_owned(), "B".into())].into() }];
        });
        r.run(1);
        assert!(!r.status().pregnant, "the group has its own");
        r.e.preg_command(PregCmd::Start { week: 10.0 });
        r.e.on_avatar_change(two.into());
        r.e.on_avatar(nyamote_protocol::oscquery::AvatarDesc { id: Some(two.into()), ..desc_with(FULL) });
        r.run(1);
        assert_eq!(r.val(VPS_STAGE), 0.25);
        change(&mut r, |p| p.groups.clear());
        r.run(1);
        assert_eq!(r.val(VPS_STAGE), 0.75, "and the shared one is still there");
    }

    fn shocker_settings(kicks: bool, allowed: &[&str]) -> IntegrationSettings {
        use crate::integrations::ShockerCaps;
        let mut s = settings(true);
        s.adult.openshock.enabled = true;
        s.adult.openshock.token = Some("t".into());
        for id in ["sh1", "sh2"] {
            s.adult.openshock.shockers.insert(id.into(), ShockerCaps { max_intensity: 30, max_duration_ms: 700, cooldown_ms: 0, ..ShockerCaps::default() });
        }
        let f = &mut s.adult.pregnancy.plan.shock;
        (f.kicks, f.contractions, f.birth, f.strength, f.ms) = (kicks, kicks, kicks, 60, 2000);
        f.how = nyamote_protocol::bridge::ShockAction::Shock;
        f.shockers = allowed.iter().map(|s| (*s).to_owned()).collect();
        s
    }

    #[test]
    fn kicks_and_births_reach_only_the_picked_shocker_under_its_limits() {
        let shocks = |out: &[Action]| {
            out.iter().filter_map(|a| if let Action::Shock { shocker, intensity, duration_ms, .. } = a { Some((shocker.clone(), *intensity, *duration_ms)) } else { None }).collect::<Vec<_>>()
        };
        let mut r = Rig::new(true, FULL);
        let found = Event::ShockersFound(vec![("sh1".into(), "A".into()), ("sh2".into(), "B".into())]);
        r.e.set_integrations(shocker_settings(true, &["sh1", "gone"]));
        r.e.on_integration(found.clone(), Instant::now());
        r.e.preg_command(PregCmd::Start { week: 10.0 });
        r.run(1);
        r.e.preg.moves.play(1, r.now);
        assert_eq!(shocks(&r.run(1)), [("sh1".to_owned(), 20, 700)], "a third of 60, and no longer than allowed");
        r.run(3);
        r.e.preg.moves.play(3, r.now);
        assert!(shocks(&r.run(1)).is_empty(), "not again so soon");
        r.run(25);
        r.e.preg.moves.play(3, r.now);
        assert_eq!(shocks(&r.run(1)), [("sh1".to_owned(), 30, 700)], "never above the shocker's limit");
        assert_eq!(shocks(&r.e.preg_command(PregCmd::Birth)).len(), 1, "a birth doesn't wait");

        // Every other way to stop it, for a kick and for a birth.
        type Stop = fn(&mut Engine);
        let stops: [Stop; 4] = [
            |e| _ = e.set_safety(2, true),
            |e| _ = e.on_vrchat_safe_mode(true),
            |e| e.set_vrchat(Vrc::NotFound),
            |e| e.panel_lock = true,
        ];
        for (i, stop) in stops.into_iter().enumerate() {
            let mut r = Rig::new(true, FULL);
            r.e.set_integrations(shocker_settings(true, &["sh1"]));
            r.e.on_integration(found.clone(), Instant::now());
            r.e.preg_command(PregCmd::Start { week: 10.0 });
            r.run(1);
            stop(&mut r.e);
            r.e.preg.moves.play(4, r.now);
            let mut out = r.run(1);
            r.e.preg.moves.play(3, r.now);
            out.extend(r.run(1));
            out.extend(r.e.preg_command(PregCmd::Birth));
            assert!(shocks(&out).is_empty(), "stop {i}");
        }

        // Off, nothing picked, or Safety mode: nothing.
        for (s, safe) in [(shocker_settings(false, &["sh1"]), false), (shocker_settings(true, &[]), false), (shocker_settings(true, &["sh1"]), true)] {
            let mut r = Rig::new(true, FULL);
            r.e.set_integrations(s);
            r.e.on_integration(found.clone(), Instant::now());
            r.e.set_safe_mode(safe);
            r.e.preg_command(PregCmd::Start { week: 10.0 });
            r.e.preg.moves.play(3, r.now);
            let mut out = r.run(1);
            out.extend(r.e.preg_command(PregCmd::Birth));
            assert!(shocks(&out).is_empty());
        }
    }

    #[test]
    fn the_chatbox_tells_what_happens_and_the_week() {
        let chats = |out: &[Action]| out.iter().filter_map(|a| if let Action::Osc(OscOut::Chatbox(t)) = a { Some(t.clone()) } else { None }).collect::<Vec<_>>();
        let mut r = Rig::new(true, FULL);
        r.e.preg_command(PregCmd::Start { week: 14.5 });
        assert!(chats(&r.run(90)).is_empty(), "off by default");
        change(&mut r, |p| (p.chat_week, p.chat_every, p.chat_text) = (true, 1, "week {week}, {babies}".into()));
        assert!(chats(&r.run(60)).is_empty(), "the Chatbox integration is off");
        let mut s = r.e.integrations().clone();
        s.chatbox.enabled = true;
        r.e.set_integrations(s);
        let c = chats(&r.run(60));
        assert!(c[0].starts_with("week 14, ") && c.last().unwrap().is_empty(), "{c:?}");
        change(&mut r, |p| (p.chat_week, p.chat_events) = (false, true));
        r.e.preg.moves.play(3, r.now);
        assert_eq!(chats(&r.run(15)), ["♡ A big kick!", ""]);
        // Not where strangers are, and not in Safety mode.
        r.e.on_instance(Instance::Public);
        r.run(60);
        r.e.preg_command(PregCmd::Kick);
        assert!(chats(&r.run(5)).is_empty());
        r.e.on_instance(Instance::Private);
        r.e.set_safe_mode(true);
        r.run(60);
        r.e.preg_command(PregCmd::Kick);
        assert!(chats(&r.run(5)).is_empty());
    }

    #[test]
    fn controllers_and_oscgoesbrrr_feel_it() {
        let mut r = Rig::new(true, FULL);
        change(&mut r, |p| (p.feel_vr, p.feel_ogb) = (50, 80));
        r.e.preg_command(PregCmd::Start { week: 10.0 });
        r.run(1);
        r.e.preg.moves.play(3, r.now);
        let out = r.run(3);
        let vr: Vec<f32> = out.iter().filter_map(|a| if let Action::Haptic(l) = a { Some(*l) } else { None }).collect();
        let ogb: Vec<f32> = out.iter().filter_map(|a| if let Action::Ogb(l) = a { Some(*l) } else { None }).collect();
        assert_eq!(vr, [0.5, 0.0]);
        assert!(ogb.len() >= 2 && ogb[0] == 0.8 && ogb.last() == Some(&0.0), "{ogb:?}");
        r.e.set_safe_mode(true);
        r.e.preg.moves.play(3, r.now);
        assert!(!r.run(2).iter().any(|a| matches!(a, Action::Haptic(_) | Action::Ogb(_))));
    }

    #[test]
    fn the_journal_and_scans() {
        let mut r = Rig::new(true, FULL);
        r.e.preg_command(PregCmd::Start { week: 24.0 });
        let rev = r.e.preg_view().rev;
        r.e.preg_command(PregCmd::Note { text: "Hello you".into(), born: None });
        r.e.preg_command(PregCmd::Scan);
        assert!(r.e.preg_view().rev > rev);
        let b = r.e.preg_book();
        let now = b.now.unwrap();
        assert_eq!((now.scans.len(), now.scans[0].week10), (1, 240));
        assert!(!now.natures.is_empty());
        let mine = now.notes.iter().find(|n| n.text == "Hello you").unwrap().at;
        assert!(b.awards.iter().any(|a| a.id == "scan" && a.at.is_some()));
        r.e.preg_command(PregCmd::Birth);
        let v = r.e.preg_view();
        assert!(v.past[0].diary.notes.is_empty(), "the status stays small");
        let born = v.past[0].born;
        r.e.preg_command(PregCmd::Erase { at: mine, born: Some(born) });
        r.e.preg_command(PregCmd::Note { text: "What a day".into(), born: Some(born) });
        let texts: Vec<_> = r.e.preg_book().past[0].diary.notes.iter().map(|n| n.text.clone()).collect();
        assert!(texts.contains(&"What a day".to_owned()) && !texts.contains(&"Hello you".to_owned()));
        r.e.preg_command(PregCmd::DropPast { born });
        assert!(r.e.preg_book().past.is_empty());
    }

    #[test]
    fn someone_inside_wakes_the_baby() {
        let mut r = Rig::new(true, FULL);
        r.e.preg_command(PregCmd::Start { week: 30.0 });
        r.run(5);
        assert_ne!(r.e.preg_view().mood, Mood::Awake);
        r.e.on_param("OGB/Orf/Pussy/PenOthers", Value::Float(0.6));
        r.run(20);
        assert_eq!(r.e.preg_view().mood, Mood::Awake);
        r.e.on_param("OGB/Orf/Pussy/PenOthers", Value::Float(0.0));
        r.run(11 * 60);
        assert_ne!(r.e.preg_view().mood, Mood::Awake);
    }

    #[test]
    fn names_hide_while_streaming() {
        use crate::integrations::StreamMode;
        let mut r = Rig::new(true, FULL);
        let set = |r: &mut Rig, m| {
            let mut s = r.e.integrations().clone();
            s.stream = m;
            r.e.set_integrations(s);
            r.e.streaming()
        };
        assert!(!r.e.streaming() && set(&mut r, StreamMode::On) && !set(&mut r, StreamMode::Auto));
        r.e.on_integration(Event::Apps(OtherApps { streaming: true, ..Default::default() }), Instant::now());
        assert!(r.e.streaming() && !set(&mut r, StreamMode::Off));
    }
}
