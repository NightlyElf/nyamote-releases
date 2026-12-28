//! What makes a pregnancy its own: a journal, what each baby is like, scans and achievements. Pure logic
//! like [`crate::pregnancy`]. All of it stays on this PC.


use chrono::{DateTime, Local, Timelike};
use rand::seq::SliceRandom;
use rand::{rngs::StdRng, Rng, SeedableRng};
use serde::{Deserialize, Serialize};

use crate::pregnancy::{Book, Pregnancy};
use crate::spstats::Book as Stats;

/// Notes kept for one pregnancy, and how long one can be.
const MAX_NOTES: usize = 300;
pub const NOTE_CHARS: usize = 1000;
/// Scans kept for one pregnancy.
const MAX_SCANS: usize = 40;
/// The first scan that shows something.
pub const SCAN_FROM: f64 = 6.0;
/// Hours of kicks kept: a week.
const KICK_HOURS: usize = 7 * 24;

/// What a journal entry is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoteKind {
    /// The wearer's own words.
    Mine,
    /// Something that happened: labor, a birth, a first.
    Event,
    /// A small moment Nyamote made up.
    Moment,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Note {
    /// Also its id: no two in one journal have the same.
    pub at: i64,
    pub week10: u16,
    pub kind: NoteKind,
    pub text: String,
}

/// What a baby is like.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Nature {
    Dreamer,
    Gentle,
    Bouncy,
    NightOwl,
    EarlyBird,
    Fighter,
}

impl Nature {
    pub const ALL: [Nature; 6] = [Nature::Dreamer, Nature::Gentle, Nature::Bouncy, Nature::NightOwl, Nature::EarlyBird, Nature::Fighter];

    /// How much it moves at this hour (0–23), against the usual 1.
    pub fn pace(self, hour: u8) -> f64 {
        match self {
            Nature::Dreamer => 0.5,
            Nature::Gentle => 0.9,
            Nature::Bouncy => 1.6,
            Nature::NightOwl if !(5..21).contains(&hour) => 2.0,
            Nature::NightOwl => 0.6,
            Nature::EarlyBird if (5..12).contains(&hour) => 2.0,
            Nature::EarlyBird => 0.7,
            Nature::Fighter => 1.0,
        }
    }

    /// The strength of one kick, from 1 to `most`.
    pub fn strength(self, most: u8, rng: &mut impl Rng) -> u8 {
        let a = rng.gen_range(1..=most);
        match self {
            Nature::Dreamer | Nature::Gentle => a.min(rng.gen_range(1..=most)),
            Nature::Fighter => a.max(rng.gen_range(1..=most)),
            _ => a,
        }
    }
}

/// One hour with kicks in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct KickHour {
    /// Hours since 1970.
    pub hour: i64,
    pub n: u16,
    /// The strongest, 1–3.
    pub top: u8,
}

/// One baby on a scan. Made up, but the size and the heartbeat fit the week.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reading {
    /// Beats per minute.
    pub bpm: u8,
    /// Length in mm and weight in grams.
    pub mm: f64,
    pub g: f64,
    /// How it lies, for the picture.
    pub pose: u8,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Scan {
    pub at: i64,
    pub week10: u16,
    #[serde(default)]
    pub eggs: bool,
    pub babies: Vec<Reading>,
}

/// Everything beside the clock that belongs to one pregnancy.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Diary {
    pub notes: Vec<Note>,
    /// One for each baby.
    pub natures: Vec<Nature>,
    /// Kicks of each baby, and by the hour.
    pub kicks: Vec<u32>,
    pub hours: Vec<KickHour>,
    pub scans: Vec<Scan>,
    /// The week of the next small moment.
    pub next_moment: f64,
}

/// Length in mm and weight in grams at each week; what is between them is read off the line.
const GROWTH: [(f64, f64, f64); 14] = [
    (4.0, 1.0, 0.1), (6.0, 5.0, 0.3), (8.0, 16.0, 1.0), (10.0, 31.0, 4.0), (12.0, 54.0, 14.0), (16.0, 120.0, 100.0), (20.0, 250.0, 300.0),
    (24.0, 300.0, 600.0), (28.0, 380.0, 1000.0), (32.0, 420.0, 1700.0), (36.0, 470.0, 2600.0), (38.0, 495.0, 3100.0), (40.0, 510.0, 3500.0), (43.0, 525.0, 3900.0),
];

fn grown(week: f64) -> (f64, f64) {
    let last = GROWTH.len() - 1;
    let i = GROWTH.iter().rposition(|g| g.0 <= week).unwrap_or(0).min(last - 1);
    let (a, b) = (GROWTH[i], GROWTH[i + 1]);
    let t = ((week - a.0) / (b.0 - a.0)).clamp(0.0, 1.0);
    (a.1 + (b.1 - a.1) * t, a.2 + (b.2 - a.2) * t)
}

/// Small moments: from this week, to this week, for eggs too, and what happened.
const MOMENTS: &[(f64, f64, bool, &str)] = &[
    (3.0, 12.0, true, "Sleepy all day for no reason at all."),
    (4.0, 13.0, true, "The smell of coffee was suddenly too much."),
    (4.0, 14.0, false, "Felt queasy in the morning. Toast helped."),
    (5.0, 40.0, true, "Wanted pickles and ice cream. Together."),
    (6.0, 40.0, true, "Cried a little at a cute video. It was very cute."),
    (8.0, 30.0, true, "Got up for a snack in the middle of the night. No regrets."),
    (9.0, 20.0, true, "Favorite pants no longer close."),
    (12.0, 28.0, true, "People say you glow. You might."),
    (13.0, 30.0, true, "Stood sideways at the mirror for a while."),
    (15.0, 40.0, true, "Talked to the belly. It is a good listener."),
    (18.0, 40.0, false, "It moved when your favorite song came on."),
    (20.0, 40.0, false, "Hiccups! Tiny, steady and not yours."),
    (22.0, 40.0, true, "Balanced a cup on the belly. It stayed."),
    (22.0, 40.0, true, "A hand on the belly, and everything was calm."),
    (24.0, 40.0, false, "A foot, or maybe an elbow, moved across the belly."),
    (26.0, 40.0, true, "Dropped something. It lives on the floor now."),
    (28.0, 42.0, true, "Turning over in bed takes planning."),
    (30.0, 42.0, true, "Sorted the same drawer three times. It has to be perfect."),
    (32.0, 42.0, false, "It kicked your hand away. Rude."),
    (34.0, 42.0, true, "Waddled, and somebody noticed."),
    (36.0, 42.0, true, "The bag is packed. Unpacked. Packed again."),
    (14.0, 42.0, true, "Something hums in there when it is quiet."),
    (30.0, 42.0, true, "The nest needs one more blanket. And one more."),
];

impl Diary {
    pub fn new(babies: u8, rng: &mut impl Rng) -> Self {
        let mut d = Self::default();
        d.meet(babies, rng);
        d
    }

    /// Every baby has a nature, also in a pregnancy from an older version.
    pub fn meet(&mut self, babies: u8, rng: &mut impl Rng) {
        while self.natures.len() < usize::from(babies) {
            self.natures.push(*Nature::ALL.choose(rng).unwrap_or(&Nature::Gentle));
        }
        self.kicks.resize(self.natures.len(), 0);
    }

    fn free(&self, mut at: i64) -> i64 {
        while self.notes.iter().any(|n| n.at == at) {
            at += 1;
        }
        at
    }

    pub fn write(&mut self, kind: NoteKind, text: &str, week: f64, at: i64) {
        let text: String = text.trim().chars().filter(|c| *c == '\n' || !c.is_control()).take(NOTE_CHARS).collect();
        if text.is_empty() {
            return;
        }
        if self.notes.len() >= MAX_NOTES {
            // The wearer's own words go last.
            let Some(i) = self.notes.iter().position(|n| n.kind != NoteKind::Mine) else { return };
            self.notes.remove(i);
        }
        let at = self.free(at);
        self.notes.push(Note { at, week10: (week * 10.0) as u16, kind, text });
    }

    pub fn erase(&mut self, at: i64) {
        self.notes.retain(|n| n.at != at);
    }

    /// Something that happens only once.
    fn first(&mut self, text: &str, week: f64, at: i64) {
        if !self.notes.iter().any(|n| n.kind == NoteKind::Event && n.text == text) {
            self.write(NoteKind::Event, text, week, at);
        }
    }

    /// A small moment, when it is time for one.
    pub fn moment(&mut self, week: f64, eggs: bool, at: i64, rng: &mut impl Rng) {
        if self.next_moment == 0.0 {
            self.next_moment = week + rng.gen_range(1.0..3.0);
        }
        if week < self.next_moment {
            return;
        }
        // Late (the PC was off, or a jump): one, not all that were missed.
        self.next_moment = week + rng.gen_range(1.2..3.2);
        let fits: Vec<&str> = MOMENTS
            .iter()
            .filter(|(from, to, ok, text)| (*from..*to).contains(&week) && (*ok || !eggs) && !self.notes.iter().any(|n| n.text == *text))
            .map(|m| m.3)
            .collect();
        if let Some(text) = fits.choose(rng) {
            self.write(NoteKind::Moment, text, week, at);
        }
    }

    /// Baby `who` kicked.
    pub fn kicked(&mut self, who: usize, strength: u8, week: f64, at: i64) {
        if let Some(k) = self.kicks.get_mut(who) {
            *k = k.saturating_add(1);
        }
        let hour = at.div_euclid(3_600_000);
        match self.hours.last_mut() {
            Some(h) if h.hour == hour => (h.n, h.top) = (h.n.saturating_add(1), h.top.max(strength)),
            _ => self.hours.push(KickHour { hour, n: 1, top: strength }),
        }
        let extra = self.hours.len().saturating_sub(KICK_HOURS);
        self.hours.drain(..extra);
        self.first("The first kick!", week, at);
        if strength == 3 {
            self.first("The first really big kick.", week, at);
        }
    }

    pub fn total_kicks(&self) -> u32 {
        self.kicks.iter().fold(0, |a, k| a.saturating_add(*k))
    }

    /// A new scan. `None` when it is too early to see something.
    pub fn scan(&mut self, p: &Pregnancy, now: i64) -> Option<Scan> {
        let week = p.week(now);
        if week < SCAN_FROM {
            return None;
        }
        let week10 = (week * 10.0) as u16;
        let babies = (0..p.babies)
            .map(|i| {
                // Each baby is a bit bigger or smaller than usual, the same on every scan.
                let mut own = StdRng::seed_from_u64(p.length as u64 ^ (u64::from(i) + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ u64::from(p.babies));
                let mut today = StdRng::seed_from_u64(now as u64 ^ u64::from(i));
                let k = own.gen_range(0.92..1.08) * if p.babies > 1 { 0.95 } else { 1.0 };
                let (mm, g) = grown(week);
                // Fast at first, highest around week 9, then slowly down.
                let base = if week < 9.0 { 110.0 + (week - 6.0) * 20.0 } else { 170.0 - (week - 9.0).min(31.0) * 1.0 };
                Reading { bpm: (base + today.gen_range(-6.0..6.0)).round() as u8, mm: (mm * k * 10.0).round() / 10.0, g: (g * k * k * 10.0).round() / 10.0, pose: today.gen_range(0..4) }
            })
            .collect();
        let s = Scan { at: now, week10, eggs: p.eggs, babies };
        self.first("The first scan.", week, now);
        self.scans.push(s.clone());
        let extra = self.scans.len().saturating_sub(MAX_SCANS);
        self.scans.drain(..extra);
        Some(s)
    }
}

/// An achievement: its id, name and what it takes.
pub const AWARDS: &[(&str, &str, &str)] = &[
    ("begun", "Knocked up", "Get pregnant"),
    ("first_try", "One shot was enough", "Get pregnant from a single time"),
    ("kick", "Somebody's home", "Feel the first kick"),
    ("kicks_1000", "Dance floor", "1,000 kicks in one pregnancy"),
    ("scan", "Say cheese", "Take a scan"),
    ("scans_10", "Photo album", "10 scans in one pregnancy"),
    ("notes_10", "Kiss and tell", "Write 10 notes in one pregnancy"),
    ("born", "Hello, little one", "Give birth"),
    ("twins", "Buy one, get one", "Give birth to twins or more"),
    ("full_house", "Full house", "Give birth to five or more at once"),
    ("clutch", "Stuffed with eggs", "Lay eggs"),
    ("hatched", "Out of the shell", "Hatch a clutch"),
    ("overdue", "Ready to pop", "Give birth after week 41"),
    ("births_5", "Can't keep my legs closed", "Give birth 5 times"),
    ("babies_25", "A whole classroom", "25 babies and eggs in all"),
    ("other", "Left a little something inside", "Get someone else pregnant"),
    ("both", "Breed and be bred", "Be pregnant while someone carries yours"),
    ("named", "What's in a name", "Name one of your little ones"),
    ("cuddles_50", "Never put down", "Cuddle the same little one 50 times"),
    ("steps", "First steps", "Have a little one that walks"),
    ("grown", "They grow up so fast", "Have a little one that is all grown up"),
    // From here on see [`from_stats`].
    ("spark", "First spark", "Have your first session"),
    ("slow_burn", "Slow burn", "Make one session last 30 minutes"),
    ("all_night", "All night long", "Make one session last 2 hours"),
    ("thrusts_1000", "Can't get enough", "1,000 thrusts in one session"),
    ("fast", "Weak in the knees", "Reach 150 thrusts a minute"),
    ("deep", "Every last inch", "All the way in, at least once"),
    ("finish", "Over the edge", "Finish for the first time"),
    ("finish_50", "Insatiable", "Finish 50 times"),
    ("mess", "What a mess", "Finish with 10 liters in all"),
    ("partners_10", "Heartbreaker", "Have 10 partners"),
    ("three", "Room for one more", "3 partners in one session"),
    ("solo", "A little me time", "500 thrusts all by yourself"),
    ("hours_24", "Lost in you", "24 hours of contact in all"),
    ("midnight", "After midnight", "Start a session between midnight and 4"),
    ("encore", "Once more, with feeling", "5 times before finding out if it took"),
    ("in_sync", "Perfect timing", "Finish within 10 seconds of a linked partner"),
    ("flame", "Old flame", "Have little ones with the same partner 3 times"),
];

pub fn award_name(id: &str) -> &'static str {
    AWARDS.iter().find(|a| a.0 == id).map_or("", |a| a.1)
}

/// How far an achievement is that counts something.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Step {
    pub have: u64,
    pub need: u64,
    /// "min", "h" or "L"; empty for a plain number.
    pub unit: &'static str,
}

impl Step {
    /// Nothing for what happens once: there is no halfway.
    pub fn of(have: u64, need: u64, unit: &'static str) -> Option<Self> {
        (need > 1).then_some(Self { have: have.min(need), need, unit })
    }
}

const fn yes(b: bool) -> (u64, u64, &'static str) {
    (b as u64, 1, "")
}

/// How much there is and how much it takes, for the ones that mostly come from the SPS stats. A session counts
/// once it is over.
fn from_stats(book: &Book, sps: &Stats, id: &str) -> (u64, u64, &'static str) {
    let (t, r) = (&sps.total, &sps.records);
    let longest = (r.longest_ms / 60_000).max(0) as u64;
    match id {
        "spark" => yes(t.sessions >= 1),
        "slow_burn" => (longest, 30, "min"),
        "all_night" => (longest, 120, "min"),
        "thrusts_1000" => (r.most_thrusts, 1000, ""),
        "fast" => (r.fastest.into(), 150, ""),
        "deep" => yes(t.deepest >= 0.98),
        "finish" => yes(t.came >= 1),
        "finish_50" => (t.came.into(), 50, ""),
        "mess" => ((t.ml / 1000.0) as u64, 10, "L"),
        "partners_10" => (t.partners.into(), 10, ""),
        "three" => (sps.sessions.iter().map(|s| s.sum.partners).max().unwrap_or(0).into(), 3, ""),
        "solo" => (t.solo, 500, ""),
        "hours_24" => (t.ms / 3_600_000, 24, "h"),
        "midnight" => yes(sps.sessions.iter().any(|s| DateTime::from_timestamp_millis(s.start).is_some_and(|d| d.with_timezone(&Local).hour() < 4))),
        "encore" => {
            let mine = book.slots.values().flat_map(|s| [s.wait.as_ref().map(|w| w.times), s.now.as_ref().map(|p| p.times)]).flatten();
            (mine.chain(book.others.iter().map(|o| o.times)).max().unwrap_or(0).into(), 5, "")
        }
        "in_sync" => yes(sps.synced >= 1),
        "flame" => (book.people().iter().map(|p| p.carried + p.gave).max().unwrap_or(0) as u64, 3, ""),
        _ => yes(false),
    }
}

/// The same for all of them. What is earned and the bar in the window both come from here.
fn steps(book: &Book, sps: &Stats, now: i64) -> Vec<(&'static str, (u64, u64, &'static str))> {
    let all: Vec<_> = book.slots.values().collect();
    let past: Vec<_> = all.iter().flat_map(|s| &s.past).collect();
    let live: Vec<_> = all.iter().filter_map(|s| s.now.as_ref()).collect();
    let diaries: Vec<&Diary> = live.iter().map(|p| &p.diary).chain(past.iter().map(|p| &p.diary)).collect();
    let most = |f: &dyn Fn(&Diary) -> usize| diaries.iter().map(|d| f(d)).max().unwrap_or(0) as u64;
    let kicks = most(&|d| d.total_kicks() as usize);
    let scans = most(&|d| d.scans.len());
    let born: u64 = past.iter().filter(|p| !p.eggs).map(|p| p.babies).max().unwrap_or(0).into();
    let grown = |what: &str| yes(book.kids.iter().any(|k| k.firsts().iter().any(|f| f.name == what && f.at <= now)));
    let of = |id: &str| match id {
        "begun" => yes(!live.is_empty() || !past.is_empty()),
        "first_try" => yes(live.iter().any(|p| p.times == 1)),
        "kick" => yes(kicks > 0),
        "kicks_1000" => (kicks, 1000, ""),
        "scan" => yes(scans > 0),
        "scans_10" => (scans, 10, ""),
        "notes_10" => (most(&|d| d.notes.iter().filter(|n| n.kind == NoteKind::Mine).count()), 10, ""),
        "born" => yes(born >= 1),
        "twins" => yes(born >= 2),
        "full_house" => (born, 5, ""),
        "clutch" => yes(past.iter().any(|p| p.eggs)),
        // Its clutch is gone again, so the eggs are out.
        "hatched" => yes(all.iter().any(|s| s.past.iter().any(|p| p.eggs && !s.clutches.iter().any(|c| c.laid == p.born)))),
        "overdue" => yes(past.iter().any(|p| p.week10 >= 410)),
        "births_5" => (past.len() as u64, 5, ""),
        "babies_25" => (past.iter().map(|p| u64::from(p.babies)).sum(), 25, ""),
        "other" => yes(book.others.iter().any(|o| o.babies > 0 && o.known)),
        "named" => yes(book.kids.iter().any(|k| k.name.is_some())),
        "cuddles_50" => (book.kids.iter().map(|k| k.cuddles).max().unwrap_or(0).into(), 50, ""),
        "steps" => grown("First steps"),
        "grown" => grown("All grown up"),
        "both" => yes(book.others.iter().any(|o| o.pregnant()) && !live.is_empty()),
        _ => from_stats(book, sps, id),
    };
    AWARDS.iter().map(|a| (a.0, of(a.0))).collect()
}

/// Give what is earned now and was not before; the new ones.
pub fn award(book: &mut Book, sps: &Stats, now: i64) -> Vec<&'static str> {
    let new: Vec<&'static str> = steps(book, sps, now).into_iter().filter(|(id, (have, need, _))| have >= need && !book.awards.contains_key(*id)).map(|s| s.0).collect();
    for id in &new {
        book.awards.insert((*id).to_owned(), now);
    }
    new
}

/// An achievement for the window.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Award {
    pub id: &'static str,
    pub name: &'static str,
    pub how: &'static str,
    pub at: Option<i64>,
    /// How far, for the ones that count something.
    pub step: Option<Step>,
}

pub fn awards(book: &Book, sps: &Stats, now: i64) -> Vec<Award> {
    let steps = steps(book, sps, now);
    AWARDS
        .iter()
        .zip(steps)
        .map(|((id, name, how), (_, (have, need, unit)))| Award { id, name, how, at: book.awards.get(*id).copied(), step: Step::of(have, need, unit) })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_is_full_exactly_when_it_is_earned() {
        let step = |sps: &Stats, id: &str| awards(&Book::default(), sps, 1).into_iter().find(|a| a.id == id).unwrap().step;
        let mut sps = Stats::default();
        for (ml, liters) in [(9_999.0, 9), (10_000.0, 10), (50_000.0, 10)] {
            sps.total.ml = ml;
            assert_eq!(step(&sps, "mess"), Some(Step { have: liters, need: 10, unit: "L" }));
            assert_eq!(award(&mut Book::default(), &sps, 1).contains(&"mess"), liters == 10);
        }
        sps.records.longest_ms = 30 * 60_000 - 1;
        assert_eq!(step(&sps, "slow_burn").map(|s| s.have), Some(29));
        assert!(!award(&mut Book::default(), &sps, 1).contains(&"slow_burn"));
        assert!(step(&sps, "finish").is_none(), "nothing between no and yes");
    }

    fn rng() -> StdRng {
        StdRng::seed_from_u64(3)
    }

    #[test]
    fn every_achievement_has_a_picture() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui/awards");
        let ids: std::collections::BTreeSet<_> = AWARDS.iter().map(|a| a.0).collect();
        assert_eq!(ids.len(), AWARDS.len(), "each id once");
        for id in ids {
            assert!(dir.join(format!("{id}.webp")).is_file(), "{id}");
        }
    }

    #[test]
    fn some_achievements_come_from_the_stats() {
        use crate::spstats::{Session, Sum};
        use chrono::TimeZone;
        let mut b = Book::default();
        assert!(award(&mut b, &Stats::default(), 1).is_empty(), "nothing for nothing");
        let night = Local.with_ymd_and_hms(2026, 6, 10, 1, 0, 0).unwrap().timestamp_millis();
        let day = Local.with_ymd_and_hms(2026, 6, 10, 15, 0, 0).unwrap().timestamp_millis();
        let mut s = Stats::default();
        let mut session = |start: i64, minutes: i64, fastest: u16, sum: Sum| {
            s.now = Some(Session { start, end: start + minutes * 60_000, fastest, sum, ..Session::default() });
            let going = award(&mut b, &s, 2);
            assert!(s.finish());
            (going, award(&mut b, &s, 2))
        };
        let (going, done) = session(day, 29, 149, Sum { thrusts: 999, solo: 499, deepest: 0.9, partners: 2, ..Sum::default() });
        assert!(going.is_empty(), "only once it is over");
        assert_eq!(done, ["spark"]);
        assert_eq!(session(night, 30, 150, Sum { thrusts: 1000, solo: 1, deepest: 1.0, partners: 3, came: 1, ml: 125.0, ..Sum::default() }).1,
            ["slow_burn", "thrusts_1000", "fast", "deep", "finish", "three", "solo", "midnight"]);
        assert_eq!(session(day, 120, 10, Sum { ms: 24 * 3_600_000, partners: 5, came: 49, ml: 9_875.0, ..Sum::default() }).1,
            ["all_night", "finish_50", "mess", "partners_10", "hours_24"]);
        // Resetting the stats takes nothing away.
        assert!(award(&mut b, &Stats::default(), 3).is_empty() && b.awards.len() == 14);
        assert_eq!(awards(&b, &Stats::default(), 3).iter().filter(|a| a.at.is_some()).count(), 14);
    }

    #[test]
    fn notes_have_their_own_time_and_the_wearers_stay_longest() {
        let mut d = Diary::default();
        d.write(NoteKind::Mine, "  hi\u{7} there\nyou ", 3.25, 10);
        d.write(NoteKind::Mine, "again", 3.25, 10);
        d.write(NoteKind::Mine, " \n ", 3.25, 10);
        assert_eq!(d.notes.iter().map(|n| (n.at, n.week10, n.text.as_str())).collect::<Vec<_>>(), [(10, 32, "hi there\nyou"), (11, 32, "again")]);
        for i in 0..400 {
            d.write(NoteKind::Moment, "x", 4.0, 100 + i);
        }
        assert_eq!(d.notes.len(), MAX_NOTES);
        assert_eq!(d.notes[0].text, "hi there\nyou");
        d.erase(10);
        assert_eq!(d.notes[0].text, "again");
    }

    #[test]
    fn moments_come_now_and_then_and_never_twice() {
        let (mut d, mut r) = (Diary::default(), rng());
        for i in 0..4000 {
            d.moment(f64::from(i) / 100.0, false, i64::from(i), &mut r);
        }
        assert!((10..=30).contains(&d.notes.len()), "{}", d.notes.len());
        let mut texts: Vec<_> = d.notes.iter().map(|n| &n.text).collect();
        texts.sort();
        texts.dedup();
        assert_eq!(texts.len(), d.notes.len());
        // A jump of many weeks brings one.
        let mut d = Diary { next_moment: 2.0, ..Diary::default() };
        d.moment(30.0, false, 1, &mut r);
        d.moment(30.1, false, 2, &mut r);
        assert_eq!(d.notes.len(), 1);
    }

    #[test]
    fn kicks_are_kept_by_baby_and_hour() {
        let mut d = Diary::new(2, &mut rng());
        assert_eq!((d.natures.len(), d.kicks.len()), (2, 2));
        const H: i64 = 3_600_000;
        d.kicked(0, 1, 20.0, H);
        d.kicked(1, 3, 20.0, H + 5);
        d.kicked(1, 2, 20.0, 2 * H);
        assert_eq!(d.kicks, [1, 2]);
        assert_eq!(d.hours, [KickHour { hour: 1, n: 2, top: 3 }, KickHour { hour: 2, n: 1, top: 2 }]);
        assert_eq!(d.notes.len(), 2, "the first one, and the first big one");
        for i in 0..500 {
            d.kicked(0, 1, 20.0, (10 + i) * H);
        }
        assert_eq!(d.hours.len(), KICK_HOURS);
    }

    #[test]
    fn natures_differ_by_the_hour() {
        assert!(Nature::NightOwl.pace(2) > Nature::NightOwl.pace(14));
        assert!(Nature::EarlyBird.pace(7) > Nature::EarlyBird.pace(20));
        let mut r = rng();
        let mean = |n: Nature, r: &mut StdRng| (0..3000).map(|_| f64::from(n.strength(3, r))).sum::<f64>() / 3000.0;
        assert!(mean(Nature::Fighter, &mut r) > mean(Nature::Bouncy, &mut r) + 0.2);
        assert!(mean(Nature::Gentle, &mut r) < mean(Nature::Bouncy, &mut r) - 0.2);
    }

    #[test]
    fn growth_is_steady() {
        let all: Vec<_> = (16..180).map(|w| grown(f64::from(w) / 4.0)).collect();
        assert!(all.windows(2).all(|w| w[1].0 >= w[0].0 && w[1].1 >= w[0].1));
        assert_eq!(grown(20.0), (250.0, 300.0));
        assert_eq!(grown(60.0), (525.0, 3900.0));
    }
}
