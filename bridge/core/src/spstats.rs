//! SPS stats: sessions, thrusts, time, depth and pace, per zone and all together. This is only the
//! arithmetic and the file; the engine feeds it depths. The file stays on the wearer's PC.

use std::collections::{BTreeMap, VecDeque};

use chrono::{DateTime, Datelike, Local, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::depth::ZoneKind;
use crate::engine::Strokes;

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
}

impl Sum {
    fn add(&mut self, o: &Sum) {
        self.thrusts += o.thrusts;
        self.solo += o.solo;
        self.ms += o.ms;
        self.deepest = self.deepest.max(o.deepest);
        self.depth_ms += o.depth_ms;
        self.sessions += o.sessions;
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

    fn worth_keeping(&self) -> bool {
        self.sum.thrusts >= KEEP_THRUSTS || self.sum.ms >= KEEP_MS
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
    /// The session going on, so a crash loses at most a minute of it.
    pub now: Option<Session>,
}

fn day_of(ms: i64) -> i32 {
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
}

/// Follows the depths and writes them into the book.
#[derive(Debug, Clone, Default)]
pub struct Tracker {
    zones: BTreeMap<(ZoneKind, String), Following>,
    recent: VecDeque<i64>,
    last: i64,
    /// The deepest contact now, 0 without any.
    pub depth: f32,
}

impl Tracker {
    /// Another avatar: what was followed is gone, the session goes on.
    pub fn forget_zones(&mut self) {
        self.zones.clear();
        self.depth = 0.0;
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// The zones now. Call it often; true when a session was just closed (kept or not).
    pub fn step(&mut self, book: &mut Book, now: i64, readings: &[Reading], idle_ms: i64) -> bool {
        // After the PC slept, the gap is not contact.
        let dt = if self.last == 0 { 0 } else { (now - self.last).clamp(0, 1000) as u64 };
        self.last = now;
        let mut closed = false;
        if book.now.as_ref().is_some_and(|s| now - s.end > idle_ms || now < s.end) {
            book.finish();
            self.recent.clear();
            closed = true;
        }
        self.depth = 0.0;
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
            if depth <= CONTACT || now - f.moved_at > STUCK {
                continue;
            }
            if stroke {
                f.stroke_at = now;
                self.recent.push_back(now);
            }
            self.depth = self.depth.max(depth);
            let s = book.now.get_or_insert_with(|| Session { start: now, end: now, ..Session::default() });
            if let Some(z) = zone_in(&mut s.zones, r.kind, r.name) {
                z.sum.contact(depth, dt);
                z.sum.thrusts += u64::from(stroke);
                z.sum.solo += u64::from(stroke && solo);
            }
            s.sum.thrusts += u64::from(stroke);
            s.sum.solo += u64::from(stroke && solo);
        }
        while self.recent.front().is_some_and(|t| now - t > PACE_MS) {
            self.recent.pop_front();
        }
        if self.depth > 0.0 {
            let pace = self.pace(now);
            let steady = self.recent.len() >= PACE_RECORD;
            if let Some(s) = &mut book.now {
                s.end = now;
                s.sum.contact(self.depth, dt);
                if steady {
                    s.fastest = s.fastest.max(pace);
                }
            }
        }
        closed
    }

    /// Thrusts per minute now; 0 when it stopped.
    pub fn pace(&self, now: i64) -> u16 {
        let (Some(first), Some(last)) = (self.recent.front(), self.recent.back()) else { return 0 };
        if self.recent.len() < 3 || now - last > 3000 || last <= first {
            return 0;
        }
        ((self.recent.len() - 1) as i64 * 60_000 / (last - first)).clamp(0, 999) as u16
    }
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
    /// Most thrusts first, each with its average depth.
    pub zones: Vec<(ZoneSum, f32)>,
    /// Newest first, each with its average depth.
    pub sessions: Vec<(Session, f32)>,
}

impl View {
    pub fn of(book: &Book, now: i64) -> Self {
        let b = book.with_now();
        let today = day_of(now);
        let date = |d| NaiveDate::from_num_days_from_ce_opt(d).map(|d| d.to_string()).unwrap_or_default();
        let mut zones: Vec<_> = b.zones.iter().map(|z| (z.clone(), z.sum.average())).collect();
        zones.sort_by(|a, b| (b.0.sum.thrusts, b.0.sum.ms).cmp(&(a.0.sum.thrusts, a.0.sum.ms)));
        Self {
            today: b.last_days(1, now),
            week: b.last_days(7, now),
            average: b.total.average(),
            days: (today - 13..=today).map(|d| (date(d), b.days.get(&d).cloned().unwrap_or_default())).collect(),
            zones,
            // The one going on has its own place on the page.
            sessions: book.sessions.iter().rev().map(|s| (s.clone(), s.sum.average())).collect(),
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
        let v = View::of(&r.book, r.now);
        assert_eq!((v.today.thrusts, v.week.thrusts, v.total.thrusts, v.total.sessions), (16, 16, 16, 2));
        assert_eq!((v.days.len(), v.sessions.len(), v.zones[0].0.sum.thrusts), (14, 1, 16));
        assert_eq!(r.book.total.thrusts, 10, "looking changes nothing");
        r.book.save(&path).unwrap();
        let b = Book::load(&path);
        assert_eq!((b.total.thrusts, b.sessions.len(), b.now), (16, 2, None));
        std::fs::write(&path, "{").unwrap();
        assert_eq!(Book::load(&path), Book::default());
        assert!(path.with_extension("broken.json").exists());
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
