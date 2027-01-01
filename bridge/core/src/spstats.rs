//! SPS stats: sessions, thrusts, time, depth and pace, per zone and all together. This is only the
//! arithmetic and the file; the engine feeds it depths. The file stays on the wearer's PC.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use chrono::{DateTime, Datelike, Local, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::depth::ZoneKind;
use crate::engine::Strokes;
use crate::pregnancy::{anal, vaginal};
use crate::shape::is_cock;

/// Deeper than this is contact.
const CONTACT: f32 = 0.05;
/// Two strokes in one zone are at least this far apart.
const STROKE_GAP: i64 = 120;
/// A depth that has not moved for this long is stuck (VRChat closed or crashed), not a hold.
const STUCK: i64 = 60_000;
/// A session with less than this is a brush in passing and is not kept.
const KEEP_THRUSTS: u64 = 5;
const KEEP_MS: u64 = 15_000;
/// The pace looks back this far.
const PACE_MS: i64 = 10_000;
/// A record pace needs this many thrusts in that time.
const PACE_RECORD: usize = 8;
/// The rhythm check compares the strokes of this long, once both zones have this many.
const RHYTHM_MS: i64 = 15_000;
const RHYTHM_MIN: usize = 5;
/// Out for less than this is still the same stay.
const STAY_GAP: i64 = 2_000;
/// Two zones that nobody was in together for this long have to match anew.
const RHYTHM_FORGET: i64 = 10_000;
const MAX_SESSIONS: usize = 100;
const MAX_DAYS: usize = 400;
const MAX_ZONES: usize = 64;

/// What adds up: over a zone, a session, a day or all time.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sum {
    pub thrusts: u64,
    /// Of those, by the wearer themself.
    pub solo: u64,
    /// Time in contact.
    pub ms: u64,
    pub deepest: f32,
    /// Depth times ms; over `ms` it is the average.
    pub depth_ms: f64,
    pub sessions: u32,
    /// Others that were there long enough: as many as zones in use at the same time. SPS doesn't say who, so
    /// the same person counts again in another session or instance.
    pub partners: u32,
    /// How often the wearer finished, with their own plug, and how much that was in ml. See [`amount`].
    pub came: u32,
    pub ml: f64,
    /// Eggs that came with it.
    pub eggs: u64,
    /// How often someone finished inside the wearer, how much that was in ml, and the most of it in one session.
    pub creampies: u32,
    pub taken: f64,
    pub fullest: f64,
    /// The longest that anything stayed in without coming out.
    pub stay_ms: u64,
    /// Thrusts per minute at its fastest, for one zone.
    pub pace: u16,
    /// Time with something in a pussy and an ass at once.
    pub both_ms: u64,
    /// Time with two of the wearer's own cocks in at once, and of that in two people who move apart.
    pub cocks_ms: u64,
    pub pair_ms: u64,
    /// The last contact (unix ms); 0 for never.
    pub last: i64,
}

/// How much a humanoid comes each time, in ml, when it is `usual` at an eye height of 1.6 m: a fantasy amount. It
/// grows like a body does: twice as tall is eight times as much.
pub fn amount(meters: Option<f32>, usual: f64) -> f64 {
    let m = meters.filter(|m| m.is_finite() && *m > 0.0).unwrap_or(1.6);
    usual * (f64::from(m) / 1.6).powi(3)
}

/// How much the wearer has left: each finish takes some, and it comes back with time.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Reserve {
    /// Right after the last finish, 0 to 1.
    pub left: f64,
    /// When that was, in ms.
    pub at: i64,
}

impl Default for Reserve {
    fn default() -> Self {
        Self { left: 1.0, at: 0 }
    }
}

impl Reserve {
    /// The share of a full amount now, `least` to 1. From nothing to full takes `mins`.
    pub fn now(&self, now: i64, mins: u16, least: f64) -> f64 {
        let ms = now - self.at;
        // The clock was set back: don't keep them empty for that long.
        if ms < 0 || !self.left.is_finite() {
            return 1.0;
        }
        let share = self.left + ms as f64 / (f64::from(mins.max(1)) * 60_000.0);
        // Whole percents, so the window isn't redrawn for less.
        ((share * 100.0).floor() / 100.0).clamp(least, 1.0)
    }

    /// `keeps` of it is left after this one.
    pub fn finish(&mut self, now: i64, mins: u16, keeps: f64, least: f64) {
        *self = Self { left: (self.now(now, mins, least) * keeps).max(least), at: now };
    }
}

impl Sum {
    fn add(&mut self, o: &Sum) {
        self.thrusts += o.thrusts;
        self.solo += o.solo;
        self.ms += o.ms;
        self.deepest = self.deepest.max(o.deepest);
        self.depth_ms += o.depth_ms;
        self.sessions += o.sessions;
        self.partners += o.partners;
        self.came += o.came;
        self.ml += o.ml;
        self.eggs += o.eggs;
        self.creampies += o.creampies;
        self.taken += o.taken;
        self.fullest = self.fullest.max(o.fullest);
        self.stay_ms = self.stay_ms.max(o.stay_ms);
        self.pace = self.pace.max(o.pace);
        self.both_ms += o.both_ms;
        self.cocks_ms += o.cocks_ms;
        self.pair_ms += o.pair_ms;
        self.last = self.last.max(o.last);
    }

    /// `times` more finishes inside, and `ml` more or less of it.
    fn inside(&mut self, times: u32, ml: f64) {
        self.creampies += times;
        self.taken = (self.taken + ml).max(0.0);
    }

    fn contact(&mut self, depth: f32, dt: u64) {
        self.ms += dt;
        self.deepest = self.deepest.max(depth);
        self.depth_ms += f64::from(depth) * dt as f64;
    }

    pub fn average(&self) -> f32 {
        if self.ms == 0 { 0.0 } else { (self.depth_ms / self.ms as f64) as f32 }
    }
}

/// One zone, by kind and name: the same name on another avatar is the same zone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZoneSum {
    pub kind: ZoneKind,
    pub name: String,
    #[serde(flatten)]
    pub sum: Sum,
}

fn zone_in<'a>(list: &'a mut Vec<ZoneSum>, kind: ZoneKind, name: &str) -> Option<&'a mut ZoneSum> {
    let i = match list.iter().position(|z| z.kind == kind && z.name == name) {
        Some(i) => i,
        None if list.len() < MAX_ZONES => {
            list.push(ZoneSum { kind, name: name.to_owned(), sum: Sum::default() });
            list.len() - 1
        }
        None => return None,
    };
    Some(&mut list[i])
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    /// First and last contact (unix ms).
    pub start: i64,
    pub end: i64,
    #[serde(flatten)]
    pub sum: Sum,
    /// Thrusts per minute at its fastest.
    pub fastest: u16,
    pub zones: Vec<ZoneSum>,
}

impl Session {
    pub fn length_ms(&self) -> i64 {
        (self.end - self.start).max(0)
    }

    /// What it took is the most so far for a session of one.
    fn fill(&mut self) {
        self.sum.fullest = self.sum.taken;
        for z in &mut self.zones {
            z.sum.fullest = z.sum.taken;
        }
    }

    fn worth_keeping(&self) -> bool {
        self.sum.thrusts >= KEEP_THRUSTS || self.sum.ms >= KEEP_MS || self.sum.partners > 0 || self.sum.came > 0 || self.sum.creampies > 0
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Records {
    pub longest_ms: i64,
    pub most_thrusts: u64,
    pub fastest: u16,
}

impl Records {
    fn take(&mut self, s: &Session) {
        self.longest_ms = self.longest_ms.max(s.length_ms());
        self.most_thrusts = self.most_thrusts.max(s.sum.thrusts);
        self.fastest = self.fastest.max(s.fastest);
    }
}

/// Everything kept, `sps-stats.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Book {
    pub total: Sum,
    pub records: Records,
    pub zones: Vec<ZoneSum>,
    /// By local day (days since year 1), the day a session began.
    pub days: BTreeMap<i32, Sum>,
    /// Newest last.
    pub sessions: VecDeque<Session>,
    /// What the last finishes left.
    pub reserve: Reserve,
    /// The same for the second cock and on.
    pub reserves: Vec<Reserve>,
    /// What the balls on the avatar show: each finish empties them.
    pub drained: Reserve,
    /// When the wearer finished last, in ms. 0: never.
    pub last_came: i64,
    /// How often the wearer finished together with linked partners, and how many of them did at once.
    pub synced: u32,
    pub synced_most: u8,
    /// The session going on, so a crash loses at most a minute of it.
    pub now: Option<Session>,
}

pub(crate) fn day_of(ms: i64) -> i32 {
    DateTime::from_timestamp_millis(ms).map_or(0, |t| t.with_timezone(&Local).num_days_from_ce())
}

impl Book {
    pub fn load(path: &std::path::Path) -> Self {
        let Ok(text) = std::fs::read_to_string(path) else { return Self::default() };
        let mut book: Self = serde_json::from_str(&text).unwrap_or_else(|e| {
            tracing::warn!("the SPS stats file is unreadable: {e}");
            // Keep what is there for a look, instead of writing over it.
            let _ = std::fs::rename(path, path.with_extension("broken.json"));
            Self::default()
        });
        // The bridge ended in the middle of one.
        book.finish();
        book.date();
        book
    }

    pub fn save(&self, path: &std::path::Path) -> anyhow::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec(self)?)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
        }
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    /// Files from before that was kept: when each zone was last used, from the sessions.
    fn date(&mut self) {
        for s in &self.sessions {
            self.total.last = self.total.last.max(s.end);
            for z in &s.zones {
                if let Some(all) = self.zones.iter_mut().find(|a| a.kind == z.kind && a.name == z.name) {
                    all.sum.last = all.sum.last.max(if z.sum.last > 0 { z.sum.last } else { s.end });
                }
            }
        }
    }

    /// Someone finished in this socket `times` more, with `ml` more or less, in the session that began at `start`.
    /// False when that session wasn't kept.
    pub fn inside(&mut self, start: i64, name: &str, times: u32, ml: f64) -> bool {
        let of = |s: &mut Session| {
            s.sum.inside(times, ml);
            if let Some(z) = zone_in(&mut s.zones, ZoneKind::Socket, name) {
                z.sum.inside(times, ml);
            }
        };
        if let Some(s) = self.now.as_mut().filter(|s| s.start == start) {
            of(s);
            return true;
        }
        let Some(s) = self.sessions.iter_mut().rev().find(|s| s.start == start) else { return false };
        of(s);
        s.fill();
        let zone = s.zones.iter().find(|z| z.kind == ZoneKind::Socket && z.name == name).map_or(0.0, |z| z.sum.fullest);
        let all = s.sum.fullest;
        for (sum, most) in [(Some(&mut self.total), all), (self.days.get_mut(&day_of(start)), all), (zone_in(&mut self.zones, ZoneKind::Socket, name).map(|z| &mut z.sum), zone)] {
            if let Some(sum) = sum {
                sum.inside(times, ml);
                sum.fullest = sum.fullest.max(most);
            }
        }
        true
    }

    /// How much is left in the wearer's first cock, their second one and so on.
    pub fn reserve_of(&self, cock: usize) -> Reserve {
        match cock.checked_sub(1) {
            None => self.reserve,
            Some(i) => self.reserves.get(i).copied().unwrap_or_default(),
        }
    }

    pub fn reserve_mut(&mut self, cock: usize) -> &mut Reserve {
        let Some(i) = cock.checked_sub(1) else { return &mut self.reserve };
        if self.reserves.len() <= i {
            self.reserves.resize(i + 1, Reserve::default());
        }
        &mut self.reserves[i]
    }

    /// This plug of the wearer finished, in the session going on. Without a name it is only in the totals. False
    /// without a session.
    pub fn came(&mut self, plug: &str, ml: f64, eggs: u64) -> bool {
        let Some(s) = &mut self.now else { return false };
        let zone = zone_in(&mut s.zones, ZoneKind::Plug, plug).filter(|_| !plug.is_empty());
        for sum in [Some(&mut s.sum), zone.map(|z| &mut z.sum)].into_iter().flatten() {
            (sum.came, sum.ml, sum.eggs) = (sum.came + 1, sum.ml + ml, sum.eggs + eggs);
        }
        true
    }

    /// End the session going on. True when it was kept.
    pub fn finish(&mut self) -> bool {
        let Some(mut s) = self.now.take() else { return false };
        if !s.worth_keeping() {
            return false;
        }
        s.sum.sessions = 1;
        for z in &mut s.zones {
            z.sum.sessions = 1;
        }
        s.fill();
        self.count(&s);
        self.sessions.push_back(s);
        while self.sessions.len() > MAX_SESSIONS {
            self.sessions.pop_front();
        }
        true
    }

    fn count(&mut self, s: &Session) {
        self.total.add(&s.sum);
        self.records.take(s);
        self.days.entry(day_of(s.start)).or_default().add(&s.sum);
        while self.days.len() > MAX_DAYS {
            self.days.pop_first();
        }
        for z in &s.zones {
            if let Some(all) = zone_in(&mut self.zones, z.kind, &z.name) {
                all.sum.add(&z.sum);
            }
        }
    }

    /// With the session going on counted in, as the page and the panel show it.
    pub fn with_now(&self) -> Self {
        let mut b = self.clone();
        b.finish();
        b.now = self.now.clone();
        b
    }

    /// The last `days` local days together, today included.
    pub fn last_days(&self, days: i32, now: i64) -> Sum {
        let mut out = Sum::default();
        for (_, d) in self.days.range(day_of(now) - days + 1..=day_of(now)) {
            out.add(d);
        }
        out
    }
}

/// A zone's depth right now.
#[derive(Debug, Clone, Copy)]
pub struct Reading<'a> {
    pub kind: ZoneKind,
    pub name: &'a str,
    /// By the wearer themself, and by someone else.
    pub depth: [f32; 2],
}

#[derive(Debug, Clone, Default)]
struct Following {
    strokes: Strokes,
    stroke_at: i64,
    depth: f32,
    moved_at: i64,
    /// Strokes by someone else, for the rhythm check, and when they were last in.
    others: VecDeque<i64>,
    others_at: i64,
    /// All strokes, for the pace.
    recent: VecDeque<i64>,
    /// In since, and the last time it was.
    stay: Option<(i64, i64)>,
}

type ZoneId = (ZoneKind, String);

/// What the strokes of two zones say about who is in them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rhythm {
    Same,
    Different,
    /// Both move, but not for long enough to tell.
    Early,
    /// One of them is still.
    Still,
}

/// Whether the strokes of two zones go together. The faster they are, the closer they have to be.
fn rhythm(a: &VecDeque<i64>, b: &VecDeque<i64>) -> Rhythm {
    if a.is_empty() || b.is_empty() {
        return Rhythm::Still;
    }
    if a.len() < RHYTHM_MIN || b.len() < RHYTHM_MIN {
        return Rhythm::Early;
    }
    let gap = |l: &VecDeque<i64>| (l[l.len() - 1] - l[0]) / (l.len() as i64 - 1);
    let near = (gap(a).min(gap(b)) / 5).clamp(50, 120);
    let fits = |x: &VecDeque<i64>, y: &VecDeque<i64>| {
        let n = x.iter().filter(|t| y.iter().any(|u| (*t - u).abs() <= near)).count();
        n * 5 >= x.len() * 4
    };
    if fits(a, b) && fits(b, a) { Rhythm::Same } else { Rhythm::Different }
}

/// Follows the depths and writes them into the book.
#[derive(Debug, Clone, Default)]
pub struct Tracker {
    zones: BTreeMap<(ZoneKind, String), Following>,
    recent: VecDeque<i64>,
    last: i64,
    /// The deepest contact now, 0 without any.
    pub depth: f32,
    /// Ms of contact with someone else that make a partner; `None`: not counted.
    pub partner_ms: Option<u64>,
    /// Ms with at least one, two, … zones in use by others so far. Each that is long enough was counted.
    with: Vec<u64>,
    counted: usize,
    /// The rhythm check: zones that move together have one partner.
    pub rhythm: bool,
    /// Pairs that did, so holding still afterwards doesn't part them.
    same: BTreeSet<(ZoneId, ZoneId)>,
    /// Holes of this avatar that are a pussy although their name doesn't say so.
    pub pussy: BTreeSet<String>,
    /// The wearer's own cocks.
    pub cocks: BTreeSet<String>,
}

impl Tracker {
    /// Another avatar: what was followed is gone, the session goes on.
    pub fn forget_zones(&mut self) {
        self.zones.clear();
        self.same.clear();
        self.depth = 0.0;
    }

    pub fn clear(&mut self) {
        *self = Self { pussy: std::mem::take(&mut self.pussy), cocks: std::mem::take(&mut self.cocks), ..Self::default() };
    }

    /// Whoever is with the wearer next is someone new.
    pub fn new_partner(&mut self) {
        self.with.clear();
        self.counted = 0;
        self.same.clear();
    }

    /// How many others are in these zones.
    fn heads(&mut self, company: &[(ZoneKind, &str)], now: i64) -> usize {
        if !self.rhythm || company.len() < 2 {
            return company.len();
        }
        let zones = &self.zones;
        let here = |z: &ZoneId| zones.get(z).is_some_and(|f| now - f.others_at <= RHYTHM_FORGET);
        self.same.retain(|(a, b)| here(a) && here(b));
        let ids: Vec<ZoneId> = company.iter().map(|(k, n)| (*k, (*n).to_owned())).collect();
        let mut heads = 0;
        for (i, b) in ids.iter().enumerate() {
            let mut known = false;
            for a in &ids[..i] {
                let (Some(x), Some(y)) = (self.zones.get(a), self.zones.get(b)) else { continue };
                let pair = if a < b { (a.clone(), b.clone()) } else { (b.clone(), a.clone()) };
                known |= match rhythm(&x.others, &y.others) {
                    Rhythm::Same => {
                        self.same.insert(pair);
                        true
                    }
                    Rhythm::Different => {
                        self.same.remove(&pair);
                        false
                    }
                    // Not counted as two before it is clear.
                    Rhythm::Early => true,
                    Rhythm::Still => self.same.contains(&pair),
                };
            }
            heads += usize::from(!known);
        }
        heads
    }

    /// Two of the wearer's cocks are in others who don't move together: that is two people.
    fn apart(&self, company: &[(ZoneKind, &str)]) -> bool {
        let mine: Vec<&Following> =
            company.iter().filter(|(k, n)| *k == ZoneKind::Plug && self.cocks.contains(*n)).filter_map(|(k, n)| self.zones.get(&(*k, (*n).to_owned()))).collect();
        mine.iter().enumerate().any(|(i, a)| mine[..i].iter().any(|b| rhythm(&a.others, &b.others) == Rhythm::Different))
    }

    /// The zones now. Call it often; true when a session was just closed (kept or not).
    pub fn step(&mut self, book: &mut Book, now: i64, readings: &[Reading], idle_ms: i64) -> bool {
        // After the PC slept, the gap is not contact.
        let dt = if self.last == 0 { 0 } else { (now - self.last).clamp(0, 1000) as u64 };
        self.last = now;
        // An avatar can list one zone in two ways; by name it is one.
        let mut company: Vec<(ZoneKind, &str)> = Vec::new();
        let mut closed = false;
        if book.now.as_ref().is_some_and(|s| now - s.end > idle_ms || now < s.end) {
            book.finish();
            self.recent.clear();
            self.new_partner();
            closed = true;
        }
        self.depth = 0.0;
        // Something is in a pussy, in an ass.
        let mut both = [false; 2];
        let mut cocks: BTreeSet<&str> = BTreeSet::new();
        for r in readings {
            // The wearer's own plug in their own socket is counted at the socket.
            let own = if r.kind == ZoneKind::Plug { 0.0 } else { r.depth[0] };
            let solo = own > r.depth[1];
            let depth = own.max(r.depth[1]);
            let f = self.zones.entry((r.kind, r.name.to_owned())).or_default();
            if f.depth != depth {
                f.depth = depth;
                f.moved_at = now;
            }
            let stroke = f.strokes.feed(depth) && now - f.stroke_at >= STROKE_GAP;
            while f.others.front().is_some_and(|t| now - t > RHYTHM_MS) {
                f.others.pop_front();
            }
            if depth <= CONTACT || now - f.moved_at > STUCK {
                continue;
            }
            if stroke {
                f.stroke_at = now;
                if !solo {
                    f.others.push_back(now);
                }
                self.recent.push_back(now);
                f.recent.push_back(now);
            }
            while f.recent.front().is_some_and(|t| now - t > PACE_MS) {
                f.recent.pop_front();
            }
            let since = f.stay.filter(|(_, t)| (0..=STAY_GAP).contains(&(now - t))).map_or(now, |s| s.0);
            f.stay = Some((since, now));
            let pace = if f.recent.len() >= PACE_RECORD { pace_of(&f.recent, now) } else { 0 };
            if r.kind == ZoneKind::Socket {
                both[0] |= vaginal(r.name) || self.pussy.contains(r.name);
                both[1] |= anal(r.name);
            } else if self.cocks.contains(r.name) {
                cocks.insert(r.name);
            }
            self.depth = self.depth.max(depth);
            // They in the wearer, or the wearer in them.
            if r.depth[1] > CONTACT {
                f.others_at = now;
            }
            if r.depth[1] > CONTACT && !company.contains(&(r.kind, r.name)) {
                company.push((r.kind, r.name));
            }
            let s = book.now.get_or_insert_with(|| Session { start: now, end: now, ..Session::default() });
            if let Some(z) = zone_in(&mut s.zones, r.kind, r.name) {
                z.sum.contact(depth, dt);
                z.sum.thrusts += u64::from(stroke);
                z.sum.solo += u64::from(stroke && solo);
                z.sum.stay_ms = z.sum.stay_ms.max((now - since) as u64);
                z.sum.pace = z.sum.pace.max(pace);
                z.sum.last = now;
            }
            s.sum.stay_ms = s.sum.stay_ms.max((now - since) as u64);
            s.sum.pace = s.sum.pace.max(pace);
            s.sum.last = now;
            s.sum.thrusts += u64::from(stroke);
            s.sum.solo += u64::from(stroke && solo);
        }
        if let (Some(need), Some(s)) = (self.partner_ms, book.now.as_mut()) {
            let heads = self.heads(&company, now);
            if self.with.len() < heads {
                self.with.resize(heads, 0);
            }
            self.with[..heads].iter_mut().for_each(|ms| *ms += dt);
            let many = self.with.iter().filter(|ms| **ms >= need).count();
            s.sum.partners += many.saturating_sub(self.counted) as u32;
            self.counted = self.counted.max(many);
        }
        while self.recent.front().is_some_and(|t| now - t > PACE_MS) {
            self.recent.pop_front();
        }
        if self.depth > 0.0 {
            let pace = self.pace(now);
            let pair = self.apart(&company);
            let steady = self.recent.len() >= PACE_RECORD;
            if let Some(s) = &mut book.now {
                s.end = now;
                s.sum.contact(self.depth, dt);
                s.sum.both_ms += if both == [true; 2] { dt } else { 0 };
                s.sum.cocks_ms += if cocks.len() > 1 { dt } else { 0 };
                s.sum.pair_ms += if pair { dt } else { 0 };
                if steady {
                    s.fastest = s.fastest.max(pace);
                }
            }
        }
        closed
    }

    /// Thrusts per minute now; 0 when it stopped.
    pub fn pace(&self, now: i64) -> u16 {
        pace_of(&self.recent, now)
    }
}

fn pace_of(strokes: &VecDeque<i64>, now: i64) -> u16 {
    let (Some(first), Some(last)) = (strokes.front(), strokes.back()) else { return 0 };
    if strokes.len() < 3 || now - last > 3000 || last <= first {
        return 0;
    }
    ((strokes.len() - 1) as i64 * 60_000 / (last - first)).clamp(0, 999) as u16
}

/// All pussies together, or all cocks: for the Body page.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Part {
    pub today: Sum,
    pub total: Sum,
    /// The average depth, over all time.
    pub average: f32,
}

impl Part {
    fn of(book: &Book, now: i64, want: impl Fn(&ZoneSum) -> bool) -> Self {
        let mut p = Self::default();
        for s in book.sessions.iter().filter(|s| day_of(s.start) == day_of(now)) {
            s.zones.iter().filter(|z| want(z)).for_each(|z| p.today.add(&z.sum));
        }
        book.zones.iter().filter(|z| want(z)).for_each(|z| p.total.add(&z.sum));
        p.average = p.total.average();
        p
    }
}

/// One hole or plug on the Stats page.
#[derive(Debug, Clone, Serialize)]
pub struct ZoneRow {
    pub kind: ZoneKind,
    pub name: String,
    /// From the kept sessions, by the day each began.
    pub today: Sum,
    pub week: Sum,
    pub total: Sum,
}

/// What the bridge window's Stats page shows.
#[derive(Debug, Clone, Serialize)]
pub struct View {
    pub today: Sum,
    pub week: Sum,
    pub total: Sum,
    pub average: f32,
    pub records: Records,
    /// The last 14 days, oldest first: the date and what happened.
    pub days: Vec<(String, Sum)>,
    /// Most thrusts first.
    pub zones: Vec<ZoneRow>,
    /// Newest first, each with its average depth.
    pub sessions: Vec<(Session, f32)>,
    pub pussy: Part,
    pub cock: Part,
    /// Each cock by its name.
    pub cocks: Vec<(String, Part)>,
    pub synced: u32,
    pub synced_most: u8,
    /// How big and small they were, when something in Kinks counts that.
    pub size: Option<crate::kink::SizeView>,
}

impl View {
    /// `picked`: holes that are a pussy although their name doesn't say so. `cocks`: the same for plugs.
    pub fn of(book: &Book, now: i64, picked: &BTreeSet<String>, cocks: &BTreeSet<String>) -> Self {
        let is_cock = |n: &str| is_cock(n) || cocks.contains(n);
        let b = book.with_now();
        let today = day_of(now);
        let date = |d| NaiveDate::from_num_days_from_ce_opt(d).map(|d| d.to_string()).unwrap_or_default();
        let since = |z: &ZoneSum, days: i32| {
            let mut sum = Sum::default();
            for s in b.sessions.iter().filter(|s| (today - days + 1..=today).contains(&day_of(s.start))) {
                s.zones.iter().filter(|o| o.kind == z.kind && o.name == z.name).for_each(|o| sum.add(&o.sum));
            }
            sum
        };
        let mut zones: Vec<_> =
            b.zones.iter().map(|z| ZoneRow { kind: z.kind, name: z.name.clone(), today: since(z, 1), week: since(z, 7), total: z.sum.clone() }).collect();
        zones.sort_by_key(|z| std::cmp::Reverse((z.total.thrusts, z.total.ms)));
        Self {
            size: None,
            today: b.last_days(1, now),
            week: b.last_days(7, now),
            average: b.total.average(),
            synced: b.synced,
            synced_most: b.synced_most,
            days: (today - 13..=today).map(|d| (date(d), b.days.get(&d).cloned().unwrap_or_default())).collect(),
            zones,
            // The one going on has its own place on the page.
            sessions: book.sessions.iter().rev().map(|s| (s.clone(), s.sum.average())).collect(),
            pussy: Part::of(&b, now, |z| z.kind == ZoneKind::Socket && (vaginal(&z.name) || picked.contains(&z.name))),
            cock: Part::of(&b, now, |z| z.kind == ZoneKind::Plug && is_cock(&z.name)),
            cocks: b.zones.iter().filter(|z| z.kind == ZoneKind::Plug && is_cock(&z.name)).map(|z| (z.name.clone(), Part::of(&b, now, |o| o.kind == z.kind && o.name == z.name))).collect(),
            total: b.total,
            records: b.records,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: i64 = 1_790_000_000_000;
    const IDLE: i64 = 300_000;

    struct Rig {
        book: Book,
        t: Tracker,
        now: i64,
    }

    impl Rig {
        fn new() -> Self {
            Self { book: Book::default(), t: Tracker::default(), now: T0 }
        }

        fn at(&mut self, readings: &[Reading]) -> bool {
            self.now += 50;
            self.t.step(&mut self.book, self.now, readings, IDLE)
        }

        /// In and out, twice a second.
        fn thrusts(&mut self, n: usize, name: &str, solo: bool) {
            for i in 0..n * 10 {
                let d = if i % 10 < 5 { 0.8 } else { 0.3 };
                self.at(&[Reading { kind: ZoneKind::Socket, name, depth: if solo { [d, 0.0] } else { [0.0, d] } }]);
            }
        }

        fn rest(&mut self, ms: i64) -> bool {
            self.now += ms;
            self.at(&[])
        }
    }

    #[test]
    fn a_session_counts_thrusts_time_depth_and_pace() {
        let mut r = Rig::new();
        r.thrusts(20, "A", false);
        assert_eq!(r.t.pace(r.now), 120);
        r.thrusts(10, "B", true);
        let s = r.book.now.clone().unwrap();
        assert_eq!((s.sum.thrusts, s.sum.solo), (30, 10));
        assert_eq!(s.zones.iter().map(|z| z.sum.thrusts).collect::<Vec<_>>(), vec![20, 10]);
        assert!((14_000..=15_100).contains(&s.sum.ms), "{}", s.sum.ms);
        assert!((s.sum.average() - 0.55).abs() < 0.02 && s.sum.deepest == 0.8);
        assert_eq!(s.fastest, 120);
        // A pause is the same session; a long one ends it, and its length has no pause at the end.
        assert!(!r.rest(60_000));
        r.thrusts(5, "A", false);
        assert!(r.rest(IDLE + 1000));
        assert!(r.book.now.is_none());
        let s = &r.book.sessions[0];
        assert_eq!(s.sum.thrusts, 35);
        assert!((77_000..78_500).contains(&s.length_ms()), "{}", s.length_ms());
        assert_eq!((r.book.total.sessions, r.book.records.most_thrusts), (1, 35));
        assert_eq!(r.book.zones[0].sum.sessions, 1);
        assert_eq!(r.t.pace(r.now), 0);
    }

    #[test]
    fn a_brush_is_not_kept() {
        let mut r = Rig::new();
        r.thrusts(2, "A", false);
        assert!(r.rest(IDLE + 1000));
        assert_eq!((r.book.sessions.len(), r.book.total.thrusts), (0, 0));
    }

    #[test]
    fn a_stuck_depth_is_not_a_hold() {
        let mut r = Rig::new();
        r.thrusts(10, "A", false);
        for _ in 0..200 {
            r.now += 950;
            r.at(&[Reading { kind: ZoneKind::Socket, name: "A", depth: [0.0, 0.3] }]);
        }
        let s = r.book.now.as_ref().unwrap();
        assert!(s.sum.ms < 70_000, "{}", s.sum.ms);
    }

    #[test]
    fn own_plug_in_own_socket_counts_once() {
        let mut r = Rig::new();
        for i in 0..100 {
            let d = if i % 10 < 5 { 0.8 } else { 0.3 };
            r.at(&[
                Reading { kind: ZoneKind::Socket, name: "A", depth: [d, 0.0] },
                Reading { kind: ZoneKind::Plug, name: "P", depth: [d, 0.0] },
            ]);
        }
        let s = r.book.now.unwrap();
        assert_eq!((s.sum.thrusts, s.sum.solo, s.zones.len()), (10, 10, 1));
    }

    #[test]
    fn totals_show_the_session_going_on_and_survive_a_crash() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sps-stats.json");
        let mut r = Rig::new();
        r.thrusts(10, "A", false);
        r.rest(IDLE + 1000);
        r.thrusts(6, "A", false);
        let v = View::of(&r.book, r.now, &BTreeSet::new(), &BTreeSet::new());
        assert_eq!((v.today.thrusts, v.week.thrusts, v.total.thrusts, v.total.sessions), (16, 16, 16, 2));
        assert_eq!((v.days.len(), v.sessions.len(), v.zones[0].total.thrusts), (14, 1, 16));
        assert_eq!(r.book.total.thrusts, 10, "looking changes nothing");
        r.book.save(&path).unwrap();
        let b = Book::load(&path);
        assert_eq!((b.total.thrusts, b.sessions.len(), b.now), (16, 2, None));
        std::fs::write(&path, "{").unwrap();
        assert_eq!(Book::load(&path), Book::default());
        assert!(path.with_extension("broken.json").exists());
    }

    #[test]
    fn a_partner_counts_once_a_session_either_way_round() {
        let mut r = Rig::new();
        r.t.partner_ms = Some(10_000);
        r.thrusts(40, "A", true);
        assert_eq!(r.book.now.as_ref().unwrap().sum.partners, 0, "alone");
        r.thrusts(12, "A", false);
        assert_eq!(r.book.now.as_ref().unwrap().sum.partners, 0, "6 of 10 s");
        for _ in 0..100 {
            r.at(&[Reading { kind: ZoneKind::Plug, name: "P", depth: [0.9, 0.5] }]);
        }
        assert_eq!(r.book.now.as_ref().unwrap().sum.partners, 1, "5 s more, the other way round");
        r.thrusts(60, "A", false);
        assert_eq!(r.book.now.as_ref().unwrap().sum.partners, 1, "still them");
        r.rest(IDLE + 1000);
        r.thrusts(30, "A", false);
        assert_eq!((r.book.total.partners, r.book.with_now().total.partners), (1, 2));
        assert_eq!(r.book.with_now().last_days(1, r.now).partners, 2);
    }

    #[test]
    fn as_many_partners_as_zones_in_use_at_once() {
        let mut r = Rig::new();
        r.t.partner_ms = Some(10_000);
        let now = |r: &Rig| r.book.now.as_ref().unwrap().sum.partners;
        // `secs` with these in use, moving so they aren't stuck.
        let with = |r: &mut Rig, secs: i32, zones: &[(ZoneKind, &str)]| {
            for i in 0..secs * 20 {
                let d = if i % 10 < 5 { 0.8 } else { 0.3 };
                let list: Vec<_> = zones.iter().map(|(kind, name)| Reading { kind: *kind, name, depth: [0.0, d] }).collect();
                r.at(&list);
            }
        };
        let (a, b, c) = ((ZoneKind::Socket, "A"), (ZoneKind::Socket, "B"), (ZoneKind::Socket, "C"));
        with(&mut r, 15, &[a]);
        with(&mut r, 15, &[b]);
        with(&mut r, 15, &[a, a]);
        assert_eq!(now(&r), 1, "one after the other, or one zone listed twice");
        with(&mut r, 5, &[a, b, c]);
        assert_eq!(now(&r), 1, "too short");
        with(&mut r, 6, &[a, b, c]);
        assert_eq!(now(&r), 3);
        with(&mut r, 15, &[a, c]);
        assert_eq!(now(&r), 3);
        with(&mut r, 11, &[a, b, c, (ZoneKind::Plug, "P")]);
        assert_eq!(now(&r), 4, "and the wearer in a fourth");
    }

    /// Partners after `secs` with zones A and B, thrusting every `a` and `b` ms, the second one `late` ms after
    /// the first; then `still` seconds of holding.
    fn duo(rhythm: bool, secs: i64, (a, b, late): (i64, i64, i64), still: i64) -> u32 {
        let mut r = Rig::new();
        (r.t.partner_ms, r.t.rhythm) = (Some(10_000), rhythm);
        for i in 0..(secs + still) * 20 {
            let t = i * 50;
            let depth = |every: i64, late: i64| if t >= secs * 1000 { 0.6 } else if (t + every - late) % every < every / 2 { 0.8 } else { 0.3 };
            r.at(&[
                Reading { kind: ZoneKind::Socket, name: "A", depth: [0.0, depth(a, 0)] },
                Reading { kind: ZoneKind::Socket, name: "B", depth: [0.0, depth(b, late)] },
            ]);
        }
        r.book.now.unwrap().sum.partners
    }

    #[test]
    fn zones_that_move_together_have_one_partner() {
        assert_eq!(duo(false, 40, (500, 500, 0), 0), 2, "only with the check on");
        assert_eq!(duo(true, 40, (500, 500, 0), 0), 1);
        assert_eq!(duo(true, 40, (800, 800, 100), 0), 1, "a little later in the second one");
        assert_eq!(duo(true, 40, (500, 500, 0), 40), 1, "then holding still: still the same person");
        assert_eq!(duo(true, 40, (500, 700, 0), 0), 2, "another pace");
        assert_eq!(duo(true, 40, (600, 600, 300), 0), 2, "in turns");
        assert_eq!(duo(true, 40, (250, 300, 0), 0), 2, "both fast");
        assert_eq!(duo(true, 0, (500, 500, 0), 40), 2, "nobody moves: nothing to compare once going in is long ago");
    }

    #[test]
    fn each_part_has_its_own_numbers() {
        let mut r = Rig::new();
        let ass = |d| Reading { kind: ZoneKind::Socket, name: "Ass", depth: [0.0, d] };
        let pussy = |d| Reading { kind: ZoneKind::Socket, name: "Pussy", depth: [0.0, d] };
        let cock = |d| Reading { kind: ZoneKind::Plug, name: "HorseCock", depth: [0.0, d] };
        r.thrusts(20, "Pussy", false);
        for i in 0..200 {
            let d = if i % 10 < 5 { 0.6 } else { 0.2 };
            r.at(&[pussy(d), ass(0.5)]);
        }
        for i in 0..400 {
            r.at(&[cock(if i % 20 < 10 { 0.9 } else { 0.3 })]);
        }
        let v = View::of(&r.book, r.now, &BTreeSet::new(), &BTreeSet::new());
        let (p, c) = (&v.pussy.total, &v.cock.total);
        assert_eq!((p.thrusts, c.thrusts, v.pussy.today.thrusts, v.cock.today.thrusts), (40, 20, 40, 20));
        assert_eq!((p.pace, c.pace, p.deepest, c.deepest), (120, 60, 0.8, 0.9));
        assert!((19_900..=20_000).contains(&p.stay_ms) && (19_900..=20_000).contains(&c.stay_ms), "{} {}", p.stay_ms, c.stay_ms);
        assert!((9_900..=10_000).contains(&v.total.both_ms), "{}", v.total.both_ms);
        assert_eq!((p.last, c.last, p.sessions), (r.now - 400 * 50, r.now, 1));
        // Tomorrow, today is empty and the rest is still there.
        r.rest(IDLE + 1000);
        let v = View::of(&r.book, r.now + 86_400_000, &BTreeSet::new(), &BTreeSet::new());
        assert_eq!((v.pussy.today.clone(), v.pussy.total.thrusts), (Sum::default(), 40));
        let z = &v.zones[0];
        assert_eq!((z.name.as_str(), &z.today, z.week.thrusts, z.week.deepest, z.total.thrusts), ("Pussy", &Sum::default(), 40, 0.8, 40));
        let z = &View::of(&r.book, r.now + 8 * 86_400_000, &BTreeSet::new(), &BTreeSet::new()).zones[0];
        assert_eq!((&z.week, z.total.thrusts), (&Sum::default(), 40));
        // Out for long starts a new stay, a slip doesn't.
        let mut r = Rig::new();
        r.thrusts(10, "Pussy", false);
        r.rest(1_500);
        r.thrusts(10, "Pussy", false);
        assert!((11_000..12_000).contains(&r.book.now.as_ref().unwrap().sum.stay_ms));
        r.rest(5_000);
        r.thrusts(10, "Pussy", false);
        assert!(r.book.now.as_ref().unwrap().sum.stay_ms < 12_000);
    }

    #[test]
    fn finishes_inside_reach_every_sum_also_later() {
        let mut r = Rig::new();
        r.thrusts(1, "Pussy", false);
        let start = r.book.now.as_ref().unwrap().start;
        assert!(r.book.inside(start, "Pussy", 1, 80.0));
        assert!(r.book.inside(start, "Pussy", 0, -30.0));
        let v = View::of(&r.book, r.now, &BTreeSet::new(), &BTreeSet::new());
        assert_eq!((v.today.creampies, v.week.taken, v.pussy.total.taken, v.pussy.total.fullest), (1, 50.0, 50.0, 50.0));
        // Short, but kept for that; and the answer comes after it closed.
        assert!(r.rest(IDLE + 1000));
        assert!(r.book.inside(start, "Pussy", 1, 100.0));
        let b = &r.book;
        assert_eq!((b.total.creampies, b.total.taken, b.total.fullest, b.sessions[0].sum.taken), (2, 150.0, 150.0, 150.0));
        assert_eq!((b.zones[0].sum.creampies, b.zones[0].sum.fullest, b.last_days(1, r.now).taken), (2, 150.0, 150.0));
        r.thrusts(10, "Pussy", false);
        let next = r.book.now.as_ref().unwrap().start;
        r.book.inside(next, "Pussy", 1, 20.0);
        let t = r.book.with_now().total;
        assert_eq!((t.taken, t.fullest), (170.0, 150.0));
        assert!(!r.book.inside(5, "Pussy", 1, 20.0), "no such session");
        assert_eq!(r.book.with_now().total.taken, 170.0);
    }

    #[test]
    fn a_file_from_before_loads_with_everything_in_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sps-stats.json");
        let sum = r#""thrusts":12,"solo":2,"ms":9000,"deepest":0.8,"depth_ms":4500.0,"sessions":1,"partners":1,"came":1,"ml":125.0,"eggs":0"#;
        let day = day_of(T0);
        std::fs::write(&path, format!(r#"{{"total":{{{sum}}},"records":{{"longest_ms":9000,"most_thrusts":12,"fastest":90}},"zones":[{{"kind":"socket","name":"Pussy",{sum}}}],"days":{{"{day}":{{{sum}}}}},"sessions":[{{"start":{T0},"end":{},{sum},"fastest":90,"zones":[{{"kind":"socket","name":"Pussy",{sum}}}]}}]}}"#, T0 + 9000)).unwrap();
        let b = Book::load(&path);
        let v = View::of(&b, T0 + 10_000, &BTreeSet::new(), &BTreeSet::new());
        assert_eq!((v.total.thrusts, v.pussy.today.thrusts, v.pussy.total.last, v.pussy.total.creampies), (12, 12, T0 + 9000, 0));
        b.save(&path).unwrap();
        assert_eq!(Book::load(&path), b);
    }

    #[test]
    fn days_leave_the_week() {
        let mut r = Rig::new();
        r.thrusts(10, "A", false);
        r.rest(8 * 86_400_000);
        r.thrusts(6, "A", false);
        assert_eq!(r.book.with_now().last_days(7, r.now).thrusts, 6);
        assert_eq!(r.book.with_now().total.thrusts, 16);
    }
}
