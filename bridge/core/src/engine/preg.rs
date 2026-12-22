//! Pregnancy on an avatar with the VRChat Pregnancy System. While its companion app runs, Nyamote only
//! reads what that app writes, and can press its Start, Pause and Stop. Without it, and if the wearer
//! wants, the bridge runs the pregnancy itself (see [`crate::pregnancy`]) and writes the same
//! parameters. Never both: two apps writing one belly would fight.

use std::collections::BTreeMap;

use nyamote_protocol::bridge::{NoticeLevel, Pregnancy, PregnancySource, MAX_PARTNER};
use nyamote_protocol::rules::*;
use nyamote_protocol::{cycle, Value};
use serde::{Deserialize, Serialize};

use super::{Action, Engine, OscOut, Vrc};
use crate::integrations::ToySource;
use crate::pregnancy::{vaginal, Book, Happened, Moves, Now, Past, Plan, Slot, Tries, LABOR_FROM};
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
const COUNT_FROM: f64 = 12.0;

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
    Hatch,
    Partner { name: String },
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
    pub partner: Option<String>,
    pub past: Vec<Past>,
}

#[derive(Debug, Default)]
pub(super) struct Preg {
    pub book: Book,
    moves: Moves,
    tries: Tries,
    now: i64,
    beat: bool,
    beat_at: i64,
    /// Beats that were not ours.
    foreign: Vec<i64>,
    running: bool,
    /// What we last wrote on this avatar.
    sent: BTreeMap<&'static str, Value>,
    stage_at: i64,
    loading: bool,
    loaded_at: i64,
    loaded: Option<String>,
    resent: usize,
    instance: Option<Instance>,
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
    felt: f64,
    dirty: bool,
}

fn on(v: Option<Value>) -> bool {
    v.is_some_and(|v| v.as_f32() != 0.0)
}

impl Engine {
    pub fn set_pregnancy_book(&mut self, book: Book) {
        self.preg.book = book;
    }

    fn plan(&self) -> &Plan {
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

    fn running(&self) -> bool {
        self.integ.settings.pregnancy_on() && self.plan().run && self.stage_param().is_some() && !self.companion()
    }

    fn slot_key(&self) -> String {
        match &self.avatar {
            Some(a) if self.plan().per_avatar => a.id.clone(),
            _ => String::new(),
        }
    }

    fn slot(&self) -> Option<&Slot> {
        self.preg.book.slots.get(&self.slot_key())
    }

    /// How fertile the wearer's Nyamote cycle says they are. Without a cycle: medium.
    fn fertile_now(&self) -> u8 {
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
        p.tries = Tries::default();
        // The birth was the other avatar's.
        p.moves.birth = None;
    }

    pub(super) fn preg_loaded(&mut self) {
        let id = self.avatar.as_ref().map(|a| a.id.clone());
        if self.preg.loading || self.preg.loaded != id {
            let p = &mut self.preg;
            (p.loading, p.loaded, p.loaded_at, p.resent) = (false, id, p.now, 0);
            p.sent.clear();
            p.running = false;
        }
    }

    /// The instance VRChat joined, from its log.
    pub fn on_instance(&mut self, i: Instance) -> Vec<Action> {
        self.preg.instance = Some(i);
        self.preg.shown_here = false;
        let mut out = Vec::new();
        self.preg_hide(&mut out, false);
        self.push_apps(&mut out);
        out
    }

    fn hide_here(&self) -> bool {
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
                    self.with_slot(out, |s, plan, _, now, rng| s.start(plan, 0.0, None, now, rng).into_iter().collect());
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
        let p = &mut self.preg;
        let slot = p.book.slots.entry(key).or_default();
        let before = slot.clone();
        let happened = f(slot, &plan, &mut p.moves, p.now, &mut rand::thread_rng());
        // Time spent in labor changes twice a second; it is saved with the next real change.
        let labor_only = |s: &Slot| {
            let mut s = s.clone();
            if let Some(l) = s.now.as_mut().and_then(|n| n.labor.as_mut()) {
                l.done = l.done / 60_000 * 60_000;
            }
            s
        };
        p.dirty |= labor_only(slot) != labor_only(&before);
        for h in happened {
            let (title, body) = tell(&h);
            self.notice(out, NoticeLevel::Info, title.into(), body);
        }
    }

    /// The wearer pressed something in the window.
    pub fn preg_command(&mut self, cmd: PregCmd) -> Vec<Action> {
        let mut out = Vec::new();
        if !self.integ.settings.pregnancy_on() {
            return out;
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
            PregCmd::Partner { name } => {
                let name: String = name.chars().filter(|c| !c.is_control()).take(MAX_PARTNER).collect();
                let name = name.trim().to_owned();
                self.with_slot(&mut out, |s, _, _, _, _| {
                    if let Some(p) = &mut s.now {
                        p.partner = (!name.is_empty()).then_some(name);
                    }
                    Vec::new()
                });
            }
            cmd => self.with_slot(&mut out, |s, plan, m, now, rng| match cmd {
                PregCmd::Start { week } => s.start(plan, if week.is_finite() { week } else { 0.0 }, None, now, rng).into_iter().collect(),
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
                PregCmd::Labor => s.begin_labor(plan, rng).into_iter().collect(),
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
        let running = self.running();
        if !running {
            if std::mem::replace(&mut self.preg.running, false) {
                self.preg_release(&mut out);
                self.preg_feel(&mut out);
            }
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
                late.then(|| s.begin_labor(plan, rng)).flatten().into_iter().collect()
            });
        }

        // A try on a socket.
        if self.plan().sps {
            for flag in ["OGB_ENABLED", "OGB/Enabled"] {
                if self.avatar_has(flag) && !on(self.avatar_value(flag)) {
                    self.preg_write(&mut out, flag, Value::Bool(true), true);
                }
            }
            let depth = self.deepest();
            let plan = self.plan().clone();
            if self.preg.tries.step(depth, &plan, now, dt) {
                let fertile = self.fertile_now();
                self.with_slot(&mut out, |s, plan, _, now, rng| s.try_now(plan, fertile, now, rng).into_iter().collect());
            }
        }

        let hidden = on(self.avatar_value(PREG_HIDE)) || self.preg.loading;
        let public = self.hide_here();
        let step = Now {
            ms: now,
            dt,
            labor_ok: self.status.vrchat != Vrc::NotFound && !self.preg.loading && !public && !on(self.avatar_value("AFK")),
            kicks_ok: !hidden,
        };
        self.with_slot(&mut out, |s, plan, m, _, rng| s.step(plan, m, step, rng));
        self.preg_drive(&mut out);
        self.preg_feel(&mut out);
        self.preg_save(&mut out);
        self.push_apps(&mut out);
        out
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

        // Paused: the belly is the wearer's to set in game.
        let size = match (&slot.now, deflating) {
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
            self.preg_write(out, PREG_EXTRA, r(extra), false);
            // Flat again and loaded: leave it to the avatar's menu from now on.
            if stage == 0.0 && slot.now.is_none() && slot.wait.is_none() && deflating.is_none() && now - self.preg.loaded_at > RESEND[1] {
                self.preg.book.grown.remove(&id);
                self.preg.dirty = true;
            }
        }
        let babies = slot.now.as_ref().map_or(0, |p| p.babies);
        let fertile = if slot.now.is_some() || slot.wait.is_some() { 0 } else { self.fertile_now() };
        let movement = self.preg.moves.movement;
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

    fn preg_save(&mut self, out: &mut Vec<Action>) {
        if std::mem::take(&mut self.preg.dirty) {
            out.push(Action::SavePregnancy(Box::new(self.preg.book.clone())));
        }
    }

    /// Kicks and contractions on the wearer's own toys, over whatever a viewer set, under the wearer's cap.
    fn preg_feel(&mut self, out: &mut Vec<Action>) {
        let share = f64::from(self.plan().feel.min(100)) / 100.0;
        let live = self.preg.running && !self.safe_mode && !self.panel_lock;
        let level = if live { self.preg.moves.feel(self.preg.now) * share } else { 0.0 };
        if (level - self.preg.felt).abs() < 0.02 && (level != 0.0 || self.preg.felt == 0.0) {
            return;
        }
        self.preg.felt = level;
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

    /// Sockets that count, by name.
    fn sockets(&self) -> Vec<String> {
        let Some(a) = &self.avatar else { return Vec::new() };
        let any = self.plan().any_socket;
        let mut out: Vec<String> = a
            .params
            .keys()
            .filter_map(|n| n.strip_prefix("OGB/Orf/").or_else(|| n.strip_prefix("OGB/Socket/")))
            .filter_map(|n| n.split_once('/').map(|(s, _)| s.to_owned()))
            .filter(|s| any || vaginal(s))
            .collect();
        out.sort();
        out.dedup();
        out
    }

    /// How deep someone else is now, 0..1, in the deepest socket that counts.
    fn deepest(&self) -> f32 {
        let get = |n: String| self.avatar_value(&n).map(|v| v.as_f32()).filter(|v| v.is_finite());
        self.sockets()
            .iter()
            .map(|s| {
                let old = ["PenOthersNewRoot", "PenOthers", "PenOthersNewTip"]
                    .iter()
                    .find(|c| self.avatar_has(&format!("OGB/Orf/{s}/{c}")))
                    .and_then(|c| get(format!("OGB/Orf/{s}/{c}")));
                if let Some(d) = old {
                    return d;
                }
                // SPS3 has no ready depth: how far the tip still is, against the plug's length.
                let base = format!("OGB/Socket/{s}/DepthOthers");
                if get(base.clone()).unwrap_or(0.0) <= 0.0 {
                    return 0.0;
                }
                let len = get(format!("{base}_SenderLossyScaleZ")).filter(|l| *l > 0.01).unwrap_or(0.16);
                get(format!("{base}_PointSeparation")).map_or(0.0, |gap| 1.0 - gap / len)
            })
            .fold(0.0, f32::max)
            .clamp(0.0, 1.0)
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
                hidden,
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
                    s.children = if week >= COUNT_FROM { p.babies } else { 0 };
                    s.due_at = p.due().map(|t| t / 1000);
                    s.paused = p.paused.is_some();
                    s.eggs = p.eggs;
                    s.extra = if self.plan().grow_extra { (p.extra(now) * 100.0).round() as u8 } else { 0 };
                    s.partner = if self.plan().show_partner { p.partner.clone() } else { None };
                }
                None if s.waiting => {}
                None => s.fertile = Some(self.fertile_now()),
            }
            return Some(s);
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
            ..Pregnancy::default()
        })
    }

    pub(super) fn preg_view(&self) -> PregView {
        if !self.integ.settings.pregnancy_on() {
            return PregView::default();
        }
        let slot = self.slot();
        PregView {
            system: self.stage_param().is_some(),
            companion: self.companion(),
            running: self.running(),
            buttons: self.avatar_has(PREG_START) && self.avatar_has(PREG_STOP),
            sockets: self.sockets().len(),
            hiding: self.running() && self.hide_here(),
            partner: slot.and_then(|s| s.now.as_ref()?.partner.clone()),
            past: slot.map(|s| s.past.iter().rev().take(20).cloned().collect()).unwrap_or_default(),
        }
    }
}

fn tell(h: &Happened) -> (&'static str, String) {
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
        Happened::Hatched { eggs } => ("The eggs hatched", format!("{}.", n(*eggs, "little one", "little ones"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tests::{desc_with, ready};
    use crate::integrations::{apps::OtherApps, Event, IntegrationSettings};
    use nyamote_protocol::bridge::BridgeMsg;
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
                    self.now += 500;
                    self.e.preg_tick(self.now)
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

    #[test]
    fn a_try_on_a_socket_starts_the_wait() {
        let mut r = Rig::new(true, FULL);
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
    fn the_other_parent_shows_only_when_asked() {
        let mut r = Rig::new(true, FULL);
        r.e.preg_command(PregCmd::Start { week: 10.0 });
        r.e.preg_command(PregCmd::Partner { name: format!("  Luna\n{}", "x".repeat(99)) });
        assert_eq!(r.status().partner, None);
        assert_eq!(r.e.preg_view().partner.unwrap().chars().count(), MAX_PARTNER - 2);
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
    }

    #[test]
    fn the_heartbeat_never_goes_to_the_server() {
        let mut r = Rig::new(false, FULL);
        r.e.on_param(PREG_HEARTBEAT, Value::Bool(true));
        assert!(!matches!(r.e.flush(), Some(Action::Server(BridgeMsg::Params { .. }))));
    }
}
