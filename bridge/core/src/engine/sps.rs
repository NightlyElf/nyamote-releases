//! SPS stats: reads the avatar's sockets and plugs, keeps the wearer's book, tells the panels what the
//! wearer picked, and writes a line in the VRChat chatbox when they want one.

use std::time::Instant;

use nyamote_protocol::bridge::{BridgeMsg, SpsNow, SpsRecords, SpsStats, SpsSum, SpsZone};
use nyamote_protocol::tuning::Tuning;
use nyamote_protocol::value::{ParamKind, Value};
use rand::Rng;
use serde::Serialize;

use super::cocks::Cock;
use super::{Action, Engine, OscOut};
use crate::depth::{self, Zone, ZoneKind};
use crate::integrations::xsoverlay::Topic;
use crate::pregnancy::Plan;
use crate::species::{balls_factor, Body};
use crate::spstats::{amount, Book, Reading, Records, Sum, Tracker, View};

/// The window hears about a change at most this often, the server a little less.
const SHOW_EVERY: i64 = 500;
const SEND_EVERY: i64 = 1000;
const SAVE_EVERY: i64 = 60_000;
/// VRChat mutes the chatbox for 30 seconds or more when lines come too fast. It doesn't say how fast that is; people
/// report it at one in 1.5 seconds, so we stay well away from that.
const CHAT_EVERY: i64 = 5000;
/// Captions have to keep up with someone talking.
const TALK_EVERY: i64 = 2500;
/// Lines wait while a world loads: VRChat keeps them and sends them all at once after. No longer than this, in case
/// the log never says that it is done.
const LOADS_FOR: i64 = 120_000;
/// VRChat hides a line after a while, so an unchanged one is sent again.
const CHAT_AGAIN: i64 = 20_000;
/// The line goes away this long after the last contact.
const CHAT_AFTER: i64 = 30_000;
/// VRChat's own limit. It counts like UTF-16, so most emoji are two.
pub const CHAT_MAX: usize = 144;
/// How long a change someone made is shown, and how many at once.
const CHANGED_FOR: i64 = 10_000;
const CHANGED_MOST: usize = 3;
/// Zones a panel lists.
const PANEL_ZONES: usize = 8;

/// What the window shows live.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct SpsLive {
    /// Sockets and plugs on this avatar.
    pub zones: usize,
    /// Someone is in now, how deep (percent) and how fast (thrusts per minute).
    pub active: bool,
    pub depth: u8,
    pub pace: u16,
    /// The session going on: thrusts, and seconds from its first to its last contact.
    pub session: Option<(u64, u64)>,
    /// What the wearer would come now, all cocks together, in ml; 0 when that isn't counted.
    pub shot: f64,
    /// What it goes by: the height in metres, if VRChat told it, and how full they are in percent.
    pub tall: Option<f32>,
    /// The wearer's own size of the balls that empty, in percent. None: no slider, or that is off.
    pub empties: Option<u8>,
    pub full: u8,
    /// Each cock of theirs, when they have more than one.
    pub cocks: Vec<CockLive>,
    /// The avatar's cum effect, or one per cock.
    pub effect: Option<String>,
    /// How it gets hard, its throbbing, and what fills its condom.
    pub erect: Option<String>,
    pub throb: Option<String>,
    pub condom: Option<String>,
    /// Goes up when the book changed in another way: a session closed, the wearer finished, or a reset.
    pub rev: u32,
}

/// One of several cocks: what it would come now, and how full it is.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct CockLive {
    pub name: String,
    pub shot: f64,
    pub full: u8,
}

/// What a cock comes now: ml, and whether eggs come with it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Shot {
    pub ml: f64,
    eggs: bool,
    /// The share of a full one, and the minutes it takes to fill up; none when that is off.
    pub(super) full: f64,
    rest: Option<u16>,
}

#[derive(Debug, Default)]
pub(super) struct Sps {
    pub(super) book: Book,
    /// The avatar's zones, when something here wants them: the stats, the thrust counter or a pregnancy.
    pub zones: Vec<Zone>,
    tracker: Tracker,
    /// The wearer's own, each followed by itself. There is always one.
    pub cocks: Vec<Cock>,
    /// The avatar they were noticed on, and when they were last looked at.
    pub cocks_of: String,
    pub cocks_at: i64,
    pub live: SpsLive,
    /// What people watching changed lately, newest first, and since when it shows.
    changed: Vec<(String, i64)>,
    shown_at: i64,
    sent: Option<SpsStats>,
    sent_at: i64,
    saved_at: i64,
    /// The chatbox line VRChat shows now; empty for none.
    chat: String,
    chat_at: i64,
    /// A world is loading, and since when.
    loading: bool,
    loading_at: i64,
}

impl Sps {
    /// These cocks of the wearer finished, in the session going on: how many eggs came with each. `None` without one.
    pub(super) fn came(&mut self, done: &[(usize, Shot)], now: i64, tune: &Tuning) -> Option<Vec<u32>> {
        let mut all = Vec::new();
        for (i, shot) in done {
            let eggs = if shot.eggs { rand::thread_rng().gen_range(tune.eggs[0]..=tune.eggs[1]) } else { 0 };
            if !self.book.came(self.cocks.get(*i).map_or("", |c| &c.name), shot.ml, u64::from(eggs)) {
                return None;
            }
            all.push(eggs);
            if let Some(mins) = shot.rest {
                self.book.reserve_mut(*i).finish(now, mins, tune.keeps, tune.least);
            }
        }
        self.live.rev += 1;
        Some(all)
    }

    /// Which plugs count as the wearer's own cocks.
    pub(super) fn follow_cocks(&mut self, names: std::collections::BTreeSet<String>) {
        self.tracker.cocks = names;
    }
}

/// Contact that makes someone a partner.
fn partner_ms(secs: u16) -> u64 {
    u64::from(secs.clamp(5, 600)) * 1000
}

fn secs(ms: u64) -> u32 {
    (ms / 1000).min(u64::from(u32::MAX)) as u32
}

fn wire_sum(s: &Sum) -> SpsSum {
    SpsSum { thrusts: s.thrusts, secs: s.ms / 1000, sessions: s.sessions }
}

fn percent(d: f32) -> u8 {
    (d * 100.0).round().clamp(0.0, 100.0) as u8
}

/// `4:05`, or `1:04:05`.
pub(super) fn clock(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// The wearer's line with the numbers filled in.
pub(super) fn chat_line(text: &str, vals: &[(&str, String)]) -> String {
    let mut out = text.to_owned();
    for (k, v) in vals {
        out = out.replace(&format!("{{{k}}}"), v);
    }
    // No line breaks of any kind: VRChat shows 9 lines at most.
    let mut left = CHAT_MAX;
    out.chars()
        .filter(|c| !c.is_control() && !matches!(c, '\u{2028}' | '\u{2029}'))
        .take_while(|c| {
            let fits = c.len_utf16() <= left;
            left = left.saturating_sub(c.len_utf16());
            fits
        })
        .collect()
}

impl Sps {
    /// How deep anyone is, on the wearer's side or theirs.
    pub fn tracker_depth(&self) -> f32 {
        self.tracker.depth
    }

    /// Thrusts a minute now.
    pub fn pace(&self, now: i64) -> u16 {
        self.tracker.pace(now)
    }
}

impl Engine {
    /// The stats kept so far, from the file.
    pub fn set_sps_book(&mut self, book: Book) {
        self.sps.book = book;
    }

    pub fn sps_view(&self, now: i64) -> View {
        // The stats go by the names of the holes, over all avatars.
        let picked = self.integ.settings.adult.bodies.values().flat_map(|b| b.pussy.iter().cloned()).collect();
        let cocks = self.integ.settings.adult.bodies.values().flat_map(|b| b.cocks.keys().cloned()).collect();
        View { size: self.size_view(), ..View::of(&self.sps.book, now, &picked, &cocks) }
    }

    /// Another PC's stats in place of these. The session going on here is over.
    pub(super) fn sps_swap(&mut self, book: Book) {
        self.sps.book = book;
        self.sps.tracker.clear();
        self.taken.clear();
        self.sps.live.rev += 1;
        (self.sps.shown_at, self.sps.sent_at) = (0, 0);
    }

    /// Everything back to zero, the session going on too.
    pub fn sps_reset(&mut self) -> Vec<Action> {
        self.sps.book = Book::default();
        self.sps.tracker.clear();
        self.taken.clear();
        self.sps.live.rev += 1;
        self.sps.shown_at = 0;
        self.sps.sent_at = 0;
        self.close_forget_swallowed();
        vec![Action::SaveSps(Box::default())]
    }

    /// Another instance: whoever comes now is someone new.
    pub(super) fn new_company(&mut self) {
        self.sps.tracker.new_partner();
        self.near_forget();
    }

    /// The book changed in the middle of a session: keep it, and let the window read it again.
    pub(super) fn sps_changed(&mut self, out: &mut Vec<Action>) {
        self.sps.live.rev += 1;
        out.push(Action::SaveSps(Box::new(self.sps.book.clone())));
    }

    /// The avatar or the settings changed: which zones are there now.
    pub(super) fn refresh_sps(&mut self) {
        let on = self.integ.settings.adult.sps.enabled || self.integ.settings.adult.thrust.enabled || self.preg_wants_zones() || self.voice_on() || self.vore_wants_zones() || self.kink_wants_zones();
        let found = match &self.avatar {
            Some(a) if on => depth::zones(a.params.keys().map(String::as_str)),
            _ => Vec::new(),
        };
        let s = &mut self.sps;
        if found.len() != s.zones.len() || found.iter().zip(&s.zones).any(|(a, b)| !a.same(b)) {
            s.zones = found;
            s.tracker.forget_zones();
            self.taken.forget_holes();
        }
        s.shown_at = 0;
        self.sps.tracker.pussy = self.body().map(|b| b.pussy.clone()).unwrap_or_default();
        self.refresh_body();
        self.refresh_cocks();
        self.refresh_vore();
        self.refresh_kink();
        self.refresh_react();
        self.refresh_cum();
        self.refresh_robot();
        self.refresh_sweat();
        self.refresh_musk();
        self.refresh_arousal();
    }

    /// By their height, species and balls, how long this cock rested, and who they digested. For any avatar of theirs.
    pub(super) fn shot_of(&self, body: Option<&Body>, tall: Option<f32>, balls: Option<f32>, cock: usize, now: i64) -> Shot {
        let (species, tune) = (body.map(Body::kind).unwrap_or_default(), self.tune());
        let cfg = &self.integ.settings.adult.sps;
        let (more, sooner) = self.kink_more();
        let rest = cfg.recover.then_some(cfg.recover_min.clamp(5, 600) / sooner);
        let full = rest.map_or(1.0, |mins| self.sps.book.reserve_of(cock).now(now, mins, tune.least));
        let ml = amount(tall, tune.ml) * tune.kind(species).times() * balls_factor(balls, tune.balls) * self.vore_boost() * more * full;
        Shot { ml, eggs: body.is_some_and(|b| b.lays(tune)), full, rest }
    }

    /// Called every ~50 ms. True when the window has something new to show.
    pub fn sps_tick(&mut self, now: i64) -> (Vec<Action>, bool) {
        let mut out = Vec::new();
        self.rehearse_tick(&mut out, now);
        let cfg = self.integ.settings.adult.sps.clone();
        let due = self.sps.shown_at == 0 || !(0..SHOW_EVERY).contains(&(now - self.sps.shown_at));
        if due && !self.sps.zones.is_empty() && (cfg.enabled || self.integ.settings.adult.thrust.enabled || (self.voice_on() && !self.preg.loading)) {
            self.sps_wake(&mut out);
        }
        // One reading for everyone: a zone learns a plug's length from one reading to the next.
        let mut zones = std::mem::take(&mut self.sps.zones);
        let mut depths: Vec<[f32; 2]> = match &self.avatar {
            Some(a) => zones.iter_mut().map(|z| z.read(|n| a.values.get(n).map(|v| v.as_f32()))).collect(),
            None => Vec::new(),
        };
        self.rehearse_depths(&zones, &mut depths, now);
        let deepest = depths.iter().flatten().copied().fold(0.0, f32::max);
        self.count_depth(deepest, Instant::now());
        self.cocks_watch(&zones, &depths, now);
        self.preg_watch(&mut out, &zones, &depths, now);
        self.calm_tick(&mut out, now);
        let kink = self.kink_tick(&mut out, &zones, &depths, now);
        let vore = self.vore_tick(&mut out, &zones, &depths, now) || kink;
        self.cum_tick(&mut out, &zones, &depths, now);
        let vore = self.arousal_tick(&mut out, deepest, now) || vore;
        self.react_tick(&mut out, now);
        let vore = self.robot_tick(&mut out, deepest, now) || vore;
        let vore = self.sweat_tick(&mut out, now) || vore;
        let vore = self.musk_tick(&mut out, now) || vore;
        if self.near_tick(&mut out, &zones, &depths, now) {
            self.vore_save(&mut out);
        }
        let vore = self.close_tick(&mut out, now) || vore;
        self.stream_tick(&mut out, now);
        self.vest_tick(&mut out, deepest, now);
        self.voice_watch(&mut out, &zones, &depths, now);
        self.teach_tick(&mut out, now);
        self.size_watch(&mut out, now);
        super::height::one_height(&mut out, 0);
        // A safety trigger or a break lets go of it.
        out.extend(self.drive_leash());
        self.caption_watch(&mut out, now);
        self.count_news(&mut out);
        self.changed_tick(now);
        let body = due && self.body_changed();
        if due {
            self.body_keep(&mut out, now);
        }
        if !cfg.enabled {
            self.sps.zones = zones;
            if due {
                self.sps.shown_at = now;
            }
            if self.sps.book.now.is_some() {
                self.sps_close(&mut out);
            }
            let line = self.chat_now(now, false);
            self.sps_chat(&mut out, now, line);
            self.sps_send(&mut out, now, None);
            let quiet = SpsLive { rev: self.sps.live.rev, ..SpsLive::default() };
            let new = self.sps.live != quiet || body || vore;
            self.sps.live = quiet;
            return (out, new);
        }
        self.taken_watch(&mut out, &zones, &depths, now);
        let readings: Vec<Reading> =
            zones.iter().zip(depths).map(|(z, depth)| Reading { kind: z.kind, name: &z.name, depth }).collect();
        let cock = self.has_cock();
        // Rounded, so the window isn't redrawn for a hair.
        let tall = self.last_tall().filter(|_| cock).map(|m| (m * 100.0).round() / 100.0);
        let s = &mut self.sps;
        s.tracker.rhythm = cfg.rhythm;
        let idle = i64::from(cfg.idle_min.clamp(1, 60)) * 60_000;
        let (records, sessions) = (s.book.records.clone(), s.book.total.sessions);
        s.tracker.partner_ms = cfg.partners.then(|| partner_ms(cfg.partner_s));
        let closed = s.tracker.step(&mut s.book, now, &readings, idle);
        // Told from how it ends, like someone finishing in the wearer.
        let mut done = Vec::new();
        for (i, c) in s.cocks.iter_mut().enumerate().filter(|_| cock) {
            if c.finish.step(c.depth[0].max(c.depth[1]), &Plan::default(), now) {
                done.push(i);
            }
        }
        s.zones = zones;
        let more = self.vore_boost() > 1.0;
        let came = !done.is_empty() && self.cocks_came(&mut out, &done, now);
        let s = &mut self.sps;
        if closed {
            s.live.rev += 1;
        }
        if closed || came || (s.book.now.is_some() && !(0..SAVE_EVERY).contains(&(now - s.saved_at))) {
            s.saved_at = now;
            out.push(Action::SaveSps(Box::new(s.book.clone())));
        }
        if came {
            for i in done {
                self.cum_start(&mut out, false, more, Some(i));
            }
        }
        if closed && self.sps.book.total.sessions > sessions {
            self.sps_news(&mut out, &records);
        }
        let by_arousal = self.arousal_level().filter(|_| self.hard_by_arousal());
        let cum_arousal = self.arousal_level().filter(|_| self.cum_by_arousal());
        let s = &mut self.sps;
        if !due && !closed {
            return (out, vore);
        }
        s.shown_at = now;
        let shots = if cock { self.shots(now) } else { Vec::new() };
        let once: Vec<Shot> = self.all_at_once().into_iter().filter_map(|i| shots.get(i).copied()).collect();
        let empties = self.balls_own();
        let s = &mut self.sps;
        let session = s.book.now.as_ref().map(|n| (n.sum.thrusts, (n.length_ms() / 1000) as u64));
        let live = SpsLive {
            empties,
            zones: s.zones.len(),
            active: s.tracker.depth > 0.0,
            depth: percent(s.tracker.depth),
            pace: s.tracker.pace(now),
            session,
            shot: once.iter().map(|s| s.ml).sum(),
            tall,
            full: percent(once.iter().map(|s| s.full as f32).sum::<f32>() / once.len().max(1) as f32),
            cocks: if shots.len() > 1 { s.cocks.iter().zip(&shots).map(|(c, s)| CockLive { name: c.name.clone(), shot: s.ml, full: percent(s.full as f32) }).collect() } else { Vec::new() },
            effect: self.cum.shown().or(cum_arousal),
            throb: self.react.parts.throb.clone().or_else(|| self.react.parts.throb_speed.clone()),
            erect: self.react.parts.erect.as_ref().map(|e| e.name.clone()).or(by_arousal),
            condom: self.react.parts.fill.as_ref().map(|f| f.0.clone()),
            rev: s.live.rev,
        };
        let new = s.live != live || body || vore;
        s.live = live;

        let stats = (self.sharing && cfg.show.any()).then(|| self.sps_stats(now));
        self.sps_send(&mut out, now, stats);
        let line = self.chat_now(now, true);
        self.sps_chat(&mut out, now, line);
        (out, new)
    }

    /// The wearer finishing is counted here.
    pub(super) fn sps_cock(&self) -> bool {
        self.integ.settings.adult.sps.enabled && self.has_cock()
    }

    /// They said that they finished: that is all of their cocks at once, or only this one. True when one counted, false
    /// when it was already.
    pub(super) fn sps_said(&mut self, out: &mut Vec<Action>, now: i64, only: Option<usize>) -> bool {
        if !self.sps_cock() || self.sps.book.now.is_none() {
            return false;
        }
        let which = only.map_or_else(|| self.all_at_once(), |i| vec![i]);
        let done: Vec<usize> = which.into_iter().filter(|i| self.sps.cocks.get_mut(*i).is_some_and(|c| c.finish.said(now))).collect();
        if !self.cocks_came(out, &done, now) {
            return false;
        }
        self.sps.saved_at = now;
        out.push(Action::SaveSps(Box::new(self.sps.book.clone())));
        true
    }

    /// A session ended: its numbers for XSOverlay, and the records it broke.
    fn sps_news(&mut self, out: &mut Vec<Action>, before: &Records) {
        let Some(n) = self.sps.book.sessions.back() else { return };
        let mut body = format!("{} thrusts in {}", n.sum.thrusts, clock((n.length_ms() / 1000) as u64));
        let r = &self.sps.book.records;
        let broke = [
            (r.longest_ms > before.longest_ms, "longest"),
            (r.most_thrusts > before.most_thrusts, "most thrusts"),
            (r.fastest > before.fastest, "fastest"),
        ];
        let broke: Vec<&str> = broke.iter().filter(|b| b.0).map(|b| b.1).collect();
        if !broke.is_empty() && before.most_thrusts > 0 {
            body = format!("{body}. New record: {}", broke.join(", "));
        }
        self.vr(out, Topic::Sps, 0, "Session over", body);
    }

    /// Some avatars send their contacts only after this is on.
    pub(super) fn sps_wake(&mut self, out: &mut Vec<Action>) {
        let Some(a) = self.avatar.as_mut() else { return };
        for flag in ["OGB_ENABLED", "OGB/Enabled"] {
            let off = a.params.get(flag).is_some_and(|p| p.access.writable() && p.kind == ParamKind::Bool)
                && !a.values.get(flag).is_some_and(|v| v.as_f32() != 0.0);
            if off {
                // VRChat's echo is then not a change.
                a.values.insert(flag.to_owned(), Value::Bool(true));
                out.push(Action::Osc(OscOut::Param { name: flag.to_owned(), value: Value::Bool(true) }));
            }
        }
    }

    fn sps_close(&mut self, out: &mut Vec<Action>) {
        self.sps.book.finish();
        self.sps.tracker.clear();
        self.sps.live.rev += 1;
        out.push(Action::SaveSps(Box::new(self.sps.book.clone())));
        // Some achievements come from the stats.
        if self.integ.settings.pregnancy_on() {
            self.preg.dirty = true;
            self.preg_save(out);
        }
    }

    /// The bridge is closing: keep the session and take the line out of the chatbox.
    pub fn sps_end(&mut self) -> Vec<Action> {
        let mut out = Vec::new();
        if self.sps.book.now.is_some() {
            self.sps_close(&mut out);
        }
        self.sps_chat(&mut out, i64::MAX, None);
        out
    }

    /// Only what the wearer lets viewers see.
    fn sps_stats(&self, now: i64) -> SpsStats {
        let (s, show) = (&self.sps, &self.integ.settings.adult.sps.show);
        let b = s.book.with_now();
        SpsStats {
            now: show.now.then(|| SpsNow { active: s.live.active, depth: s.live.depth, pace: s.live.pace }),
            session: show.session.then(|| match &s.book.now {
                Some(n) => SpsSum { thrusts: n.sum.thrusts, secs: (n.length_ms() / 1000) as u64, sessions: 0 },
                None => SpsSum::default(),
            }),
            today: show.today.then(|| wire_sum(&b.last_days(1, now))),
            week: show.today.then(|| wire_sum(&b.last_days(7, now))),
            total: show.total.then(|| wire_sum(&b.total)),
            records: show.records.then(|| SpsRecords {
                longest: secs(b.records.longest_ms.max(0) as u64),
                most: b.records.most_thrusts,
                fastest: b.records.fastest,
                deepest: percent(b.total.deepest),
            }),
            solo: show.split.then_some(b.total.solo),
            partner: show.split.then(|| b.total.thrusts - b.total.solo),
            zones: if show.zones {
                let mut z: Vec<_> = b.zones.iter().filter(|z| z.sum.thrusts > 0).collect();
                z.sort_by_key(|z| std::cmp::Reverse(z.sum.thrusts));
                z.into_iter()
                    .take(PANEL_ZONES)
                    .map(|z| SpsZone { name: z.name.clone(), plug: z.kind == ZoneKind::Plug, thrusts: z.sum.thrusts, secs: z.sum.ms / 1000 })
                    .collect()
            } else {
                Vec::new()
            },
        }
    }

    fn sps_send(&mut self, out: &mut Vec<Action>, now: i64, stats: Option<SpsStats>) {
        // Hiding them does not wait.
        if !self.connected || self.sps.sent == stats || (stats.is_some() && (0..SEND_EVERY).contains(&(now - self.sps.sent_at))) {
            return;
        }
        self.sps.sent = stats.clone();
        self.sps.sent_at = now;
        out.push(Action::Server(BridgeMsg::SpsStats { stats }));
    }

    /// A new connection: the server knows nothing yet.
    pub(super) fn sps_unsent(&mut self) {
        self.sps.sent = None;
        self.sps.sent_at = 0;
    }

    /// What the chatbox shows now: one line, what the wearer says first, then the pregnancy's, and who is inside last. Nothing while the Chatbox integration is off.
    fn chat_now(&self, now: i64, sps: bool) -> Option<String> {
        if !self.integ.settings.chatbox.enabled {
            return None;
        }
        self.caption_line().or_else(|| self.changed_line()).or_else(|| self.preg_line(now)).or_else(|| if sps { self.sps_line(now) } else { None }).or_else(|| self.vore_line(now))
    }

    /// Someone watching changed something: only the wearer's own label goes in the line, and none that reads as NSFW.
    pub(super) fn on_changed(&mut self, what: &str) {
        let what: String = what.split_whitespace().collect::<Vec<_>>().join(" ").chars().filter(|c| !c.is_control()).take(40).collect();
        let c = &self.integ.settings.chatbox;
        if what.is_empty() || !(c.enabled && c.changes) || self.safe_mode || !self.sharing || nyamote_protocol::prefabs::is_adult(&what) {
            return;
        }
        let list = &mut self.sps.changed;
        list.retain(|(w, _)| *w != what);
        list.insert(0, (what, 0));
        list.truncate(CHANGED_MOST);
    }

    /// Drop the changes that were shown long enough. The clock of a new one starts here.
    fn changed_tick(&mut self, now: i64) {
        let c = &self.integ.settings.chatbox;
        if !(c.enabled && c.changes) || self.safe_mode || !self.sharing {
            self.sps.changed.clear();
        }
        for (_, at) in &mut self.sps.changed {
            if *at == 0 {
                *at = now;
            }
        }
        self.sps.changed.retain(|(_, at)| (0..CHANGED_FOR).contains(&(now - at)));
    }

    fn changed_line(&self) -> Option<String> {
        let names: Vec<_> = self.sps.changed.iter().map(|(w, _)| w.as_str()).collect();
        (!names.is_empty()).then(|| chat_line(&format!("Someone changed: {}", names.join(", ")), &[]))
    }

    /// The line with the stats, if there should be one.
    fn sps_line(&self, now: i64) -> Option<String> {
        let cfg = &self.integ.settings.adult.sps;
        let n = self.sps.book.now.as_ref()?;
        if !cfg.chatbox || self.safe_mode || self.avatar.is_none() || n.sum.thrusts == 0 || now - n.end > CHAT_AFTER {
            return None;
        }
        let b = self.sps.book.with_now();
        let line = chat_line(
            &cfg.chat_text,
            &[
                ("thrusts", n.sum.thrusts.to_string()),
                ("time", clock((n.length_ms() / 1000) as u64)),
                ("pace", self.sps.live.pace.to_string()),
                ("depth", self.sps.live.depth.to_string()),
                ("today", b.last_days(1, now).thrusts.to_string()),
                ("total", b.total.thrusts.to_string()),
            ],
        );
        (!line.trim().is_empty()).then_some(line)
    }

    /// The log said that a world loads, or that someone is there, so it is done.
    pub(super) fn chat_loads(&mut self, loading: bool) {
        if loading != self.sps.loading {
            (self.sps.loading, self.sps.loading_at) = (loading, 0);
        }
    }

    fn sps_chat(&mut self, out: &mut Vec<Action>, now: i64, line: Option<String>) {
        let every = if self.caption_line().is_some() { TALK_EVERY } else { CHAT_EVERY };
        let s = &mut self.sps;
        let line = line.unwrap_or_default();
        if s.loading {
            if s.loading_at == 0 {
                s.loading_at = now;
            }
            if (0..LOADS_FOR).contains(&(now - s.loading_at)) {
                return;
            }
            s.loading = false;
        }
        let since = now.saturating_sub(s.chat_at);
        let again = !line.is_empty() && since >= CHAT_AGAIN;
        if (line == s.chat && !again) || (0..every).contains(&since) {
            return;
        }
        s.chat = line.clone();
        s.chat_at = now;
        out.push(Action::Osc(OscOut::Chatbox(line)));
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{desc_with, ready};
    use super::*;
    use crate::integrations::IntegrationSettings;
    use nyamote_protocol::bridge::{ServerMsg, StopReason};

    const T0: i64 = 1_790_000_000_000;
    const PARAMS: &[(&str, ParamKind)] =
        &[("OGB/Orf/A/PenOthers", ParamKind::Float), ("OGB/Orf/A/PenSelf", ParamKind::Float), ("OGB_ENABLED", ParamKind::Bool)];

    struct Rig {
        e: Engine,
        now: i64,
    }

    impl Rig {
        fn new(change: impl Fn(&mut crate::integrations::SpsSettings)) -> Self {
            let mut e = ready();
            let mut s = IntegrationSettings::default();
            (s.adult.sps.enabled, s.chatbox.enabled) = (true, true);
            change(&mut s.adult.sps);
            e.set_integrations(s);
            e.on_avatar(desc_with(PARAMS));
            Self { e, now: T0 }
        }

        fn ticks(&mut self, n: usize) -> Vec<Action> {
            (0..n)
                .flat_map(|_| {
                    self.now += 50;
                    self.e.sps_tick(self.now).0
                })
                .collect()
        }

        fn thrusts(&mut self, n: usize) -> Vec<Action> {
            let mut out = Vec::new();
            for _ in 0..n {
                for d in [0.8, 0.3] {
                    self.e.on_param("OGB/Orf/A/PenOthers", Value::Float(d));
                    out.extend(self.ticks(5));
                }
            }
            out
        }

        fn leave(&mut self) {
            self.e.on_param("OGB/Orf/A/PenOthers", Value::Float(0.0));
        }
    }

    fn stats(out: &[Action]) -> Vec<Option<SpsStats>> {
        out.iter().filter_map(|a| if let Action::Server(BridgeMsg::SpsStats { stats }) = a { Some(stats.clone()) } else { None }).collect()
    }

    fn chats(out: &[Action]) -> Vec<String> {
        out.iter().filter_map(|a| if let Action::Osc(OscOut::Chatbox(t)) = a { Some(t.clone()) } else { None }).collect()
    }

    #[test]
    fn what_people_change_shows_for_a_while_without_who() {
        let mut r = Rig::new(|_| {});
        let changed = |r: &mut Rig, what: &str| {
            r.e.on_server(ServerMsg::Changed { what: what.into() }, Instant::now());
        };
        changed(&mut r, "Hat");
        assert!(chats(&r.ticks(200)).is_empty(), "off until the wearer wants it");
        let mut s = r.e.integrations().clone();
        s.chatbox.changes = true;
        r.e.set_integrations(s);
        for what in ["Glasses", "Hat", "Tail\nwag", "Cock size", "Hat", "Ears"] {
            changed(&mut r, what);
        }
        assert_eq!(chats(&r.ticks(1)), ["Someone changed: Ears, Hat, Tail wag"], "the newest three, nothing NSFW");
        assert_eq!(chats(&r.ticks(400)), [""], "gone after ten seconds");
        changed(&mut r, "Hat");
        r.e.set_safe_mode(true);
        changed(&mut r, "Ears");
        assert!(chats(&r.ticks(400)).iter().all(String::is_empty), "nothing in Safety mode");
    }

    #[test]
    fn the_wearer_finishing_counts_by_their_height() {
        for cock in [true, false] {
            let mut r = Rig::new(|s| s.recover = false);
            if !cock {
                let mut s = r.e.integrations().clone();
                s.adult.bodies.insert(crate::engine::tests::AV.into(), Body { build: crate::shape::Build::Female, ..Body::default() });
                r.e.set_integrations(s);
            }
            r.e.on_avatar(desc_with(&[("OGB/Pen/P/PenOthers", ParamKind::Float), (nyamote_protocol::rules::HEIGHT_PARAM, ParamKind::Float)]));
            let finish = |r: &mut Rig| {
                for d in [0.9, 0.3].repeat(16).into_iter().chain([0.9]) {
                    r.e.on_param("OGB/Pen/P/PenOthers", Value::Float(d));
                    r.ticks(5);
                }
                let had = r.e.sps.book.now.as_ref().map_or(0, |n| n.sum.came);
                r.ticks(80);
                r.e.on_param("OGB/Pen/P/PenOthers", Value::Float(0.0));
                let out = r.ticks(1300);
                // Saved with the finish in it, not only a minute later.
                let first = out.iter().find_map(|a| if let Action::SaveSps(b) = a { Some(b.clone()) } else { None });
                assert!(!cock || first.is_some_and(|b| b.now.map_or(b.sessions.back().map_or(0, |s| s.sum.came), |n| n.sum.came) > had));
            };
            finish(&mut r);
            r.e.on_param(nyamote_protocol::rules::HEIGHT_PARAM, Value::Float(3.2));
            finish(&mut r);
            let sum = r.e.sps_view(r.now).total;
            assert_eq!((sum.came, sum.ml.round()), if cock { (2, 1125.0) } else { (0, 0.0) }, "125 ml, then eight times that");
        }
    }

    #[test]
    fn each_finish_is_less_until_they_rested() {
        let mut r = Rig::new(|_| {});
        r.e.on_avatar(desc_with(&[("OGB/Pen/P/PenOthers", ParamKind::Float), (nyamote_protocol::rules::HEIGHT_PARAM, ParamKind::Float)]));
        r.ticks(20);
        let live = |r: &Rig| r.e.status().integrations.sps;
        assert_eq!((live(&r).shot.round(), live(&r).full, live(&r).tall), (125.0, 100, None));
        r.e.on_param(nyamote_protocol::rules::HEIGHT_PARAM, Value::Float(1.6));
        let finish = |r: &mut Rig| {
            r.e.on_param("OGB/Pen/P/PenOthers", Value::Float(0.8));
            r.ticks(5);
            assert!(r.e.sps_said(&mut Vec::new(), r.now, None));
            r.e.on_param("OGB/Pen/P/PenOthers", Value::Float(0.0));
            // A bit more than a minute, so the next one counts.
            r.ticks(1300);
        };
        finish(&mut r);
        // 60 % is left, and about 3 % came back since.
        assert_eq!((live(&r).full, live(&r).tall), (63, Some(1.6)));
        assert!((live(&r).shot - 125.0 * 0.63).abs() < 1.0, "{}", live(&r).shot);
        finish(&mut r);
        let less = live(&r).full;
        assert!((35..=45).contains(&less), "{less}");
        let sum = r.e.sps_view(r.now).total;
        assert_eq!((sum.came, sum.ml.round()), (2, (125.0f64 * 1.63).round()));

        // Off: always a full one. Back on, it goes on from where it was.
        let set = |r: &mut Rig, on: bool| {
            let mut s = r.e.integrations().clone();
            s.adult.sps.recover = on;
            r.e.set_integrations(s);
            r.ticks(20);
        };
        set(&mut r, false);
        assert_eq!((live(&r).shot.round(), live(&r).full), (125.0, 100));
        set(&mut r, true);
        assert!(live(&r).full < 50);
        r.now += 30 * 60_000;
        r.ticks(20);
        assert_eq!((live(&r).shot.round(), live(&r).full), (125.0, 100), "rested");
    }

    #[test]
    fn the_species_and_the_balls_change_how_much() {
        use crate::engine::tests::AV;
        use crate::species::Species;
        let mut r = Rig::new(|_| {});
        r.e.on_avatar(desc_with(&[("OGB/Pen/HorseCock/PenOthers", ParamKind::Float), ("Cock/BallSize", ParamKind::Float)]));
        r.ticks(20);
        let live = |r: &Rig| r.e.status().integrations.body;
        let shot = |r: &Rig| r.e.status().integrations.sps.shot.round();
        let l = live(&r);
        assert_eq!((shot(&r), l.species, l.eggs), (125.0, Species::Humanoid, false), "only a suggestion so far");
        assert_eq!(l.suggest, [(Species::Equine, "HorseCock".into())]);
        assert_eq!(l.balls, Some(("Cock/BallSize".into(), 0)));
        r.e.on_param("Cock/BallSize", Value::Float(0.5));
        let pick = |r: &mut Rig, body: Body| {
            let mut s = r.e.integrations().clone();
            s.adult.bodies.insert(AV.into(), body);
            r.e.set_integrations(s);
            r.ticks(20);
        };
        pick(&mut r, Body { species: Some(Species::Equine), ..Body::default() });
        assert_eq!((shot(&r), live(&r).suggest), (1000.0, vec![]));
        pick(&mut r, Body { species: Some(Species::Equine), balls: false, ..Body::default() });
        assert_eq!((shot(&r), live(&r).balls), (500.0, None));

        // The figure follows the size sliders: found by name, or the one picked.
        use crate::shape::{Part, PartSize};
        r.e.on_avatar(desc_with(&[("Cock/BallSize", ParamKind::Float), ("BreastSize", ParamKind::Float), ("Odd", ParamKind::Float)]));
        r.e.on_param("BreastSize", Value::Float(0.4));
        r.e.on_param("Odd", Value::Float(0.7));
        pick(&mut r, Body { sliders: [(Part::Butt, "Odd".into()), (Part::Thighs, "Gone".into())].into(), ..Body::default() });
        let size = |part, slider: &str, pct| PartSize { part, slider: slider.into(), pct };
        assert_eq!(live(&r).shape, [size(Part::Breasts, "BreastSize", 40), size(Part::Butt, "Odd", 70), size(Part::Balls, "Cock/BallSize", 50)]);
        r.e.on_avatar(desc_with(&[("OGB/Pen/HorseCock/PenOthers", ParamKind::Float), ("Cock/BallSize", ParamKind::Float)]));

        pick(&mut r, Body { species: Some(Species::Insectoid), ..Body::default() });
        assert!(live(&r).eggs);
        r.e.on_param("OGB/Pen/HorseCock/PenOthers", Value::Float(0.8));
        r.ticks(5);
        assert!(r.e.sps_said(&mut Vec::new(), r.now, None));
        let sum = r.e.sps_view(r.now).total;
        assert_eq!((sum.came, sum.ml.round()), (1, 200.0));
        assert!((4..=12).contains(&sum.eggs), "{}", sum.eggs);
    }

    #[test]
    fn swollen_balls_count_as_the_wearer_has_them() {
        use crate::engine::tests::AV;
        let mut r = Rig::new(|s| s.recover = false);
        r.e.on_avatar(desc_with(&[("OGB/Pen/HorseCock/PenOthers", ParamKind::Float), ("Cock/BallSize", ParamKind::Float)]));
        r.e.on_param("Cock/BallSize", Value::Float(0.2));
        r.ticks(20);
        let shot = |r: &Rig| r.e.status().integrations.sps.shot;
        let own = shot(&r);
        // As cock vore, heat and backed up balls leave it: moved, with the wearer's own size kept.
        r.e.vore.book.was.entry(AV.into()).or_default().insert("Cock/BallSize".into(), 0.2);
        r.e.on_param("Cock/BallSize", Value::Float(0.9));
        r.e.vore.book.was.entry(AV.into()).or_default().insert("Cock/BallSize".into(), 0.2);
        assert_eq!(r.e.balls(), Some(0.2));
        assert_eq!(r.e.shots(r.now)[0].ml, own);
        r.e.vore.book.was.clear();
        assert!(r.e.shots(r.now)[0].ml > own, "the wearer's own choice does count");
    }

    #[test]
    fn counts_and_sends_only_what_is_picked() {
        let mut r = Rig::new(|_| {});
        let out = r.thrusts(20);
        assert!(out.contains(&Action::Osc(OscOut::Param { name: "OGB_ENABLED".into(), value: Value::Bool(true) })));
        let sent = stats(&out);
        assert!((9..=11).contains(&sent.len()), "once a second: {}", sent.len());
        let last = sent.last().unwrap().clone().unwrap();
        assert!(last.session.unwrap().thrusts >= 18 && last.now.unwrap().active);
        assert!(last.total.is_some());
        assert!(last.today.is_none() && last.records.is_none() && last.zones.is_empty() && last.solo.is_none());
        let live = r.e.status().integrations.sps;
        assert_eq!((live.zones, live.pace), (1, 120));
        assert!(chats(&out).is_empty(), "no chatbox unless asked");
        // The raw contacts themselves never leave.
        assert!(!format!("{:?}", r.e.flush()).contains("OGB"));
    }

    #[test]
    fn nothing_goes_out_while_not_sharing_or_off() {
        let mut r = Rig::new(|_| {});
        r.thrusts(5);
        r.e.set_sharing(false, StopReason::Wearer);
        let out = r.thrusts(5);
        assert_eq!(stats(&out), vec![None]);
        assert_eq!(r.e.sps_view(r.now).total.thrusts, 10, "the wearer's own stats go on");
        r.e.set_sharing(true, StopReason::Wearer);
        assert!(stats(&r.ticks(30))[0].is_some());
        r.e.set_integrations(IntegrationSettings::default());
        let out = r.ticks(1);
        assert_eq!(stats(&out), vec![None]);
        assert!(out.iter().any(|a| matches!(a, Action::SaveSps(b) if b.sessions.len() == 1)));
        assert_eq!(r.ticks(100), vec![]);
    }

    #[test]
    fn a_new_connection_hears_it_again() {
        let mut r = Rig::new(|_| {});
        r.thrusts(5);
        r.leave();
        r.ticks(400);
        assert!(stats(&r.ticks(100)).is_empty(), "nothing new");
        r.e.on_disconnected(super::super::Link::Connecting);
        assert!(stats(&r.ticks(100)).is_empty());
        r.e.on_connected();
        r.e.on_server(ServerMsg::Config { blocklist: vec![], safety_names: vec![] }, std::time::Instant::now());
        assert_eq!(stats(&r.ticks(100)).len(), 1);
    }

    #[test]
    fn the_chatbox_line_is_slow_and_goes_away() {
        let mut r = Rig::new(|s| {
            s.chatbox = true;
            s.chat_text = "{thrusts} in {time} {nope}".into();
        });
        let lines = chats(&r.thrusts(24));
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert!(lines[1].ends_with(" {nope}") && lines[1].contains(" in 0:0"), "{lines:?}");
        r.leave();
        let lines = chats(&r.ticks(1000));
        assert_eq!(lines.last().unwrap(), "");
        assert_eq!(lines.iter().filter(|l| l.is_empty()).count(), 1);
        // Safety mode takes it away at the next chance.
        assert!(!chats(&r.thrusts(10)).is_empty());
        r.e.set_safe_mode(true);
        assert_eq!(chats(&r.thrusts(20)), vec![""]);
        // So does turning the Chatbox integration off.
        r.e.set_safe_mode(false);
        assert!(!chats(&r.thrusts(10)).is_empty());
        let mut s = r.e.integrations().clone();
        s.chatbox.enabled = false;
        r.e.set_integrations(s);
        assert_eq!(chats(&r.thrusts(20)), vec![""]);
    }

    #[test]
    fn the_chatbox_keeps_to_vrchats_limits() {
        use crate::vrclog::{Instance, LogEvent};
        // Counted as VRChat does, and on one line.
        let long = chat_line(&"💜".repeat(100), &[]);
        assert_eq!((long.encode_utf16().count(), long.chars().count()), (144, 72));
        assert_eq!(chat_line(&format!("{}💜", "a".repeat(143)), &[]).len(), 143, "no half ones");
        assert_eq!(chat_line("a\nb\u{2028}c\u{b}d", &[]), "abcd");

        let mut r = Rig::new(|s| s.chatbox = true);
        let mut at = Vec::new();
        for _ in 0..600 {
            r.e.on_param("OGB/Orf/A/PenOthers", Value::Float(if r.now % 500 < 250 { 0.8 } else { 0.3 }));
            if !chats(&r.ticks(1)).is_empty() {
                at.push(r.now);
            }
        }
        assert!(at.len() > 3 && at.windows(2).all(|w| w[1] - w[0] >= CHAT_EVERY), "{at:?}");

        // Nothing while a world loads, also not to clear it; then one line, not all that were missed.
        r.e.on_people(LogEvent::Left);
        r.e.on_instance(Instance::Private);
        assert!(chats(&r.thrusts(40)).is_empty());
        r.e.on_people(LogEvent::Player { name: "Ash".into(), id: None, here: true });
        assert_eq!(chats(&r.ticks(20)).len(), 1);
        // The log says nothing more: not forever.
        r.e.on_people(LogEvent::Left);
        assert!(chats(&r.ticks(2000)).is_empty());
        assert_eq!(chats(&r.ticks(500)), [""]);
    }

    #[test]
    fn partners_are_counted_when_wanted() {
        use crate::vrclog::Instance;
        let mut r = Rig::new(|s| (s.partners, s.partner_s) = (true, 5));
        let count = |r: &Rig| r.e.sps_view(r.now).total.partners;
        r.thrusts(5);
        assert_eq!(count(&r), 0, "not long enough yet");
        r.thrusts(20);
        assert_eq!(count(&r), 1);
        r.e.on_instance(Instance::Private);
        r.thrusts(20);
        assert_eq!(count(&r), 2, "someone else");

        let mut r = Rig::new(|_| {});
        r.thrusts(40);
        assert_eq!(count(&r), 0);
    }

    #[test]
    fn reset_and_close() {
        let mut r = Rig::new(|_| {});
        r.thrusts(10);
        let saved = |out: Vec<Action>| out.into_iter().find_map(|a| if let Action::SaveSps(b) = a { Some(b) } else { None }).unwrap();
        assert_eq!(saved(r.e.sps_end()).total.thrusts, 10);
        assert_eq!(*saved(r.e.sps_reset()), Book::default());
        assert_eq!(r.e.sps_view(r.now).total.thrusts, 0);
    }

    #[test]
    fn the_line_fits() {
        assert_eq!(chat_line(&"é".repeat(300), &[]).chars().count(), CHAT_MAX);
        assert_eq!(clock(3_845), "1:04:05");
    }
}
