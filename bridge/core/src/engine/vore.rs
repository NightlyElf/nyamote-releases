//! Vore: moves the wearer's own sliders while someone is inside, takes what viewers ask for, and tells the
//! panels who is in there. Names stay on this PC.

use std::collections::{BTreeMap, HashMap};

use nyamote_protocol::bridge::{BridgeMsg, VoreGuest, VoreKind, VoreStage, VoreStatus, MAX_VORE};
use nyamote_protocol::rules::{is_reserved, PREG_EXTRA};
use nyamote_protocol::value::{ParamKind, Value};
use rand::Rng;
use serde::{Deserialize, Serialize};

mod eaten;
pub(super) mod known;
mod open;

use super::cum::plain;
use super::sps::chat_line;
use super::{Action, Engine, OscOut, UiEvent};
use crate::depth::{Zone, ZoneKind};
use crate::shape::Part;
use crate::integrations::xsoverlay::Topic;
use crate::vore::{self, clean_name, own, Book, Past, PastTrip, Prey, Sum, VoreSettings, AWARDS, STRUGGLE_MS};

/// The sliders move this often at most.
const MOVE_EVERY: i64 = 100;
/// The most a size changes in a second, so letting someone out is seen.
const SPEED: f64 = 0.5;
/// A struggle moves another system's own slider this many times as far as a size.
const SHAKE: f64 = 3.0;
/// A slider that is this close is there. VRChat syncs in steps of about 0.008.
const NEAR: f32 = 0.004;
/// One for each of [`VoreKind::ALL`].
const KINDS: usize = VoreKind::ALL.len();
/// Set once more this long after the avatar loaded, for what VRChat missed.
const RESEND: [i64; 2] = [3_000, 10_000];
/// What an avatar reports this soon after it loaded is not someone going in.
const LOAD_GRACE: i64 = 5_000;
const SENSOR_GAP: i64 = 10_000;
/// All the way on the plug, for this long. They have to leave before it can happen again.
const PLUG_DEEP: f32 = 0.9;
const PLUG_OUT: f32 = 0.2;
const PLUG_MS: i64 = 3_000;
/// By themselves, between these.
const STRUGGLE_EVERY: std::ops::Range<i64> = 20_000..90_000;
/// Viewers' struggles, all together.
const STRUGGLE_GAP: i64 = 2_000;
/// Nobody answered: no.
const ASK_FOR: i64 = 120_000;
const MAX_ASKS: usize = 10;
/// Someone who heard no can ask again after this.
const ASK_AGAIN: i64 = 300_000;
const SEND_EVERY: i64 = 1_000;

/// What the wearer does in the window.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum VoreCmd {
    Eat { kind: VoreKind, #[serde(default)] name: String },
    Out { id: u32 },
    OutAll,
    /// It never happened.
    Undo { id: u32 },
    /// Start now, when digestion is on.
    Digest { id: u32 },
    Name { id: u32, name: String },
    /// The wearer got eaten, is out again, or it never happened.
    In { #[serde(default)] name: String, #[serde(default)] kind: Option<VoreKind> },
    Left,
    /// It ended with them digested.
    Melted,
    NotIn,
    /// Who has them.
    By { name: String },
    /// Where they are.
    Where { kind: Option<VoreKind> },
    /// Try it.
    Struggle,
    /// The wearer struggles in whoever has them, when their avatar hears that.
    Squirm,
    /// To a viewer who asked.
    Answer { who: String, yes: bool },
    /// Don't wait for them any more.
    Close { who: String },
    /// Forget everything that is over.
    Reset,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct VoreWay {
    pub kind: VoreKind,
    /// The slider that moves on this avatar.
    pub slider: Option<String>,
    /// How big it is now, in percent.
    pub size: u8,
    /// What eats someone, and what is told that someone is inside: picked, or our own on this avatar.
    pub sensor: Option<String>,
    /// The system whose seats eat someone, instead of a sensor.
    pub system: Option<&'static str>,
    pub tell: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct VoreIn {
    pub id: u32,
    pub name: String,
    pub kind: VoreKind,
    pub stage: VoreStage,
    pub pct: u8,
    pub at: i64,
    pub struggles: u32,
    /// They asked from a panel.
    pub viewer: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct VoreAsk {
    pub who: String,
    pub name: String,
    pub kind: VoreKind,
    #[serde(skip)]
    at: i64,
}

/// Someone whose seat is open.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct VoreWait {
    pub who: String,
    pub name: String,
    pub kind: VoreKind,
}

/// What the window shows live.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct VoreLive {
    /// The kinds that are on.
    pub ways: Vec<VoreWay>,
    pub inside: Vec<VoreIn>,
    pub asks: Vec<VoreAsk>,
    pub waits: Vec<VoreWait>,
    /// This avatar has a seat that we can open.
    pub opens: bool,
    /// PreyThing is there to show digestion.
    pub shows: bool,
    /// How many times the wearer still comes three times as much.
    pub boost: u32,
    /// The wearer is inside someone.
    pub me: Option<vore::Trip>,
    /// The sensor on this avatar that says so.
    pub me_sensor: Option<String>,
    /// The vore systems on this avatar, also for the kinds that are off.
    pub found: super::systems::VoreFound,
    /// Goes up when the book changed.
    pub rev: u32,
}

/// Everything else on the Vore page.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct VoreBook {
    /// The newest first.
    pub past: Vec<Past>,
    pub sums: BTreeMap<VoreKind, Sum>,
    pub total: Sum,
    pub most: u32,
    /// The wearer inside others, the newest first.
    pub me_past: Vec<PastTrip>,
    pub me_sum: Sum,
    pub awards: Vec<VoreAward>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct VoreAward {
    pub id: &'static str,
    pub name: &'static str,
    pub hint: &'static str,
    /// When; `None`: not yet.
    pub at: Option<i64>,
    /// How far, for the ones that count something.
    pub step: Option<crate::diary::Step>,
}

#[derive(Debug, Default)]
pub(super) struct Vore {
    found: super::systems::VoreFound,
    pub(super) book: Book,
    pub live: VoreLive,
    /// The slider of each kind on the avatar worn now, in [`VoreKind::ALL`] order.
    sliders: [Option<String>; KINDS],
    sensors: [Option<String>; KINDS],
    tells: [Option<(String, ParamKind)>; KINDS],
    /// Where someone can be, in another system on this avatar.
    seats: Vec<known::Seat>,
    /// Killer Kobold's Vore System on this avatar: its toggles for squirming and churning.
    squirm: Option<String>,
    churn: Option<String>,
    /// And what lets someone in there, when `Prey` says they are.
    kobold: Vec<String>,
    /// Viewers whose seat is open, and the switches we turned on for them.
    waits: Vec<open::Wait>,
    opened: Vec<open::Opened>,
    /// What we told that isn't zero, to take it back.
    told: BTreeMap<String, ParamKind>,
    eaten: eaten::Eaten,
    /// Someone gets out: the last one, or everyone.
    freed: Vec<(VoreKind, bool)>,
    /// How big each is now, on its way to where it should be.
    size: [f64; KINDS],
    /// When each last began to struggle.
    shook: [i64; KINDS],
    /// For the vest, 0 to 1.
    pub felt: f64,
    next_struggle: i64,
    viewer_struggle: i64,
    asks: Vec<VoreAsk>,
    refused: HashMap<String, i64>,
    /// Sensors that went on since the last tick.
    bitten: Vec<VoreKind>,
    bitten_at: i64,
    /// Someone is all the way on the plug since then.
    plug_since: Option<i64>,
    /// They have to leave first.
    plug_done: bool,
    now: i64,
    /// `None`: it loaded since the last tick.
    loaded_at: Option<i64>,
    resent: usize,
    moved_at: i64,
    /// Sliders the server has not heard of since they moved.
    untold: Vec<String>,
    /// The extra belly a pregnancy wants, under ours.
    extra: f32,
    sent: Option<VoreStatus>,
    sent_at: i64,
}

fn at(kind: VoreKind) -> usize {
    VoreKind::ALL.iter().position(|k| *k == kind).unwrap_or(0)
}

fn part(kind: VoreKind) -> &'static str {
    match kind {
        VoreKind::Oral => "belly",
        VoreKind::Cock => "balls",
        VoreKind::Breast => "breasts",
        VoreKind::Anal => "butt",
    }
}

fn percent(p: f64) -> u8 {
    (p * 100.0).round().clamp(0.0, 100.0) as u8
}

/// In steps, so the window isn't drawn anew for every percent.
fn fives(p: f64) -> u8 {
    percent(p) / 5 * 5
}

fn time(ms: i64) -> String {
    let m = (ms / 60_000).max(0);
    if m < 60 { format!("{m} min") } else { format!("{} h {} min", m / 60, m % 60) }
}

impl Engine {
    /// Everyone kept so far, from the file.
    pub fn set_vore_book(&mut self, book: Book) {
        self.vore.book = book;
    }

    fn vore_cfg(&self) -> &VoreSettings {
        &self.integ.settings.adult.vore
    }

    pub fn vore_book(&self) -> VoreBook {
        let b = &self.vore.book;
        VoreBook {
            past: b.past.iter().rev().cloned().collect(),
            sums: b.sums.clone(),
            total: b.total(),
            most: b.most,
            me_past: b.me_past.iter().rev().cloned().collect(),
            me_sum: b.me_sum,
            awards: AWARDS.iter().map(|a| VoreAward { id: a.id, name: a.name, hint: a.hint, at: b.awards.get(a.id).copied(), step: a.step(b, self.vore.now) }).collect(),
        }
    }

    pub(super) fn vore_wants_zones(&self) -> bool {
        self.vore_cfg().on(VoreKind::Cock) && self.vore_cfg().cock.sps
    }

    /// The avatar or the settings changed: which sliders are there now.
    pub(super) fn refresh_vore(&mut self) {
        let cfg = self.vore_cfg().clone();
        // By its name, or without the number VRCFury puts in front, which changes with uploads.
        let named = |n: &str| {
            let params = &self.avatar.as_ref()?.params;
            params.get(n).or_else(|| params.values().find(|p| plain(&p.name) == plain(n)))
        };
        fn params(a: &super::Avatar) -> impl Iterator<Item = (&str, ParamKind)> {
            a.params.values().filter(|p| p.access.writable() && !is_reserved(&p.name)).map(|p| (p.name.as_str(), p.kind))
        }
        let found = VoreKind::ALL.map(|kind| {
            let a = self.avatar.as_ref().filter(|_| cfg.on(kind))?;
            let fits = |n: &str| a.params.get(n).is_some_and(|p| p.kind == ParamKind::Float && p.access.writable());
            match self.size_pick(crate::shape::Part::of(kind)) {
                None if fits(&own(kind, "Size")) => Some(own(kind, "Size")),
                None => vore::slider(kind, params(a))
                    // Many packs of cocks call it `BallSize` or something of their own.
                    .or_else(|| (kind == VoreKind::Cock).then(|| crate::shape::balls(params(a))).flatten())
                    // A pregnancy system's belly has a size beyond the pregnancy itself.
                    .or_else(|| (matches!(kind, VoreKind::Oral | VoreKind::Anal) && fits(PREG_EXTRA)).then(|| PREG_EXTRA.to_owned())),
                Some(own) => own.filter(|n| fits(n) && !is_reserved(n)),
            }
        });
        // Killer Kobold's Vore System: `Prey` is on while its prey attachment is in the belly.
        let toggle = |n: &str| named(n).filter(|p| p.kind == ParamKind::Bool).map(|p| p.name.clone());
        let systems = self.avatar.as_ref().map(|a| super::systems::vores(a.params.values())).unwrap_or_default();
        let kobold = cfg.on(VoreKind::Oral) && toggle("Carrier").is_some();
        let prey = toggle("Prey").filter(|_| kobold);
        let ours = |n: &str| toggle(n).filter(|n| kobold && prey.is_some() && named(n).is_some_and(|p| p.access.writable()));
        let (squirm, churn) = (ours("Squirm"), ours("Churn"));
        let writable = |n: &String| named(n).is_some_and(|p| p.access.writable()) && !is_reserved(n);
        let mut seats = known::seats(self.avatar.iter().flat_map(|a| a.params.values()).map(|p| (p.name.as_str(), p.kind)));
        // A sensor the wearer picked comes first.
        seats.retain(|s| s.kind.is_some_and(|k| cfg.on(k) && cfg.way(k).sensor.trim().is_empty()));
        for s in &mut seats {
            s.go_on(&self.vore.seats);
            if !s.opens.iter().all(writable) {
                s.opens.clear();
            }
        }
        let sensors = VoreKind::ALL.map(|kind| match cfg.way(kind).sensor.trim() {
            _ if !cfg.on(kind) || seats.iter().any(|s| s.kind == Some(kind)) => None,
            "" => toggle(&own(kind, "In")).or_else(|| prey.clone().filter(|_| kind == VoreKind::Oral)),
            picked => named(picked).map(|p| p.name.clone()),
        });
        let doors: Vec<String> = ["Carrier", "Poseball"].iter().filter_map(|n| toggle(n)).filter(writable).collect();
        let theirs = prey.is_some() && sensors[at(VoreKind::Oral)] == prey && cfg.oral.sensor.trim().is_empty() && doors.len() == 2;
        let kobold = if theirs { doors } else { Vec::new() };
        let tells = VoreKind::ALL.map(|kind| {
            let name = match cfg.way(kind).tell.trim() {
                "" => own(kind, "Count"),
                picked if is_reserved(picked) => return None,
                picked => picked.to_owned(),
            };
            named(&name).filter(|p| cfg.on(kind) && p.access.writable() && !found.iter().flatten().any(|s| *s == p.name)).map(|p| (p.name.clone(), p.kind))
        });
        (self.vore.sensors, self.vore.tells, self.vore.squirm, self.vore.churn) = (sensors, tells, squirm, churn);
        self.vore.kobold = kobold;
        self.vore.found = systems;
        self.refresh_eaten();
        self.vore.sliders = found;
        self.vore.seats = seats;
    }

    pub(super) fn vore_loaded(&mut self) {
        let v = &mut self.vore;
        (v.loaded_at, v.resent) = (None, 0);
        v.bitten.clear();
        v.freed.clear();
        v.seats.clear();
        v.waits.clear();
        v.told.clear();
        v.untold.clear();
    }

    /// This slider is ours for now, so viewers can't move it.
    pub(super) fn vore_holds(&self, name: &str) -> bool {
        self.avatar.as_ref().and_then(|a| self.vore.book.was.get(&a.id)).is_some_and(|w| w.contains_key(name))
            || self.vore.tells.iter().flatten().any(|t| t.0 == name)
    }

    /// The pregnancy wants this much extra belly. True when we move that part now.
    pub(super) fn vore_on_extra(&mut self, extra: f32) -> bool {
        self.vore.extra = extra;
        self.vore_holds(PREG_EXTRA)
    }

    /// A parameter from VRChat that may be a sensor.
    pub(super) fn vore_param(&mut self, name: &str, before: Option<Value>, value: Value) {
        let on = |v: Value| v.as_f32() > 0.5;
        let v = &self.vore;
        if before.is_none_or(|b| on(b) == on(value)) || v.loaded_at.is_none_or(|t| v.now - t < LOAD_GRACE) {
            return;
        }
        let cfg = self.vore_cfg();
        let sensor = VoreKind::ALL.into_iter().find(|k| v.sensors[at(*k)].as_deref() == Some(name));
        // Getting out works in Safety mode too.
        if !on(value) {
            if let Some(kind) = sensor.filter(|k| cfg.way(*k).follow) {
                self.vore.freed.push((kind, true));
            }
            return;
        }
        if name.starts_with("Nyamote/Vore/") {
            let is = |what: &str| VoreKind::ALL.into_iter().find(|k| cfg.on(*k) && own(*k, what) == name);
            if let Some(kind) = is("Out") {
                self.vore.freed.push((kind, false));
                return;
            }
            if let Some(kind) = is("Struggle") {
                if !self.safe_mode && self.safety == 0 && v.now - v.shook[at(kind)] >= STRUGGLE_MS {
                    self.vore_shake_in(kind);
                }
                return;
            }
        }
        if self.safe_mode || self.safety != 0 || v.now - v.bitten_at < SENSOR_GAP {
            return;
        }
        let Some(kind) = sensor else { return };
        self.vore.bitten_at = self.vore.now;
        self.vore.bitten.push(kind);
    }

    fn vore_eat(&mut self, out: &mut Vec<Action>, kind: VoreKind, name: &str, who: Option<String>) -> bool {
        let now = self.vore.now;
        if !self.vore_cfg().on(kind) || self.vore.book.eat(kind, name, who, now).is_none() {
            return false;
        }
        self.vore_save(out);
        self.grow_for(out, super::height::Grew::Ate);
        true
    }

    pub(super) fn vore_save(&mut self, out: &mut Vec<Action>) {
        for a in self.vore.book.earn(self.vore.now) {
            self.vr(out, Topic::Vore, 0, "Achievement", a.name);
        }
        self.vore.live.rev += 1;
        out.push(Action::SaveVore(Box::new(self.vore.book.clone())));
    }

    fn vore_name(&self, name: &str) -> String {
        if name.is_empty() || self.streaming() { "Someone".into() } else { name.to_owned() }
    }

    pub fn vore_command(&mut self, cmd: VoreCmd) -> Vec<Action> {
        let mut out = Vec::new();
        if !self.vore_cfg().enabled {
            return out;
        }
        let now = self.vore.now;
        match cmd {
            VoreCmd::Eat { kind, name } => {
                self.vore_eat(&mut out, kind, &name, None);
            }
            VoreCmd::Out { id } => {
                if self.vore.book.out(id, now).is_some() {
                    self.vore_save(&mut out);
                }
            }
            VoreCmd::OutAll => {
                let ids: Vec<u32> = self.vore.book.inside.iter().map(|p| p.id).collect();
                for id in &ids {
                    self.vore.book.out(*id, now);
                }
                if !ids.is_empty() {
                    self.vore_save(&mut out);
                }
            }
            VoreCmd::Undo { id } => {
                if self.vore.book.undo(id) {
                    self.vore_save(&mut out);
                }
            }
            VoreCmd::Digest { id } => {
                let on = self.vore_cfg().digest;
                if let Some(p) = self.vore.book.inside.iter_mut().find(|p| on && p.id == id && p.digest.is_none()) {
                    p.digest = Some(now);
                    self.vore_save(&mut out);
                }
            }
            VoreCmd::Name { id, name } => {
                if let Some(p) = self.vore.book.inside.iter_mut().find(|p| p.id == id) {
                    p.name = clean_name(&name);
                    self.vore_save(&mut out);
                }
            }
            VoreCmd::In { name, kind } => {
                if self.vore_cfg().eaten.on && self.vore.book.me.is_none() {
                    self.vore.book.go_in(&name, kind, false, now);
                    self.vore_save(&mut out);
                }
            }
            VoreCmd::Left | VoreCmd::Melted => {
                if self.vore.book.me.is_some() {
                    self.eaten_over();
                    self.vore.book.go_out(if cmd == VoreCmd::Melted { vore::End::Digested } else { vore::End::Out }, now);
                    self.vore_save(&mut out);
                }
            }
            VoreCmd::NotIn => {
                if self.vore.book.me.take().is_some() {
                    self.eaten_over();
                    let n = &mut self.vore.book.me_sum.eaten;
                    *n = n.saturating_sub(1);
                    self.vore_save(&mut out);
                }
            }
            VoreCmd::By { name } => {
                if let Some(me) = &mut self.vore.book.me {
                    me.name = clean_name(&name);
                    self.vore_save(&mut out);
                }
            }
            VoreCmd::Where { kind } => {
                if let Some(me) = &mut self.vore.book.me {
                    me.kind = kind;
                    self.vore_save(&mut out);
                }
            }
            VoreCmd::Struggle => {
                self.vore_shake(None);
            }
            VoreCmd::Squirm => {
                self.near_struggle();
            }
            VoreCmd::Answer { who, yes } => {
                let Some(i) = self.vore.asks.iter().position(|a| a.who == who) else { return out };
                let ask = self.vore.asks.remove(i);
                let yes = yes && (self.vore_open(&mut out, &ask) || self.vore_eat(&mut out, ask.kind, &ask.name, Some(ask.who.clone())));
                if !yes {
                    self.vore.refused.insert(ask.who.clone(), now);
                }
                self.server(&mut out, BridgeMsg::VoreAnswer { who: ask.who, yes });
            }
            VoreCmd::Close { who } => {
                self.vore_no_show(|w| w.who == who);
                self.vore_shut(&mut out, false);
            }
            VoreCmd::Reset => {
                let b = &mut self.vore.book;
                b.past.clear();
                b.sums.clear();
                b.awards.clear();
                b.boost = 0;
                b.me_past.clear();
                b.me_digested.clear();
                b.me_sum = Sum { eaten: b.me.is_some().into(), ..Sum::default() };
                b.most = b.inside.len() as u32;
                for p in &b.inside {
                    b.sums.entry(p.kind).or_default().eaten += 1;
                }
                self.vore_save(&mut out);
            }
        }
        out
    }

    /// Someone struggles: this viewer when they are inside, else anyone. False when nobody is.
    fn vore_shake(&mut self, who: Option<&str>) -> bool {
        let now = self.vore.now;
        let list = &mut self.vore.book.inside;
        if list.is_empty() {
            return false;
        }
        let i = list.iter().position(|p| who.is_some() && p.who.as_deref() == who).unwrap_or_else(|| rand::thread_rng().gen_range(0..list.len()));
        let p = &mut list[i];
        p.struggles += 1;
        self.vore.book.sums.entry(p.kind).or_default().struggles += 1;
        self.vore.shook[at(p.kind)] = now;
        true
    }

    /// This one struggles, told by their own avatar.
    pub(super) fn vore_shake_one(&mut self, id: u32) -> bool {
        let Some(p) = self.vore.book.inside.iter_mut().find(|p| p.id == id) else { return false };
        p.struggles += 1;
        let kind = p.kind;
        self.vore.book.sums.entry(kind).or_default().struggles += 1;
        self.vore.shook[at(kind)] = self.vore.now;
        true
    }

    /// Who went in and out of another system's seats. True when someone got out.
    fn vore_seats(&mut self, out: &mut Vec<Action>, now: i64) -> bool {
        if self.vore.loaded_at.is_none_or(|t| now - t < LOAD_GRACE) {
            return false;
        }
        let mut left = false;
        let mut seats = std::mem::take(&mut self.vore.seats);
        for s in &mut seats {
            match (s.look(|n| self.avatar_value(n), now), s.kind) {
                (Some(known::Change::In), Some(kind)) if !self.safe_mode && self.safety == 0 => {
                    if self.vore_let_in(out, kind, Some(&s.opens)) {
                        s.who = self.vore.book.inside.last().map(|p| p.id);
                    }
                }
                // Getting out works in Safety mode too.
                (Some(known::Change::Out), _) => left |= s.who.take().is_some_and(|id| self.vore.book.out(id, now).is_some()),
                _ => {}
            }
        }
        self.vore.seats = seats;
        left
    }

    /// Someone went in by themselves: who waited for that, or anyone.
    fn vore_let_in(&mut self, out: &mut Vec<Action>, kind: VoreKind, seat: Option<&[String]>) -> bool {
        let (name, who) = self.vore_came(kind, seat).map(|w| (w.name, Some(w.who))).unwrap_or_default();
        if !self.vore_eat(out, kind, &name, who) {
            return false;
        }
        self.near_ate(kind);
        self.vr(out, Topic::Vore, 5, "Someone went in", format!("They are in your {}.", part(kind)));
        true
    }

    /// Someone of this kind struggles, told by the avatar.
    fn vore_shake_in(&mut self, kind: VoreKind) {
        if let Some(p) = self.vore.book.inside.iter_mut().rev().find(|p| p.kind == kind) {
            p.struggles += 1;
            self.vore.book.sums.entry(kind).or_default().struggles += 1;
            self.vore.shook[at(kind)] = self.vore.now;
        }
    }

    /// How many times as much the wearer comes now.
    pub(super) fn vore_boost(&self) -> f64 {
        if self.vore_cfg().enabled && self.vore.book.boost > 0 { self.tune().boost } else { 1.0 }
    }

    /// They came with it.
    pub(super) fn vore_spent(&mut self, out: &mut Vec<Action>) {
        if self.vore_cfg().enabled && self.vore.book.boost > 0 {
            self.vore.book.boost -= 1;
            self.vore_save(out);
        }
    }

    /// Tell the avatar's other system who is inside. Only what changed, or everything with `again`.
    fn vore_tell(&mut self, out: &mut Vec<Action>, cfg: &VoreSettings, again: bool) {
        let v = &mut self.vore;
        let mut want: BTreeMap<String, (ParamKind, f32)> = v.told.iter().map(|(n, k)| (n.clone(), (*k, 0.0))).collect();
        for (i, kind) in VoreKind::ALL.into_iter().enumerate() {
            let Some((name, is)) = v.tells[i].clone().filter(|_| cfg.on(kind)) else { continue };
            let n = v.book.inside.iter().filter(|p| p.kind == kind).count() as f32;
            let e = want.entry(name).or_insert((is, 0.0));
            match is {
                ParamKind::Float => e.1 = e.1.max(v.size[i] as f32),
                _ => e.1 += n,
            }
        }
        let belly = at(VoreKind::Oral);
        let digests = cfg.on(VoreKind::Oral) && v.book.inside.iter().any(|p| p.kind == VoreKind::Oral && p.stage(cfg, v.now).0 == VoreStage::Digest);
        let squirms = cfg.on(VoreKind::Oral) && (0..STRUGGLE_MS).contains(&(v.now - v.shook[belly]));
        for name in [v.squirm.clone().filter(|_| squirms), v.churn.clone().filter(|_| digests)].into_iter().flatten() {
            want.insert(name, (ParamKind::Bool, 1.0));
        }
        let Some(a) = self.avatar.as_mut() else { return };
        for (name, (kind, to)) in want {
            let value = match kind {
                ParamKind::Bool => Value::Bool(to > 0.0),
                ParamKind::Int => Value::Int(to as i32),
                ParamKind::Float => Value::Float((to * 1000.0).round() / 1000.0),
            };
            if to > 0.0 {
                v.told.insert(name.clone(), kind);
            } else {
                v.told.remove(&name);
            }
            if self.holds.firm(a, &name) {
                self.holds.choose(a, &name, value);
                continue;
            }
            let is = a.values.get(&name).map(|x| x.as_f32());
            let near = is.is_some_and(|x| x == value.as_f32() || (to > 0.0 && kind == ParamKind::Float && (x - to).abs() < NEAR));
            if !near || again {
                a.values.insert(name.clone(), value);
                out.push(Action::Osc(OscOut::Param { name, value }));
            }
        }
    }

    /// A viewer asks to be eaten. Every rule is checked again here; the wearer decides.
    pub(super) fn on_vore_ask(&mut self, who: String, name: &str, kind: VoreKind) -> Vec<Action> {
        let mut out = Vec::new();
        let who: String = who.chars().take(64).collect();
        let (cfg, v) = (self.vore_cfg(), &self.vore);
        let open = self.devices_allowed() && self.safety == 0 && cfg.on(kind) && cfg.viewers_ask;
        if open && v.waits.iter().any(|w| w.who == who) {
            self.server(&mut out, BridgeMsg::VoreAnswer { who, yes: true });
            return out;
        }
        let again = v.refused.get(&who).is_some_and(|t| v.now - t < ASK_AGAIN);
        let here = v.asks.iter().any(|a| a.who == who) || v.book.inside.iter().any(|p| p.who.as_ref() == Some(&who));
        if here || who.is_empty() {
            return out;
        }
        if !open || again || v.asks.len() >= MAX_ASKS || v.book.inside.len() >= nyamote_protocol::bridge::MAX_VORE {
            self.server(&mut out, BridgeMsg::VoreAnswer { who, yes: false });
            return out;
        }
        let name = clean_name(name);
        out.push(Action::Ui(UiEvent::VoreAsk { name: if name.is_empty() { "Someone".into() } else { name.clone() }, part: part(kind) }));
        self.vore.asks.push(VoreAsk { who, name, kind, at: self.vore.now });
        out
    }

    pub(super) fn on_vore_struggle(&mut self, who: &str, name: &str) -> Vec<Action> {
        let mut out = Vec::new();
        let now = self.vore.now;
        let open = self.devices_allowed() && self.safety == 0 && self.vore_cfg().enabled && self.vore_cfg().viewers_struggle;
        if !open || now - self.vore.viewer_struggle < STRUGGLE_GAP || !self.vore_shake(Some(who)) {
            return out;
        }
        self.vore.viewer_struggle = now;
        let name = self.vore_name(&clean_name(name));
        self.vr(&mut out, Topic::Vore, 20, "A struggle", format!("{name} made it happen."));
        out
    }

    /// Viewers can't do anything now: what they started ends, and whoever asked hears no.
    pub(super) fn vore_quiet(&mut self, out: &mut Vec<Action>) {
        self.vore.shook = [0; KINDS];
        self.vore.felt = 0.0;
        for a in std::mem::take(&mut self.vore.asks) {
            self.server(out, BridgeMsg::VoreAnswer { who: a.who, yes: false });
        }
        self.vore_shut(out, true);
    }

    /// Called every ~50 ms. True when the window has something new to show.
    pub(super) fn vore_tick(&mut self, out: &mut Vec<Action>, zones: &[Zone], depths: &[[f32; 2]], now: i64) -> bool {
        let first = self.vore.now == 0;
        self.vore.now = now;
        if first {
            self.vore.next_struggle = now + STRUGGLE_EVERY.start;
        }
        self.vore.loaded_at.get_or_insert(now);
        self.balls_tick(out, now);
        if !self.vore_cfg().enabled {
            if !self.vore.asks.is_empty() || !self.vore.waits.is_empty() || !self.vore.opened.is_empty() {
                self.vore_quiet(out);
            }
            self.eaten_show(out, true);
            self.vore.bitten.clear();
            self.vore.freed.clear();
            self.vore.size = [0.0; KINDS];
            self.vore.felt = 0.0;
            // Swelling and milk move the same sliders, and the wearer's own values are kept here.
            let moves = !self.vore.book.was.is_empty() || !self.vore.told.is_empty() || self.kink_grows() || self.balls_move();
            if moves && self.vore_move(out, &VoreSettings::default(), now) {
                out.push(Action::SaveVore(Box::new(self.vore.book.clone())));
            }
            self.vore_send(out, now, None);
            let quiet = VoreLive { rev: self.vore.live.rev, ..VoreLive::default() };
            return std::mem::replace(&mut self.vore.live, quiet.clone()) != quiet;
        }
        let cfg = self.vore_cfg().clone();
        let mut save = false;

        save |= self.eaten_tick(out, now);
        self.eaten_show(out, false);

        // Someone got out.
        for (kind, all) in std::mem::take(&mut self.vore.freed) {
            let of: Vec<u32> = self.vore.book.inside.iter().rev().filter(|p| p.kind == kind).map(|p| p.id).collect();
            for id in of.into_iter().take(if all { usize::MAX } else { 1 }) {
                save |= self.vore.book.out(id, now).is_some();
            }
        }

        save |= self.vore_seats(out, now);
        self.vore_shut(out, false);

        // Someone went in.
        let plug = zones.iter().zip(depths).filter(|(z, _)| z.kind == ZoneKind::Plug).map(|(_, d)| d[1]).fold(0.0, f32::max);
        if self.vore_plug(&cfg, plug, now) {
            self.vore.bitten.push(VoreKind::Cock);
        }
        for kind in std::mem::take(&mut self.vore.bitten) {
            self.vore_let_in(out, kind, None);
        }

        let (gone, changed) = self.vore.book.step(&cfg, now);
        save |= changed;
        if !gone.is_empty() {
            self.grow_for(out, super::height::Grew::Ate);
        }
        let times = self.tune().boost_times;
        for p in &gone {
            if p.kind == VoreKind::Cock {
                self.vore.book.boost = (self.vore.book.boost + times).min(times * MAX_VORE as u32);
            }
            let name = self.vore_name(&p.name);
            let more = if p.kind == VoreKind::Cock && self.sps_cock() { format!(" You cum {}x as much {} times.", self.tune().boost, self.vore.book.boost) } else { String::new() };
            self.vr(out, Topic::Vore, 5, "Digested", format!("{name} is gone after {}.{more}", time(now - p.at)));
        }

        let (late, asks) = std::mem::take(&mut self.vore.asks).into_iter().partition(|a| now - a.at >= ASK_FOR);
        self.vore.asks = asks;
        let late: Vec<VoreAsk> = late;
        for a in late {
            self.server(out, BridgeMsg::VoreAnswer { who: a.who, yes: false });
        }
        self.vore.refused.retain(|_, t| now - *t < ASK_AGAIN);

        if now >= self.vore.next_struggle {
            self.vore.next_struggle = now + rand::thread_rng().gen_range(STRUGGLE_EVERY);
            if cfg.struggle && !self.safe_mode && self.safety == 0 {
                self.vore_shake(None);
            }
        }
        let since = self.vore.shook.iter().map(|t| now - t).filter(|d| (0..STRUGGLE_MS).contains(d)).min();
        self.vore.felt = since.map_or(0.0, |d| 0.6 * (1.0 - d as f64 / STRUGGLE_MS as f64));

        save |= self.vore_move(out, &cfg, now);
        // Achievements for time come without anyone doing anything.
        save |= self.vore.book.would_earn(now);
        if save {
            self.vore_save(out);
        }
        let status = self.sharing.then(|| self.vore_status(&cfg, now));
        self.vore_send(out, now, status);
        self.vore_show(&cfg, now)
    }

    /// Someone is all the way on the wearer's plug, for long enough.
    fn vore_plug(&mut self, cfg: &VoreSettings, depth: f32, now: i64) -> bool {
        let v = &mut self.vore;
        if depth < PLUG_OUT {
            v.plug_done = false;
        }
        let on = cfg.on(VoreKind::Cock) && cfg.cock.sps && !self.safe_mode && self.safety == 0;
        if !on || v.plug_done || depth < PLUG_DEEP {
            v.plug_since = None;
            return false;
        }
        let long = now - *v.plug_since.get_or_insert(now) >= PLUG_MS;
        if long {
            (v.plug_since, v.plug_done) = (None, true);
        }
        long
    }

    /// Move the avatar's sliders, and put them back where the wearer had them once nobody is in there. True
    /// when the book changed.
    fn vore_move(&mut self, out: &mut Vec<Action>, cfg: &VoreSettings, now: i64) -> bool {
        let gap = now - self.vore.moved_at;
        if (0..MOVE_EVERY).contains(&gap) {
            return false;
        }
        self.vore.moved_at = now;
        let step = SPEED * (gap.clamp(0, 1000) as f64) / 1000.0;
        // Another app has the pregnancy's belly.
        let taken = self.companion();
        let under = self.running();
        let mut want: BTreeMap<String, (f64, f32)> = BTreeMap::new();
        for (i, kind) in VoreKind::ALL.into_iter().enumerate() {
            let v = &mut self.vore;
            let goal = if cfg.on(kind) { v.book.load_of(kind, cfg, now) } else { 0.0 };
            v.size[i] += (goal - v.size[i]).clamp(-step, step);
            let there = cfg.on(kind) && v.book.inside.iter().any(|p| p.kind == kind);
            if there && (0..STRUGGLE_MS).contains(&(now - v.shook[i])) {
                let by = SHAKE * vore::wobble(now - v.shook[i]);
                for n in v.seats.iter().filter(|s| s.kind == Some(kind)).flat_map(|s| &s.shakes).filter(|n| v.sliders[i].as_ref() != Some(n)) {
                    want.entry(n.clone()).or_insert((by, 1.0));
                }
            }
            let Some(name) = v.sliders[i].clone().filter(|n| (there || v.size[i] > 0.0) && !(taken && n == PREG_EXTRA)) else { continue };
            let shake = if there { vore::wobble(now - v.shook[i]) } else { 0.0 };
            let full = f32::from(cfg.way(kind).max.clamp(10, 100)) / 100.0;
            let e = want.entry(name).or_insert((0.0, full));
            // Two kinds on one slider: the bigger one.
            *e = (e.0.max(v.size[i] + shake), e.1.max(full));
        }
        for (name, size, full) in self.kink_sizes(step) {
            if taken && name == PREG_EXTRA {
                continue;
            }
            let e = want.entry(name).or_insert((size, full));
            if size * f64::from(full) > e.0 * f64::from(e.1) {
                *e = (size, full);
            }
        }
        if self.avatar.as_ref().is_none_or(|a| a.params.is_empty()) {
            return false;
        }
        // Balls that aren't full: the rest goes on from a smaller size.
        let drained = self.balls_share();
        let alone = drained.as_ref().is_some_and(|(n, _)| !want.contains_key(n));
        if let Some((name, _)) = &drained {
            want.entry(name.clone()).or_insert((0.0, 1.0));
        }
        let picked = self.balls_picked();
        let v = &mut self.vore;
        let again = v.loaded_at.is_some_and(|t| v.resent < RESEND.len() && now - t >= RESEND[v.resent]);
        if again {
            v.resent += 1;
        }
        self.vore_tell(out, cfg, again);
        let Some(a) = self.avatar.as_mut() else { return false };
        let v = &mut self.vore;
        let mut changed = picked;
        let was = v.book.was.entry(a.id.clone()).or_default();
        for name in want.keys() {
            if !was.contains_key(name) {
                let own = self.holds.owned(a, name).or_else(|| a.values.get(name).copied());
                was.insert(name.clone(), own.map_or(0.0, |x| x.as_f32()).clamp(0.0, 1.0));
                changed = true;
            }
        }
        let before = out.len();
        let holds = &mut self.holds;
        let mut write = |name: &str, to: f32, force: bool, a: &mut super::Avatar| {
            if holds.firm(a, name) {
                return holds.choose(a, name, Value::Float(to));
            }
            let values = &mut a.values;
            let is = values.get(name).map(|x| x.as_f32());
            if !force && is.is_some_and(|x| (x - to).abs() < NEAR) {
                return;
            }
            let value = Value::Float((to * 1000.0).round() / 1000.0);
            // VRChat's echo is then not a change.
            values.insert(name.to_owned(), value);
            out.push(Action::Osc(OscOut::Param { name: name.to_owned(), value }));
            if !v.untold.iter().any(|n| n == name) {
                v.untold.push(name.to_owned());
            }
        };
        let extra = v.extra;
        let base = |name: &str, own: f32| if under && name == PREG_EXTRA { extra } else { own };
        for (name, (size, full)) in &want {
            let share = drained.as_ref().filter(|d| d.0 == *name).map_or(1.0, |d| d.1);
            let from = base(name, was[name]) * share;
            let to = from + (full.max(from) - from) * *size as f32;
            write(name, to.clamp(0.0, 1.0), again, a);
        }
        let back: Vec<(String, f32)> = was.iter().filter(|(n, _)| !want.contains_key(*n)).map(|(n, x)| (n.clone(), *x)).collect();
        for (name, own) in back {
            // Not there any more: nothing to put back.
            if a.params.contains_key(&name) && !(taken && name == PREG_EXTRA) {
                write(&name, base(&name, own), true, a);
            }
            was.remove(&name);
            changed = true;
        }
        if was.is_empty() {
            v.book.was.remove(&a.id);
        }
        let told = self.found.slider(Part::Balls).and_then(|n| out[before..].iter().rev().find_map(|x| match x {
            Action::Osc(OscOut::Param { name, value }) if name == n => Some(value.as_f32()),
            _ => None,
        }));
        // Panels hear where a slider came to rest, not every step on the way.
        let resting = !out.iter().any(|x| matches!(x, Action::Osc(OscOut::Param { name, .. }) if v.untold.contains(name)));
        if resting && !v.untold.is_empty() {
            for name in std::mem::take(&mut v.untold) {
                if let Some(value) = a.values.get(&name).copied() {
                    if !super::is_blocked(&name, &self.extra_blocklist) && !self.suppressed.contains(&name) {
                        self.pending.insert(name, value);
                    }
                }
            }
        }
        self.balls_moved(alone, told);
        changed
    }

    fn vore_status(&self, cfg: &VoreSettings, now: i64) -> VoreStatus {
        VoreStatus {
            inside: self
                .vore
                .book
                .inside
                .iter()
                .map(|p| {
                    let (stage, part) = p.stage(cfg, now);
                    VoreGuest { who: p.who.clone(), kind: p.kind, stage, pct: fives(part) }
                })
                .collect(),
            struggle: cfg.viewers_struggle,
            ask: if cfg.viewers_ask { VoreKind::ALL.into_iter().filter(|k| cfg.on(*k)).collect() } else { Vec::new() },
            digests: cfg.digest,
            eaten: self.eaten_shown(),
        }
    }

    fn vore_send(&mut self, out: &mut Vec<Action>, now: i64, status: Option<VoreStatus>) {
        // Hiding it does not wait.
        let v = &self.vore;
        if !self.connected || v.sent == status || (status.is_some() && (0..SEND_EVERY).contains(&(now - v.sent_at))) {
            return;
        }
        self.vore.sent = status.clone();
        self.vore.sent_at = now;
        out.push(Action::Server(BridgeMsg::Vore { status }));
    }

    /// A new connection: the server knows nothing yet.
    pub(super) fn vore_unsent(&mut self) {
        self.vore.sent = None;
        self.vore.sent_at = 0;
    }

    fn vore_show(&mut self, cfg: &VoreSettings, now: i64) -> bool {
        let v = &mut self.vore;
        let inside = |p: &Prey| {
            let (stage, part) = p.stage(cfg, now);
            VoreIn { id: p.id, name: p.name.clone(), kind: p.kind, stage, pct: fives(part), at: p.at, struggles: p.struggles, viewer: p.who.is_some() }
        };
        let live = VoreLive {
            found: v.found.clone(),
            ways: VoreKind::ALL
                .into_iter()
                .enumerate()
                .filter(|(_, k)| cfg.on(*k))
                .map(|(i, kind)| VoreWay { kind, slider: v.sliders[i].clone(), sensor: v.sensors[i].clone(), system: v.seats.iter().find(|s| s.kind == Some(kind)).map(|s| s.system), tell: v.tells[i].as_ref().map(|t| t.0.clone()), size: if v.size[i] >= 0.999 { 100 } else { fives(v.size[i] + 0.02) } })
                .collect(),
            inside: v.book.inside.iter().map(inside).collect(),
            asks: v.asks.clone(),
            waits: v.waits.iter().map(|w| VoreWait { who: w.who.clone(), name: w.name.clone(), kind: w.kind }).collect(),
            opens: !v.kobold.is_empty() || v.seats.iter().any(|s| !s.opens.is_empty()),
            shows: v.eaten.shows(),
            boost: v.book.boost,
            me: v.book.me.clone(),
            me_sensor: v.eaten.sensor.clone(),
            rev: v.live.rev,
        };
        std::mem::replace(&mut v.live, live.clone()) != live
    }

    /// The chatbox line, if there should be one.
    pub(super) fn vore_line(&self, now: i64) -> Option<String> {
        let cfg = self.vore_cfg();
        let b = &self.vore.book;
        if !cfg.enabled || !cfg.chatbox || self.safe_mode || self.avatar.is_none() {
            return None;
        }
        let Some(first) = b.inside.iter().min_by_key(|p| p.at) else {
            let me = b.me.as_ref()?;
            let stage = if me.digest > 0 { "digesting" } else { "held" };
            let line = chat_line(&cfg.eaten.chat_text, &[("time", time(now - me.at)), ("stage", stage.into())]);
            return (!line.trim().is_empty()).then_some(line);
        };
        let stage = match first.stage(cfg, now).0 {
            VoreStage::Swallow => "going down",
            VoreStage::Held => "held",
            VoreStage::Digest => "digesting",
        };
        let line = chat_line(
            &cfg.chat_text,
            &[
                ("inside", b.inside.len().to_string()),
                ("time", time(now - first.at)),
                ("stage", stage.into()),
                ("total", b.total().eaten.to_string()),
            ],
        );
        (!line.trim().is_empty()).then_some(line)
    }

    /// The bridge is closing: the sliders go back, and whoever is inside waits for the next start.
    pub fn vore_end(&mut self) -> Vec<Action> {
        let mut out = Vec::new();
        self.vore_quiet(&mut out);
        self.eaten_show(&mut out, true);
        self.vore.size = [0.0; KINDS];
        self.vore.moved_at = 0;
        let now = self.vore.now;
        let changed = self.vore_move(&mut out, &VoreSettings::default(), now);
        if changed || self.vore_cfg().enabled || self.kink.live != Default::default() {
            out.push(Action::SaveVore(Box::new(self.vore.book.clone())));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{desc_with, male, ready, AV};
    use super::*;
    use crate::integrations::IntegrationSettings;
    use nyamote_protocol::bridge::{ServerMsg, StopReason};
    use std::time::Instant;

    const T0: i64 = 1_790_000_000_000;
    const PARAMS: &[(&str, ParamKind)] = &[
        ("Belly Size", ParamKind::Float),
        ("Balls Size", ParamKind::Float),
        ("Mouth", ParamKind::Bool),
        ("OGB/Pen/Shaft/PenOthers", ParamKind::Float),
        ("OGB/Pen/Shaft/PenSelf", ParamKind::Float),
    ];

    pub(super) struct Rig {
        pub e: Engine,
        now: i64,
    }

    impl Rig {
        fn new(change: impl Fn(&mut VoreSettings)) -> Self {
            Self::on(PARAMS, change)
        }

        pub fn on(params: &[(&str, ParamKind)], change: impl Fn(&mut VoreSettings)) -> Self {
            let mut e = ready();
            let mut s = IntegrationSettings::default();
            s.adult.vore.enabled = true;
            s.adult.vore.struggle = false;
            change(&mut s.adult.vore);
            e.set_integrations(s);
            e.on_avatar(desc_with(params));
            let mut r = Self { e, now: T0 };
            r.run(11);
            r
        }

        pub fn run(&mut self, secs: i64) -> Vec<Action> {
            (0..secs * 20)
                .flat_map(|_| {
                    self.now += 50;
                    self.e.sps_tick(self.now).0
                })
                .collect()
        }

        fn change(&mut self, f: impl Fn(&mut VoreSettings)) {
            let mut s = self.e.integrations().clone();
            f(&mut s.adult.vore);
            self.e.set_integrations(s);
        }

        fn eat(&mut self, kind: VoreKind, name: &str) -> u32 {
            self.e.vore_command(VoreCmd::Eat { kind, name: name.into() });
            self.e.vore.book.inside.last().unwrap().id
        }

        fn val(&self, name: &str) -> f32 {
            self.e.avatar.as_ref().unwrap().values[name].as_f32()
        }

        fn inside(&self) -> usize {
            self.e.vore.book.inside.len()
        }

        fn ask(&mut self, who: &str) -> Vec<Action> {
            self.e.on_server(ServerMsg::VoreAsk { who: who.into(), name: format!("{who}\n"), kind: VoreKind::Oral }, Instant::now())
        }

        fn shake(&mut self, who: &str) -> u32 {
            self.e.on_server(ServerMsg::VoreStruggle { who: who.into(), name: who.into() }, Instant::now());
            self.e.vore.book.inside.iter().map(|p| p.struggles).sum()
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

    fn answers(out: &[Action]) -> Vec<(String, bool)> {
        out.iter()
            .filter_map(|a| if let Action::Server(BridgeMsg::VoreAnswer { who, yes }) = a { Some((who.clone(), *yes)) } else { None })
            .collect()
    }

    #[test]
    fn off_by_default() {
        let mut r = Rig::new(|v| v.enabled = false);
        assert!(!IntegrationSettings::default().adult.vore.enabled);
        assert!(r.e.vore_command(VoreCmd::Eat { kind: VoreKind::Oral, name: String::new() }).is_empty());
        assert_eq!(answers(&r.ask("x")), [("x".into(), false)]);
        assert!(writes(&r.run(5), "Belly Size").is_empty() && r.inside() == 0 && !r.e.integration_state().vore);
    }

    #[test]
    fn the_belly_grows_and_goes_back_to_where_it_was() {
        let mut r = Rig::new(|_| {});
        r.e.on_param("Belly Size", Value::Float(0.1));
        r.run(1);
        let id = r.eat(VoreKind::Oral, "Sam");
        let out = r.run(10);
        let w = writes(&out, "Belly Size");
        assert!(w.len() < 101 && w.windows(2).all(|p| p[1] > p[0]), "it only grows, at most ten times a second: {w:?}");
        r.run(15);
        // One of the three that make it full.
        assert!((r.val("Belly Size") - 0.4).abs() < 0.005, "{}", r.val("Belly Size"));
        assert!(writes(&r.run(5), "Belly Size").is_empty(), "at rest");
        // Viewers can't move it meanwhile, and the wearer's own menu is put right.
        assert!(writes(&r.e.on_server(ServerMsg::Set { name: "Belly Size".into(), value: Value::Float(0.9) }, Instant::now()), "Belly Size").is_empty());
        r.e.on_param("Belly Size", Value::Float(0.9));
        r.run(1);
        assert!((r.val("Belly Size") - 0.4).abs() < 0.005);
        r.eat(VoreKind::Oral, "");
        r.eat(VoreKind::Oral, "");
        r.eat(VoreKind::Oral, "");
        r.run(25);
        assert!(r.val("Belly Size") > 0.995);
        r.e.vore_command(VoreCmd::Out { id });
        assert_eq!(r.inside(), 3);
        r.e.vore_command(VoreCmd::OutAll);
        r.run(4);
        assert_eq!(r.val("Belly Size"), 0.1);
        assert!(r.e.vore.book.was.is_empty());
        assert!(!writes(&r.e.on_server(ServerMsg::Set { name: "Belly Size".into(), value: Value::Float(0.9) }, Instant::now()), "Belly Size").is_empty());
        assert_eq!(r.val("Balls Size"), 0.0, "nobody was in there");
    }

    #[test]
    fn it_goes_back_when_switched_off_closed_or_worn_again() {
        let mut r = Rig::new(|_| {});
        r.eat(VoreKind::Oral, "Sam");
        r.run(25);
        r.change(|v| v.enabled = false);
        r.run(1);
        assert_eq!((r.val("Belly Size"), r.inside()), (0.0, 1), "they wait");
        r.change(|v| v.enabled = true);
        r.run(5);
        assert!(r.val("Belly Size") > 0.3);
        assert_eq!(writes(&r.e.vore_end(), "Belly Size"), [0.0]);
        r.run(5);
        // Let out on another avatar: this one goes back when it is worn again.
        r.e.on_avatar_change("avtr_other".into());
        r.run(1);
        r.e.vore_command(VoreCmd::OutAll);
        r.run(5);
        let mut d = desc_with(PARAMS);
        d.params[0].value = Some(Value::Float(0.333));
        r.e.on_avatar(d);
        assert!(r.e.vore.book.was.contains_key(AV));
        assert_eq!(writes(&r.run(1), "Belly Size"), [0.0]);
    }

    #[test]
    fn digestion_only_when_the_wearer_wants_it() {
        let mut r = Rig::new(|v| (v.hold_min, v.digest_min) = (0, 1));
        let id = r.eat(VoreKind::Oral, "Sam");
        r.e.vore_command(VoreCmd::Digest { id });
        r.run(200);
        assert_eq!(r.inside(), 1);
        r.change(|v| v.digest = true);
        r.run(1);
        assert_eq!(r.e.vore.live.inside[0].stage, VoreStage::Digest);
        r.run(62);
        assert_eq!((r.inside(), r.val("Belly Size")), (0, 0.0));
        assert_eq!(r.e.vore_book().total.digested, 1);
    }

    #[test]
    fn a_sensor_eats_someone_once() {
        let mut r = Rig::new(|v| v.oral.sensor = "Mouth".into());
        let touch = |r: &mut Rig| {
            r.e.on_param("Mouth", Value::Bool(true));
            r.e.on_param("Mouth", Value::Bool(false));
            r.run(1);
            r.inside()
        };
        assert_eq!((touch(&mut r), touch(&mut r)), (1, 1), "a second touch right after is the same one");
        r.run(11);
        assert_eq!(touch(&mut r), 2);
        r.run(11);
        r.e.set_safe_mode(true);
        assert_eq!(touch(&mut r), 2);
        r.e.set_safe_mode(false);
        // What an avatar says while it loads doesn't count.
        r.e.on_avatar(desc_with(PARAMS));
        assert_eq!(touch(&mut r), 2);
    }

    pub(super) fn sent(out: &[Action], name: &str) -> Vec<Value> {
        out.iter().filter_map(|a| match a { Action::Osc(OscOut::Param { name: n, value }) if n == name => Some(*value), _ => None }).collect()
    }

    #[test]
    fn another_systems_toggle_and_ours_stay_the_same() {
        let params: Vec<_> = PARAMS.iter().copied().chain([("Vore/Active", ParamKind::Bool), ("Vore/People", ParamKind::Int)]).collect();
        let mut r = Rig::on(&params, |v| {
            (v.oral.sensor, v.oral.tell, v.oral.follow) = ("Vore/Active".into(), "Vore/Active".into(), true);
            (v.breast.on, v.breast.tell) = (true, "Vore/People".into());
        });
        // Theirs goes on: ours follows, and doesn't answer with the same.
        r.e.on_param("Vore/Active", Value::Bool(false));
        r.e.on_param("Vore/Active", Value::Bool(true));
        assert!(sent(&r.run(1), "Vore/Active").is_empty());
        assert_eq!(r.inside(), 1);
        r.eat(VoreKind::Oral, "");
        // Theirs goes off, also in Safety mode: everyone is out.
        r.e.set_safe_mode(true);
        r.e.on_param("Vore/Active", Value::Bool(false));
        assert!(sent(&r.run(1), "Vore/Active").is_empty());
        assert_eq!(r.inside(), 0);
        r.e.set_safe_mode(false);
        // Ours: theirs is told, once each way, and its echo eats nobody.
        let id = r.eat(VoreKind::Oral, "");
        assert_eq!(sent(&r.run(2), "Vore/Active"), [Value::Bool(true)]);
        r.e.on_param("Vore/Active", Value::Bool(true));
        r.run(1);
        assert_eq!(r.inside(), 1);
        r.e.vore_command(VoreCmd::Out { id });
        assert_eq!(sent(&r.run(2), "Vore/Active"), [Value::Bool(false)]);
        r.eat(VoreKind::Breast, "");
        r.eat(VoreKind::Breast, "");
        assert_eq!(sent(&r.run(1), "Vore/People"), [Value::Int(2)]);
        assert!(r.e.vore_holds("Vore/People"), "viewers can't set it");
        r.change(|v| v.enabled = false);
        assert_eq!(sent(&r.run(1), "Vore/People"), [Value::Int(0)]);
    }

    /// One pick for each part of an avatar, on the Body page. One made here before 0.23 still counts.
    #[test]
    fn the_slider_is_the_one_picked_for_the_body() {
        use crate::shape::Part;
        let mut r = Rig::on(&[("VF7_Tummy", ParamKind::Float), ("Belly", ParamKind::Float), ("Odd", ParamKind::Float)], |v| v.anal.on = true);
        let ways = |r: &Rig| r.e.vore.live.ways.iter().map(|w| (w.kind, w.slider.clone())).collect::<Vec<_>>();
        let all = |n: Option<&str>| [VoreKind::Oral, VoreKind::Anal].map(|k| (k, n.map(String::from))).to_vec();
        let id = r.e.avatar.as_ref().unwrap().id.clone();
        let pick = |r: &mut Rig, own: &str, old: &str| {
            let mut s = r.e.integrations().clone();
            s.adult.vore.oral.slider = old.into();
            s.adult.bodies.insert(id.clone(), crate::species::Body { sliders: [(Part::Belly, own.to_owned())].into(), ..Default::default() });
            r.e.set_integrations(s);
            r.run(2);
            assert_eq!(r.e.body_view().shape.iter().find(|p| p.part == Part::Belly).map(|p| p.slider.clone()), ways(r)[0].1, "the figure follows the same one");
        };
        assert_eq!(ways(&r), all(Some("Belly")));
        pick(&mut r, "", "Odd");
        assert_eq!(ways(&r), all(Some("Odd")));
        pick(&mut r, "", "Other avatar's");
        assert_eq!(ways(&r), all(Some("Belly")), "found by itself again");
        // VRCFury's number changes with every upload.
        pick(&mut r, "VF12_Tummy", "Odd");
        assert_eq!(ways(&r), all(Some("VF7_Tummy")));
        pick(&mut r, "Gone", "Odd");
        assert_eq!(ways(&r), all(None));
    }

    /// The names of Killer Kobold's Vore System Advanced 4.0, as VRCFury uploads them: only some keep theirs.
    #[test]
    fn works_with_killer_kobolds_system() {
        let on = |prey: &'static str| -> Vec<(&'static str, ParamKind)> {
            vec![("Belly", ParamKind::Float), ("Carrier", ParamKind::Bool), ("Churn", ParamKind::Bool), ("Squirm", ParamKind::Bool), (prey, ParamKind::Bool), ("VF12_ResizerStomach", ParamKind::Float)]
        };
        let mut r = Rig::on(&on("VF12_Prey"), |v| (v.oral.follow, v.digest, v.hold_min, v.digest_min) = (true, true, 0, 1));
        let ways = r.e.vore.live.ways.clone();
        assert_eq!((ways[0].slider.as_deref(), ways[0].sensor.as_deref()), (Some("Belly"), Some("VF12_Prey")));
        assert_eq!(r.e.vore.live.found.kinds[0], ["Killer Kobold's Vore System"]);
        // Their contact feels someone: ours follows, and the belly grows.
        r.e.on_param("VF12_Prey", Value::Bool(true));
        r.run(10);
        assert_eq!(r.inside(), 1);
        assert!(r.val("Belly") > 0.1);
        // Ours to theirs.
        r.e.vore_command(VoreCmd::Struggle);
        assert_eq!(sent(&r.run(3), "Squirm"), [Value::Bool(true), Value::Bool(false)]);
        assert_eq!(sent(&r.run(15), "Churn"), [Value::Bool(true)], "digesting");
        r.e.on_param("VF12_Prey", Value::Bool(false));
        let out = r.run(5);
        assert_eq!((r.inside(), sent(&out, "Churn")), (0, vec![Value::Bool(false)]));

        // Another number after the next upload, also for one the wearer picked.
        let mut r = Rig::on(&on("VF31_Prey"), |v| v.oral.sensor = "VF12_Prey".into());
        r.e.on_param("VF31_Prey", Value::Bool(true));
        r.run(1);
        assert_eq!(r.inside(), 1);
        // Something else called Prey alone is not taken.
        let r = Rig::on(&[("Prey", ParamKind::Bool), ("Squirm", ParamKind::Bool)], |_| ());
        assert_eq!((&r.e.vore.live.ways[0].sensor, &r.e.vore.squirm), (&None, &None));
    }

    #[test]
    fn an_avatar_with_our_own_names_needs_nothing_picked() {
        let names = ["Size", "Count", "In", "Out", "Struggle"].map(|w| own(VoreKind::Oral, w));
        let kinds = [ParamKind::Float, ParamKind::Int, ParamKind::Bool, ParamKind::Bool, ParamKind::Bool];
        let params: Vec<_> = names.iter().map(String::as_str).zip(kinds).chain([("Belly Size", ParamKind::Float)]).collect();
        let mut r = Rig::on(&params, |_| ());
        let press = |r: &mut Rig, what: &str| {
            r.e.on_param(&own(VoreKind::Oral, what), Value::Bool(false));
            r.e.on_param(&own(VoreKind::Oral, what), Value::Bool(true));
            r.e.on_param(&own(VoreKind::Oral, what), Value::Bool(false));
            r.run(11)
        };
        assert_eq!(sent(&press(&mut r, "In"), &names[1]), [Value::Int(1)]);
        r.run(20);
        assert!(r.val(&names[0]) > 0.3 && r.e.vore.book.was[AV].len() == 1);
        press(&mut r, "Struggle");
        assert_eq!(r.e.vore.book.inside[0].struggles, 1);
        press(&mut r, "In");
        press(&mut r, "Out");
        assert_eq!(r.inside(), 1, "one at a time");
        press(&mut r, "Out");
        assert_eq!((r.inside(), r.val(&names[0]), r.val(&names[1])), (0, 0.0, 0.0));
    }

    #[test]
    fn digesting_someone_in_the_balls_makes_the_next_three_bigger() {
        let mut r = Rig::new(|v| (v.cock.on, v.digest, v.hold_min, v.digest_min) = (true, true, 0, 1));
        let mut s = r.e.integrations().clone();
        (s.adult.sps.enabled, s.adult.sps.recover) = (true, false);
        male(&mut s);
        r.e.set_integrations(s);
        let shot = |r: &Rig| r.e.status().integrations.sps.shot;
        r.run(1);
        let usual = shot(&r);
        r.eat(VoreKind::Oral, "");
        r.run(90);
        assert_eq!((r.inside(), r.e.vore.book.boost, shot(&r)), (0, 0, usual), "only the balls do it");
        r.eat(VoreKind::Cock, "");
        r.run(90);
        assert_eq!((r.e.vore.book.boost, shot(&r)), (3, 3.0 * usual));
        for left in [2, 1, 0, 0] {
            r.e.on_param("OGB/Pen/Shaft/PenOthers", Value::Float(0.8));
            r.run(1);
            assert!(r.e.sps_said(&mut Vec::new(), r.now, None));
            assert_eq!(r.e.vore.book.boost, left);
            r.e.on_param("OGB/Pen/Shaft/PenOthers", Value::Float(0.0));
            r.run(400);
        }
        let sum = r.e.sps_view(r.now).total;
        assert_eq!((sum.came, sum.ml.round()), (4, (10.0 * usual).round()), "three times three, then one");
    }

    #[test]
    fn deep_on_the_plug_only_when_switched_on() {
        let deep = |r: &mut Rig, d: f32, secs| {
            r.e.on_param("OGB/Pen/Shaft/PenOthers", Value::Float(d));
            r.run(secs);
            r.inside()
        };
        let mut r = Rig::new(|v| v.cock.on = true);
        assert_eq!(deep(&mut r, 1.0, 10), 0);
        let mut r = Rig::new(|v| (v.cock.on, v.cock.sps) = (true, true));
        assert_eq!(deep(&mut r, 0.8, 10), 0);
        assert_eq!((deep(&mut r, 1.0, 2), deep(&mut r, 1.0, 2), deep(&mut r, 1.0, 30)), (0, 1, 1));
        assert_eq!((deep(&mut r, 0.5, 1), deep(&mut r, 1.0, 5)), (1, 1), "never left");
        assert_eq!((deep(&mut r, 0.0, 1), deep(&mut r, 1.0, 5)), (1, 2));
        assert!(r.val("Balls Size") > 0.2);
    }

    #[test]
    fn cock_vore_moves_the_balls_of_packs_too() {
        for names in [&["Horse/BallSize", "HorseRadial"][..], &["BallSize", "ShaftSize"], &["DnB_BSize"], &["HeftyBits/JunkBallSize"], &["VF7_NSFW/Horsecock Menu/Customize/Testiclular Fortitude"]] {
            let params: Vec<_> = names.iter().map(|n| (*n, ParamKind::Float)).collect();
            let mut r = Rig::on(&params, |v| (v.cock.on, v.oral.on) = (true, false));
            r.eat(VoreKind::Cock, "");
            r.run(60);
            assert!(r.val(names[0]) > 0.2, "{names:?}");
            r.e.vore_command(VoreCmd::Out { id: r.e.vore.book.inside[0].id });
            r.run(60);
            assert_eq!(r.val(names[0]), 0.0, "{names:?}: back to the wearer's own");
        }
    }

    #[test]
    fn viewers_ask_and_the_wearer_decides() {
        let mut r = Rig::new(|_| {});
        let out = r.ask("ann");
        assert!(out.iter().any(|a| matches!(a, Action::Ui(UiEvent::VoreAsk { name, part: "belly" }) if name == "ann")), "{out:?}");
        assert_eq!((r.inside(), r.ask("ann").len()), (0, 0), "asking twice is one question");
        let out = r.e.vore_command(VoreCmd::Answer { who: "ann".into(), yes: true });
        assert_eq!((answers(&out), r.inside()), (vec![("ann".into(), true)], 1));
        assert!(r.ask("ann").is_empty(), "already in");
        // No is no, for a while.
        r.ask("bo");
        assert_eq!(answers(&r.e.vore_command(VoreCmd::Answer { who: "bo".into(), yes: false })), [("bo".into(), false)]);
        assert_eq!(answers(&r.ask("bo")), [("bo".into(), false)]);
        r.run(301);
        assert!(answers(&r.ask("bo")).is_empty());
        // No answer is no.
        assert_eq!(answers(&r.run(121)), [("bo".into(), false)]);
        // Nobody can answer for someone who didn't ask.
        assert!(r.e.vore_command(VoreCmd::Answer { who: "eve".into(), yes: true }).is_empty());
        assert_eq!(r.inside(), 1);
        for i in 0..MAX_ASKS {
            assert!(answers(&r.ask(&format!("w{i}"))).is_empty());
        }
        assert_eq!(answers(&r.ask("late")).len(), 1);
    }

    #[test]
    fn viewers_are_shut_out_when_they_should_be() {
        let mut r = Rig::new(|_| {});
        r.eat(VoreKind::Oral, "Sam");
        assert_eq!(r.shake("x"), 1);
        assert_eq!(r.shake("y"), 1, "one at a time");
        r.run(3);
        assert_eq!(r.shake("y"), 2);
        r.run(3);
        r.ask("ann");
        let out = r.e.set_safe_mode(true);
        assert_eq!((answers(&out), r.e.vore.felt), (vec![("ann".into(), false)], 0.0));
        assert_eq!((r.shake("x"), answers(&r.ask("cy")).len()), (2, 1));
        r.e.set_safe_mode(false);
        r.e.set_safety(1, true);
        assert_eq!((r.shake("x"), answers(&r.ask("dee")).len()), (2, 1));
        r.e.set_safety(1, false);
        r.e.set_sharing(false, StopReason::Wearer);
        assert_eq!(r.shake("x"), 2);
        r.e.set_sharing(true, StopReason::Wearer);
        r.change(|v| (v.viewers_ask, v.viewers_struggle) = (false, false));
        assert_eq!((r.shake("x"), answers(&r.ask("fay")).len()), (2, 1));
    }

    #[test]
    fn a_struggle_moves_the_belly_and_ends() {
        let mut r = Rig::new(|_| {});
        r.eat(VoreKind::Oral, "");
        r.run(25);
        let rest = r.val("Belly Size");
        r.shake("x");
        let w = writes(&r.run(2), "Belly Size");
        assert!(w.iter().any(|v| v - rest > 0.02) && w.iter().any(|v| rest - v > 0.02), "{w:?}");
        assert!((r.val("Belly Size") - rest).abs() < 0.005);
        assert_eq!(r.e.vore.felt, 0.0);
    }

    #[test]
    fn panels_never_get_a_name() {
        let mut r = Rig::new(|_| {});
        r.eat(VoreKind::Oral, "Secret Fox");
        r.ask("ann");
        r.e.vore_command(VoreCmd::Answer { who: "ann".into(), yes: true });
        let out = r.run(2);
        let last = out.iter().rev().find_map(|a| if let Action::Server(BridgeMsg::Vore { status }) = a { Some(status.clone()) } else { None }).flatten().unwrap();
        assert_eq!(last.inside.iter().map(|g| g.who.as_deref()).collect::<Vec<_>>(), [None, Some("ann")]);
        assert_eq!((last.ask.as_slice(), last.struggle, last.digests), ([VoreKind::Oral].as_slice(), true, false));
        assert!(!format!("{out:?}").replace("SaveVore", "").contains("Secret Fox") || out.iter().all(|a| !matches!(a, Action::Server(m) if format!("{m:?}").contains("Sam"))));
        // Stopped: gone at once.
        r.e.set_sharing(false, StopReason::Wearer);
        assert!(r.run(1).contains(&Action::Server(BridgeMsg::Vore { status: None })));
    }

    #[test]
    fn the_belly_of_a_pregnancy_is_used_on_top_of_it() {
        use nyamote_protocol::rules::VPS_STAGE;
        let mut r = Rig::on(&[(VPS_STAGE, ParamKind::Float), (PREG_EXTRA, ParamKind::Float)], |_| {});
        r.eat(VoreKind::Oral, "");
        r.run(25);
        assert!((r.val(PREG_EXTRA) - 1.0 / 3.0).abs() < 0.005);
        assert_eq!(r.val(VPS_STAGE), 0.0);
        let mut s = r.e.integrations().clone();
        s.adult.pregnancy.enabled = true;
        s.adult.pregnancy.plan.run = true;
        r.e.set_vrchat(super::super::Vrc::Files);
        r.e.set_integrations(s);
        for _ in 0..20 {
            r.run(1);
            r.e.preg_tick(r.now);
        }
        assert!(r.val(PREG_EXTRA) > 0.3, "the pregnancy leaves it alone");
        r.e.vore_command(VoreCmd::OutAll);
        r.run(5);
        assert_eq!(r.val(PREG_EXTRA), 0.0);
    }

    #[test]
    fn the_chatbox_line_needs_its_switches() {
        let mut r = Rig::new(|v| v.chatbox = true);
        let said = |out: &[Action]| out.iter().filter_map(|a| if let Action::Osc(OscOut::Chatbox(t)) = a { Some(t.clone()) } else { None }).collect::<Vec<_>>();
        r.eat(VoreKind::Oral, "Sam");
        assert!(said(&r.run(5)).is_empty());
        let mut s = r.e.integrations().clone();
        s.chatbox.enabled = true;
        r.e.set_integrations(s);
        assert_eq!(said(&r.run(5)), ["♡ 1 inside for 0 min"]);
        r.e.vore_command(VoreCmd::OutAll);
        assert_eq!(said(&r.run(5)), [""]);
    }
}
