//! Around the pregnancy itself: who was there, someone else carrying the wearer's baby, the journal and
//! its scans, lines in the chatbox, and feeling it on shockers, in SteamVR's controllers and through
//! OscGoesBrrr.

use std::time::{Duration, Instant};

use chrono::{Local, TimeZone, Timelike};
use nyamote_protocol::bridge::{NoticeLevel, PlayAct, Shocker, MAX_PARTNER};
use nyamote_protocol::rules::PREG_HIDE;
use serde::Serialize;

use super::preg::tell;
use super::pregapp::APP;
use super::{Action, Engine, PregCmd, UiEvent, Vrc};
use crate::depth::{Zone, ZoneKind};
use crate::diary::{self, Award, KickHour, Nature, Note, NoteKind, Scan};
use crate::family::{Kid, PersonView, Step};
use crate::finish::{Came, AGAIN};
use crate::integrations::xsoverlay::Topic;
use crate::plays::{pat_ready, Guess, Right};
use crate::pregnancy::{Chance, Happened, Past, Plan};
use crate::species::Species;
use crate::vrclog::LogEvent;

/// Someone who left this long ago may still be the one.
const JUST_LEFT: i64 = 120_000;
/// Someone in for this long wakes the baby; a break this long starts over.
const STIRS: i64 = 15_000;
const STIR_GAP: i64 = 60_000;
/// Deep enough to be noticed in there.
const STIR_DEPTH: f32 = 0.3;
/// Never more often than this, however lively it is.
const SHOCK_GAP: i64 = 20_000;
/// A chatbox line about something that happened stays this long; the week a bit longer.
const SAY_FOR: i64 = 8_000;
const WEEK_FOR: i64 = 12_000;
/// Kicks are told in the chatbox at most this often.
const SAY_KICK: i64 = 60_000;
/// OscGoesBrrr forgets values, so it hears them again.
const OGB_AGAIN: i64 = 1000;
/// Natures show once the wearer had time to get to know them.
const KNOWN_FROM: f64 = 20.0;

/// Someone in the instance.
#[derive(Debug, Clone, PartialEq)]
struct Here {
    name: String,
    left: Option<i64>,
}

#[derive(Debug, Default)]
pub(super) struct More {
    /// VRChat's own Safe Mode is on.
    pub(super) vrc_safe: bool,
    me: Option<String>,
    here: Vec<Here>,
    /// Did the wearer finish in someone? Asked then, with who was there.
    pub asked: Option<i64>,
    asked_who: Vec<String>,
    /// The last time they did: whose it is about, and when. A name can still come.
    sired: Option<(i64, i64)>,
    stirred: i64,
    stirred_at: i64,
    shock_at: i64,
    say: Option<(String, i64)>,
    said_kick: i64,
    vr: f64,
    ogb: (f64, i64),
    pat_at: i64,
}

/// The pregnancy going on, for the window's journal.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NowBook {
    pub began: i64,
    pub length: i64,
    pub week10: u16,
    pub partner: Option<String>,
    pub guessed: bool,
    pub people: Vec<String>,
    pub notes: Vec<Note>,
    /// Empty until the wearer knows them.
    pub natures: Vec<Nature>,
    pub kicks: Vec<u32>,
    pub hours: Vec<KickHour>,
    pub scans: Vec<Scan>,
    /// The wearer's ideas for names, the votes for each, and what viewers guessed.
    pub names: Vec<String>,
    pub votes: Vec<u16>,
    pub guesses: Vec<Guess>,
    /// Who follows it on their own PC.
    pub shared: Vec<String>,
}

/// Someone else with the wearer's baby. Before the wait is over, only that there is a wait and who it was with.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct OtherView {
    pub id: i64,
    pub until: i64,
    pub times: u8,
    pub known: bool,
    /// It didn't take.
    pub missed: bool,
    pub babies: u8,
    pub week10: u16,
    pub due: i64,
    pub born: Option<i64>,
    pub name: Option<String>,
    pub guessed: bool,
    pub people: Vec<String>,
    /// Their own bridge says how it goes.
    pub shared: bool,
    /// Or said so, and not the wearer's chance.
    pub theirs: bool,
    pub paused: bool,
    pub labor: u8,
    pub eggs: bool,
}

/// Everything the Pregnancy page asks for when [`super::PregView::rev`] changed.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PregBook {
    pub now: Option<NowBook>,
    /// Newest first.
    pub past: Vec<Past>,
    pub others: Vec<OtherView>,
    pub awards: Vec<Award>,
    /// The nursery, the youngest first.
    pub kids: Vec<KidView>,
    /// Eggs still keeping warm.
    pub nests: Vec<Nest>,
    pub persons: Vec<PersonView>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct KidView {
    #[serde(flatten)]
    pub kid: Kid,
    pub stages: Vec<Step>,
    pub firsts: Vec<Step>,
    /// Names viewers voted for, the most wanted first.
    pub ideas: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Nest {
    pub laid: i64,
    pub hatch: i64,
    /// What each egg is.
    pub kin: Vec<Species>,
}

/// A socket on the worn avatar, for the picker.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Hole {
    pub name: String,
    pub counts: bool,
    /// The wearer picked it, instead of the usual rule.
    pub picked: bool,
}

fn clean(name: &str) -> Option<String> {
    let name: String = name.chars().filter(|c| !c.is_control()).take(MAX_PARTNER).collect();
    let name = name.trim().to_owned();
    (!name.is_empty()).then_some(name)
}

/// Hour and minute of the wearer's day.
pub(super) fn day_time(ms: i64) -> (u8, u16) {
    Local.timestamp_millis_opt(ms).single().map_or((12, 720), |t| (t.hour() as u8, (t.hour() * 60 + t.minute()) as u16))
}

/// The time left, in words.
fn span(ms: i64) -> String {
    let m = (ms / 60_000).max(0);
    let n = |n: i64, one: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") };
    match m {
        0..=89 => n(m, "minute"),
        90..=2159 => n((m + 30) / 60, "hour"),
        _ => n((m + 720) / 1440, "day"),
    }
}

/// From this week on a hand on the belly gets a kick back.
const FELT_FROM: f64 = 16.0;

impl Engine {
    /// VRChat's Safe Mode went on or off, or VRChat closed.
    pub(super) fn preg_vrc_safe(&mut self, on: bool) {
        self.preg.more.vrc_safe = on;
    }

    /// Names are held at all: the wearer wants them saved, and something here can use them.
    pub fn wants_people(&self) -> bool {
        self.integ.settings.pregnancy_on() && self.plan().people && (self.plan().run || self.plan().sire)
    }

    /// Who comes and goes, from VRChat's log.
    pub fn on_people(&mut self, ev: LogEvent) {
        match ev {
            LogEvent::Left => {
                self.chat_loads(true);
                self.together_moved(true);
            }
            LogEvent::Player { here: true, .. } => {
                self.chat_loads(false);
                self.together_arrived();
            }
            _ => {}
        }
        let now = self.preg.now;
        if !self.wants_people() && !matches!(ev, LogEvent::Me(_)) {
            return self.nobody_here();
        }
        let m = &mut self.preg.more;
        match ev {
            LogEvent::Me(name) => {
                m.here.retain(|h| h.name != name);
                m.me = Some(name);
            }
            LogEvent::Left => m.here.iter_mut().filter(|h| h.left.is_none()).for_each(|h| h.left = Some(now)),
            LogEvent::Player { name, id, here } => {
                if m.me.as_ref() == Some(&name) || (id.is_some() && id == self.status.vrc_user) {
                    return;
                }
                m.here.retain(|h| h.name != name && h.left.is_none_or(|t| now - t < JUST_LEFT));
                m.here.push(Here { name, left: (!here).then_some(now) });
            }
            LogEvent::SafeMode(_) | LogEvent::Joined(_) => {}
        }
    }

    /// After a change of the settings: nothing is held that isn't wanted.
    pub fn forget_company(&mut self) {
        if !self.wants_people() {
            self.nobody_here();
        }
    }

    pub(super) fn nobody_here(&mut self) {
        self.preg.more.here.clear();
    }

    /// Everyone who could be the one, if the wearer wants that saved.
    pub(super) fn company(&self) -> Vec<String> {
        if !self.wants_people() {
            return Vec::new();
        }
        let now = self.preg.now;
        let mut names: Vec<String> = self.preg.more.here.iter().filter(|h| h.left.is_none_or(|t| now - t < JUST_LEFT)).map(|h| h.name.clone()).collect();
        names.sort_by_key(|n| n.to_lowercase());
        names
    }

    /// The wearer's plug in someone else.
    pub(super) fn sires(&self) -> bool {
        self.integ.settings.pregnancy_on() && self.plan().sire
    }

    pub(super) fn sire_watch(&mut self, out: &mut Vec<Action>, now: i64) {
        if !self.sires() {
            return;
        }
        let plan = self.plan().clone();
        // Each cock is a try of its own.
        let mut done = 0;
        for c in &mut self.sps.cocks {
            if c.sire.step(c.depth[1].clamp(0.0, 1.0), &plan, now) {
                done += 1;
                // Nothing comes of it, so the wearer's voice still can.
                if plan.came == Came::Param {
                    c.sire.unused();
                }
            }
        }
        if done == 0 {
            return;
        }
        match plan.came {
            Came::Auto => (0..done).for_each(|_| self.sired(out)),
            // One question at a time.
            Came::Ask if self.preg.more.asked.is_some_and(|t| (0..AGAIN).contains(&(now - t))) => {}
            Came::Ask => {
                self.preg.more.asked_who = self.near_in_them();
                self.preg.more.asked = Some(now);
                out.push(Action::Ui(UiEvent::Came));
                self.push_apps(out);
            }
            Came::Param => {}
        }
    }

    /// They said that they finished in someone: with every cock that is in one, or with this one. True when it counted,
    /// false when it was already.
    pub(super) fn sire_said(&mut self, out: &mut Vec<Action>, now: i64, only: Option<usize>) -> bool {
        if !self.sires() {
            return false;
        }
        // Whoever asks knows that a plug was in someone. When it is none of these, it is one try.
        let all = &mut self.sps.cocks;
        let some = all.iter().any(|c| c.lately(now));
        let new = all.iter_mut().enumerate().filter(|(i, c)| only.map_or(if some { c.lately(now) } else { *i == 0 }, |o| o == *i)).filter_map(|(_, c)| c.sire.said(now).then_some(())).count();
        // Saying it answers the question too.
        if new == 0 && self.preg.more.asked.is_none() {
            return false;
        }
        (0..new.max(1)).for_each(|_| self.sired(out));
        true
    }

    pub(super) fn sired(&mut self, out: &mut Vec<Action>) {
        // Their own bridge told already how this one goes.
        if self.carry_counted(self.preg.now) {
            self.preg.more.asked = None;
            return;
        }
        let who = std::mem::take(&mut self.preg.more.asked_who);
        // They were asked about whoever was there then.
        let people = if self.preg.more.asked.take().is_some() { who } else { self.near_in_them() };
        let (plan, now) = (self.plan().clone(), self.preg.now);
        let own = self.body().and_then(|b| b.species);
        let was: Vec<(i64, u8)> = self.preg.book.others.iter().map(|o| (o.at, o.times)).collect();
        let id = self.preg.book.sire(&plan, own, people, now, &mut rand::thread_rng());
        if let Some(at) = self.preg.book.others.iter().rev().find(|o| !was.contains(&(o.at, o.times))).map(|o| o.at) {
            self.carry_mine(at, now);
        }
        self.preg.more.sired = id.map(|id| (id, now));
        self.preg.dirty = true;
        self.preg_save(out);
        self.push_apps(out);
    }

    /// The avatar of whoever the wearer is in says who that is.
    pub(super) fn sire_named(&mut self, out: &mut Vec<Action>, who: &str) {
        let m = &mut self.preg.more;
        if m.asked.is_some_and(|t| self.preg.now - t < AGAIN) {
            m.asked_who = vec![who.to_owned()];
            return;
        }
        // Once: the next name is about the next time.
        let Some((id, _)) = m.sired.take().filter(|(_, t)| self.preg.now - t < AGAIN) else { return };
        if self.preg.book.sire_named(id, who) {
            self.preg.dirty = true;
            self.preg_save(out);
            self.push_apps(out);
        }
    }

    /// Someone is in while there is a baby: it wakes up.
    pub(super) fn preg_stir(&mut self, depth: f32, now: i64) {
        let m = &mut self.preg.more;
        if depth < STIR_DEPTH {
            if now - m.stirred_at > STIR_GAP {
                m.stirred = 0;
            }
            return;
        }
        m.stirred += (now - m.stirred_at).clamp(0, 1000);
        m.stirred_at = now;
        if m.stirred >= STIRS {
            self.preg.moves.wake(now);
        }
    }

    /// Tell the wearer what happened.
    pub(super) fn announce(&mut self, out: &mut Vec<Action>, happened: Vec<Happened>) {
        for h in happened {
            let (mut title, mut body) = tell(&h);
            if self.robot_words() {
                (title, body) = (super::robot::title(title), super::robot::body(&body));
            }
            self.vr(out, Topic::Pregnancy, 0, title, body.clone());
            self.notice(out, NoticeLevel::Info, title.into(), body);
            let line = match h {
                Happened::Conceived { .. } => "♡ I'm pregnant!",
                Happened::LaborBegan => "♡ Labor has started",
                Happened::WaterBroke => "♡ My water broke",
                Happened::Born { eggs: true, .. } => "♡ The eggs are laid",
                Happened::Born { .. } => "♡ Born!",
                Happened::Hatched { .. } => "♡ The eggs hatched",
                _ => "",
            };
            if matches!(h, Happened::Born { .. }) && self.plan().shock.birth {
                self.own_shock(out, 1.0, true);
            }
            if !line.is_empty() {
                self.preg_say(line);
            }
            match h {
                Happened::Conceived { .. } => self.find_parent(out),
                Happened::TheyConceived => self.find_other_parent(out),
                _ => {}
            }
        }
    }

    /// Just found out: fill in the other parent when it can only be one, else ask the wearer.
    pub(super) fn find_parent(&mut self, out: &mut Vec<Action>) {
        let key = self.slot_key();
        let book = &mut self.preg.book;
        let Some(p) = book.slots.get(&key).and_then(|s| s.now.as_ref()).filter(|p| p.partner.is_none() && !p.people.is_empty()) else { return };
        let guess = book.guess(&p.people);
        let Some(p) = book.slots.get_mut(&key).and_then(|s| s.now.as_mut()) else { return };
        p.guessed = guess.is_some();
        p.partner = guess;
        let ask = !p.guessed;
        self.preg.dirty = true;
        if ask {
            self.ask_parent(out, "Pick the other parent on the Pregnancy page.");
        }
    }

    fn find_other_parent(&mut self, out: &mut Vec<Action>) {
        let book = &mut self.preg.book;
        let mut ask = false;
        for i in 0..book.others.len() {
            let o = &book.others[i];
            if !o.pregnant() || o.asked || o.name.is_some() || o.people.is_empty() {
                continue;
            }
            let guess = book.guess(&o.people);
            let o = &mut book.others[i];
            o.asked = true;
            o.guessed = guess.is_some();
            o.name = guess;
            ask |= !o.guessed;
        }
        self.preg.dirty = true;
        if ask {
            self.ask_parent(out, "Pick who carries your baby on the Pregnancy page.");
        }
    }

    fn ask_parent(&mut self, out: &mut Vec<Action>, body: &str) {
        const TITLE: &str = "Who was it?";
        self.vr(out, Topic::Pregnancy, 0, TITLE, body);
        self.notice(out, NoticeLevel::Info, TITLE.into(), body.into());
    }

    pub(super) fn preg_say(&mut self, line: &str) {
        if self.plan().chat_events {
            let line = if self.robot_words() { super::robot::body(line) } else { line.to_owned() };
            self.preg.more.say = Some((line, self.preg.now + SAY_FOR));
        }
    }

    /// The pregnancy's line in the chatbox now. It goes before the one with the SPS stats.
    pub(super) fn preg_line(&self, now: i64) -> Option<String> {
        let plan = self.plan();
        if !(plan.chat_events || plan.chat_week) || !(self.preg.running || self.follows()) || self.safe_mode || self.preg.loading || self.hide_here() {
            return None;
        }
        if self.avatar_value(PREG_HIDE).is_some_and(|v| v.as_f32() != 0.0) {
            return None;
        }
        if let Some((line, _)) = self.preg.more.say.as_ref().filter(|s| plan.chat_events && now < s.1) {
            return Some(line.clone());
        }
        let p = self.slot()?.now.as_ref().filter(|p| plan.chat_week && p.labor.is_none())?;
        if now.rem_euclid(i64::from(plan.chat_every.clamp(1, 240)) * 60_000) >= WEEK_FOR {
            return None;
        }
        let week = p.week(now);
        let babies = match (p.babies, p.eggs) {
            (n, false) if week < super::preg::COUNT_FROM && n > 0 => "a surprise".to_owned(),
            (1, true) => "one egg".into(),
            (n, true) => format!("{n} eggs"),
            (1, _) => "one baby".into(),
            (n, _) => format!("{n} babies"),
        };
        let babies = if self.robot_words() { super::robot::body(&babies) } else { babies };
        // Not before it is known how fast the app's time goes.
        if !self.preg.running && !self.preg.app.paced && plan.chat_text.contains("{left}") {
            return None;
        }
        let left = p.due().filter(|d| *d > now).map_or_else(|| "no time".into(), |d| span(d - now));
        let line = super::sps::chat_line(&plan.chat_text, &[("week", (week.floor() as u32).to_string()), ("babies", babies), ("left", left)]);
        (!line.trim().is_empty()).then_some(line)
    }

    /// The shockers the wearer picked for this. They count whether viewers may use them or not.
    fn own_shockers(&self) -> Vec<Shocker> {
        let (found, pick) = (&self.status.integrations.shockers_found, &self.plan().shock.shockers);
        self.integ
            .settings
            .all_shockers()
            .into_iter()
            .filter(|s| pick.contains(&s.id))
            .filter(|s| s.id.starts_with(crate::integrations::pishock::PREFIX) || found.iter().any(|(id, _)| *id == s.id))
            .collect()
    }

    /// `share` of the wearer's strength, on every shocker they picked, under that shocker's own limits.
    pub(super) fn own_shock(&mut self, out: &mut Vec<Action>, share: f64, birth: bool) {
        let now = self.preg.now;
        if self.body_quiet() || self.preg.loading || self.status.vrchat == Vrc::NotFound {
            return;
        }
        if !birth && now - self.preg.more.shock_at < SHOCK_GAP {
            return;
        }
        self.preg.more.shock_at = now;
        let (cfg, at) = (self.plan().shock.clone(), Instant::now());
        for caps in self.own_shockers() {
            let gap = Duration::from_millis(caps.cooldown_ms.into());
            if self.integ.last_shock.get(&caps.id).is_some_and(|last| at.saturating_duration_since(*last) < gap) {
                continue;
            }
            self.integ.last_shock.insert(caps.id.clone(), at);
            let intensity = ((f64::from(cfg.strength) * share).round() as u8).clamp(1, caps.max_intensity);
            let duration_ms = super::integ::fit_ms(&caps, cfg.ms);
            out.push(Action::Shock { shocker: caps.id, action: self.rehearse_shock(cfg.how), intensity, duration_ms });
        }
    }

    /// A kick (1–3) or a contraction (4) just began.
    pub(super) fn preg_fresh(&mut self, out: &mut Vec<Action>, movement: u8) {
        let shock = &self.plan().shock;
        let mine = self.running();
        let (kicks, contractions) = (shock.kicks && (mine || shock.app), shock.contractions && (mine || shock.app));
        match movement {
            1..=3 => {
                if kicks {
                    self.own_shock(out, f64::from(movement) / 3.0, false);
                }
                if self.preg.now - self.preg.more.said_kick >= SAY_KICK {
                    self.preg.more.said_kick = self.preg.now;
                    self.preg_say(["♡ A little kick", "♡ A strong kick", "♡ A big kick!"][usize::from(movement) - 1]);
                }
            }
            4 if contractions => {
                let labor = if mine { self.slot().map_or(1, |s| s.labor(&self.preg.moves)) } else { self.app_labor() }.clamp(1, 3);
                self.own_shock(out, f64::from(labor) / 3.0, false);
            }
            _ => {}
        }
    }

    /// A viewer pats the belly, guesses or votes. Every rule is checked again here, on the wearer's PC.
    pub(super) fn on_womb_play(&mut self, who: &str, name: &str, act: &PlayAct) -> Vec<Action> {
        let mut out = Vec::new();
        if !self.devices_allowed() || self.safety != 0 || !self.running() || self.preg.loading {
            return out;
        }
        let (now, join, key) = (self.preg.now, self.plan().join.clone(), self.slot_key());
        // A pat that wakes the baby leads to more kicks. Not when those reach a shocker or a toy.
        let calm = !self.plan().shock.kicks && self.plan().feel == 0 && self.plan().feel_ogb == 0;
        let shows = !self.hide_here() && self.avatar_value(PREG_HIDE).is_none_or(|v| v.as_f32() == 0.0);
        let Some(p) = self.preg.book.slots.get_mut(&key).and_then(|s| s.now.as_mut()) else { return out };
        let Some(open) = p.plays.open(&join, p.week(now), p.labor.is_some()) else { return out };
        let ok = match act {
            PlayAct::Pat => open.pat && shows && pat_ready(self.preg.more.pat_at, now),
            PlayAct::Count { .. } => open.count,
            PlayAct::Day { .. } => open.day,
            PlayAct::Vote { .. } => !open.names.is_empty(),
        };
        if !ok {
            return out;
        }
        if *act == PlayAct::Pat {
            self.preg.more.pat_at = now;
            self.preg.moves.pat(now);
            if calm {
                self.preg.moves.wake(now);
            }
            let name = clean(name).filter(|_| !self.streaming()).unwrap_or_else(|| "Someone".into());
            self.vr(&mut out, Topic::Kicks, 20, "A pat", format!("{name} pats your belly."));
        } else if p.plays.take(who, name, act) {
            self.preg.dirty = true;
            self.preg_save(&mut out);
        }
        self.push_apps(&mut out);
        out
    }

    /// The wearer's VRChat name.
    pub(super) fn my_name(&self) -> Option<&str> {
        self.preg.more.me.as_deref()
    }

    /// Someone's hand on the belly: a little kick back, which reaches no shocker, toy or controller.
    pub(super) fn preg_touched(&mut self, out: &mut Vec<Action>) {
        let now = self.preg.now;
        let shows = !self.hide_here() && self.avatar_value(PREG_HIDE).is_none_or(|v| v.as_f32() == 0.0);
        let far = self.slot().and_then(|s| s.now.as_ref()).is_some_and(|p| p.week(now) >= FELT_FROM);
        if !self.running() || self.preg.loading || !shows || !far || !pat_ready(self.preg.more.pat_at, now) {
            return;
        }
        self.preg.more.pat_at = now;
        if self.preg.moves.pat(now) {
            self.push_apps(out);
        }
    }

    /// The birth settles the guesses. After this nobody's guess is kept.
    pub(super) fn guessed_right(&mut self, out: &mut Vec<Action>, r: &Right) {
        const SHOWN: usize = 5;
        let hide = self.streaming();
        let who = |l: &[String]| {
            if hide {
                return if l.len() == 1 { "one of them".to_owned() } else { format!("{} of them", l.len()) };
            }
            let more = l.len().saturating_sub(SHOWN);
            let names = l.iter().take(SHOWN).cloned().collect::<Vec<_>>().join(", ");
            if more > 0 { format!("{names} and {more} more") } else { names }
        };
        let mut say = Vec::new();
        if !r.count.is_empty() {
            say.push(format!("How many: {}.", who(&r.count)));
        }
        if !r.day.is_empty() {
            say.push(format!("Closest to the day, with {} weeks + {}: {}.", r.closest / 7, r.closest % 7, who(&r.day)));
        }
        let body = say.join(" ");
        self.vr(out, Topic::Pregnancy, 0, "They guessed it", body.clone());
        self.notice(out, NoticeLevel::Info, "They guessed it".into(), body);
    }

    /// The same movement in the SteamVR controllers and in OscGoesBrrr.
    pub(super) fn preg_feel_more(&mut self, out: &mut Vec<Action>, raw: f64) {
        self.felt.kick = raw;
        let now = self.preg.now;
        let share = |p: u8| (raw * f64::from(p.min(100)) / 100.0 * 100.0).round() / 100.0;
        let (vr, ogb) = (share(self.plan().feel_vr), share(self.plan().feel_ogb));
        let m = &mut self.preg.more;
        if m.vr != vr {
            m.vr = vr;
            out.push(Action::Haptic(vr as f32));
        }
        if m.ogb.0 != ogb || (ogb > 0.0 && now - m.ogb.1 >= OGB_AGAIN) {
            m.ogb = (ogb, now);
            out.push(Action::Ogb(ogb as f32));
        }
    }

    /// What needs neither VRChat nor the avatar. `false`: not one of those.
    pub(super) fn book_command(&mut self, cmd: &PregCmd, out: &mut Vec<Action>) -> bool {
        let now = self.preg.now;
        // A past one can also be from another app, or from before it ran.
        let born = match cmd {
            PregCmd::Note { born, .. } | PregCmd::Erase { born, .. } | PregCmd::Partner { born, .. } | PregCmd::Forget { born, .. } => *born,
            PregCmd::DropPast { born } => Some(*born),
            _ => None,
        };
        let has = |k: &String| born.is_some_and(|b| self.preg.book.slots.get(k).is_some_and(|s| s.past.iter().any(|p| p.born == b)));
        let key = [self.own_key(), APP.to_owned()].into_iter().find(has).unwrap_or_else(|| self.slot_key());
        let mut said = Vec::new();
        if let PregCmd::OtherDrop { id } = cmd {
            self.carry_drop(out, *id);
        }
        {
            let book = &mut self.preg.book;
            // A current one, or a past one by its birth.
            let diary = |book: &'_ mut crate::pregnancy::Book, born: Option<i64>, f: &mut dyn FnMut(&mut diary::Diary, f64)| {
                let Some(s) = book.slots.get_mut(&key) else { return };
                match born {
                    None => {
                        if let Some(p) = &mut s.now {
                            let week = p.week(now);
                            f(&mut p.diary, week);
                        }
                    }
                    Some(b) => {
                        if let Some(p) = s.past.iter_mut().find(|p| p.born == b) {
                            let week = f64::from(p.week10) / 10.0;
                            f(&mut p.diary, week);
                        }
                    }
                }
            };
            match cmd {
                PregCmd::Note { text, born } => diary(book, *born, &mut |d, week| d.write(NoteKind::Mine, text, week, now)),
                PregCmd::Erase { at, born } => diary(book, *born, &mut |d, _| d.erase(*at)),
                PregCmd::Scan => {
                    if let Some(p) = book.slots.get_mut(&key).and_then(|s| s.now.as_mut()) {
                        let mut d = std::mem::take(&mut p.diary);
                        d.scan(p, now);
                        p.diary = d;
                    }
                }
                PregCmd::Partner { name, born } => {
                    let name = clean(name);
                    let Some(s) = book.slots.get_mut(&key) else { return true };
                    match born {
                        None => {
                            if let Some(p) = &mut s.now {
                                p.partner = name;
                                p.guessed = false;
                                if let Some(n) = &p.partner {
                                    p.people.clear();
                                    // As the wearer said about them before.
                                    p.kin.other = p.kin.other.or(book.persons.get(n).and_then(|x| x.species));
                                }
                            }
                        }
                        Some(b) => {
                            if let Some(p) = s.past.iter_mut().find(|p| p.born == *b) {
                                p.partner = name;
                                p.guessed = false;
                                if p.partner.is_some() {
                                    p.people.clear();
                                }
                            }
                        }
                    }
                }
                PregCmd::Kin { own, other } => {
                    if let Some(p) = book.slots.get_mut(&key).and_then(|s| s.now.as_mut()) {
                        (p.kin.own, p.kin.other) = (*own, *other);
                        if let Some(name) = p.partner.clone().filter(|_| !p.guessed) {
                            book.person_species(&name, *other);
                        }
                    }
                }
                PregCmd::Forget { born, id } => {
                    if let Some(o) = id.and_then(|id| book.others.iter_mut().find(|o| o.at == id)) {
                        o.people.clear();
                    } else if let (None, Some(s)) = (id, book.slots.get_mut(&key)) {
                        match born {
                            None => s.now.iter_mut().for_each(|p| p.people.clear()),
                            Some(b) => s.past.iter_mut().filter(|p| p.born == *b).for_each(|p| p.people.clear()),
                        }
                    }
                }
                PregCmd::DropPast { born } => {
                    if let Some(s) = book.slots.get_mut(&key) {
                        s.past.retain(|p| p.born != *born);
                    }
                    book.orphan(*born, true);
                }
                PregCmd::OtherName { id, name } => {
                    if let Some(o) = book.others.iter_mut().find(|o| o.at == *id && !o.missed()) {
                        o.name = clean(name);
                        o.guessed = false;
                        // Not guessed or asked again.
                        o.asked = true;
                        if o.name.is_some() {
                            o.people.clear();
                        }
                    }
                }
                PregCmd::OtherDrop { id } => {
                    book.others.retain(|o| o.at != *id);
                    book.orphan(*id, false);
                }
                PregCmd::KidName { id, name } => book.kids.iter_mut().filter(|k| k.id == *id).for_each(|k| k.name = clean(name)),
                PregCmd::KidDrop { id } => book.kids.retain(|k| k.id != *id),
                PregCmd::Cuddle { id } => book.kids.iter_mut().filter(|k| k.id == *id).for_each(|k| k.cuddles = k.cuddles.saturating_add(1)),
                PregCmd::Person { name, species, fav } => {
                    if let Some(p) = clean(name).and_then(|n| book.person(&n)) {
                        (p.species, p.fav) = (*species, *fav);
                    }
                }
                PregCmd::Names { names } => {
                    if let Some(p) = book.slots.get_mut(&key).and_then(|s| s.now.as_mut()) {
                        p.plays.set_names(names);
                    }
                }
                PregCmd::PersonName { name, to } => book.rename(name, clean(to).as_deref()),
                PregCmd::OtherFindOut { id } => {
                    if let Some(o) = book.others.iter_mut().find(|o| o.at == *id && !o.known && !o.live) {
                        o.until = now;
                        said = book.step_others(now);
                    }
                }
                _ => return false,
            }
        }
        self.announce(out, said);
        self.preg.dirty = true;
        self.preg_save(out);
        self.push_apps(out);
        true
    }

    /// New achievements, with the change that earned them.
    pub(super) fn preg_awards(&mut self, out: &mut Vec<Action>) {
        let new = diary::award(&mut self.preg.book, &self.sps.book, self.preg.now);
        let name = diary::award_name;
        let body = match new[..] {
            [] => return,
            [one] => name(one).to_owned(),
            _ => new.iter().map(|id| name(id)).collect::<Vec<_>>().join(", "),
        };
        let title = if new.len() == 1 { "Achievement" } else { "Achievements" };
        self.vr(out, Topic::Pregnancy, 0, title, body.clone());
        self.notice(out, NoticeLevel::Info, title.into(), body);
    }

    pub fn preg_book(&self) -> PregBook {
        let (book, now, slot) = (&self.preg.book, self.preg.now, self.slot());
        PregBook {
            now: slot.and_then(|s| s.now.as_ref()).map(|p| {
                let week = p.week(now);
                NowBook {
                    began: p.began,
                    length: p.length,
                    week10: (week * 10.0) as u16,
                    partner: p.partner.clone(),
                    guessed: p.guessed,
                    people: p.people.clone(),
                    notes: p.diary.notes.clone(),
                    natures: if week >= KNOWN_FROM { p.diary.natures.clone() } else { Vec::new() },
                    kicks: p.diary.kicks.iter().copied().filter(|_| p.diary.total_kicks() > 0).collect(),
                    hours: p.diary.hours.clone(),
                    scans: p.diary.scans.clone(),
                    names: p.plays.names.clone(),
                    votes: p.plays.tally(),
                    guesses: p.plays.guesses.values().cloned().collect(),
                    shared: book.carries.iter().filter(|c| c.since == p.since && !c.state.over()).map(|c| c.name.clone()).collect(),
                }
            }),
            past: self.all_past().into_iter().rev().cloned().collect(),
            others: book
                .others
                .iter()
                .rev()
                .map(|o| {
                    let wait = OtherView {
                        id: o.at,
                        until: o.until,
                        times: o.times,
                        known: o.known,
                        missed: o.missed(),
                        name: o.name.clone(),
                        guessed: o.guessed,
                        people: o.people.clone(),
                        shared: o.live,
                        theirs: o.shared.is_some(),
                        ..OtherView::default()
                    };
                    if !o.known || o.missed() {
                        return wait;
                    }
                    OtherView {
                        babies: if !o.unsure && (o.born.is_some() || o.kin.len() == usize::from(o.babies) || o.week(now) >= super::preg::COUNT_FROM) { o.babies } else { 0 },
                        week10: (o.week(now) * 10.0) as u16,
                        due: o.began() + o.length,
                        paused: o.paused.is_some(),
                        labor: o.labor,
                        eggs: o.eggs,
                        born: o.born,
                        ..wait
                    }
                })
                .collect(),
            awards: diary::awards(book, &self.sps.book, now),
            kids: book
                .kids
                .iter()
                .rev()
                .map(|k| KidView {
                    stages: k.stages(),
                    firsts: k.firsts(),
                    ideas: Some(self.all_past()).and_then(|s| s.into_iter().find(|p| k.mine && k.name.is_none() && p.born == k.from)).map(|p| p.names.clone()).unwrap_or_default(),
                    kid: k.clone(),
                })
                .collect(),
            nests: self.slots_here().flat_map(|s| &s.clutches).map(|c| Nest { laid: c.laid, hatch: c.hatch, kin: c.kin.of(c.eggs, self.worn()) }).collect(),
            persons: book.people(),
        }
    }

    /// The wearer's pick for this socket on this avatar, if there is one.
    pub(super) fn hole_pick(&self, z: &Zone) -> Option<bool> {
        self.plan().holes.get(&self.avatar.as_ref()?.id)?.get(&z.name).copied()
    }

    pub(super) fn holes(&self) -> Vec<Hole> {
        self.sps
            .zones
            .iter()
            .filter(|z| z.kind == ZoneKind::Socket)
            .map(|z| Hole { name: z.name.clone(), counts: self.counts(z), picked: self.hole_pick(z).is_some() })
            .collect()
    }

    /// How fertile the wearer is by the hours they picked, when they picked some.
    pub(super) fn fertile_by_hour(&self, plan: &Plan) -> Option<u8> {
        (plan.chance == Chance::Hours).then(|| if plan.fertile_at(day_time(self.preg.now).1) { 3 } else { 0 })
    }
}
