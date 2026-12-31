//! A pregnancy on a clock, for avatars with the VRChat Pregnancy System: how far along it is, when the
//! baby kicks, how labor goes, whether a try worked. Pure logic on millisecond timestamps, with no OSC:
//! `engine/preg.rs` reads the avatar and writes to it.
//!
//! A pregnancy is stored as the moment it began, never as a size, so it is right after any time away.

use std::collections::{BTreeMap, BTreeSet};

use rand::Rng;
use serde::{Deserialize, Serialize};

use crate::diary::{Diary, NoteKind};
use crate::family::{Kid, Person};
use crate::finish::{Came, Guess};
use crate::plays::{Join, Plays, Right};
use crate::species::Species;
use nyamote_protocol::carry::{CarryStage, Carried};
use nyamote_protocol::prefabs::words;
use nyamote_protocol::tuning::Tuning;

pub const WEEKS: f64 = 40.0;
const MIN: i64 = 60_000;
const HOUR: i64 = 60 * MIN;
const DAY: i64 = 24 * HOUR;

/// A pregnancy lasts from an hour to 9 months or so.
pub const LENGTH_MS: (i64, i64) = (HOUR, 400 * DAY);
/// The labor button and the hold on Start work from this week.
pub const LABOR_FROM: f64 = 37.0;
/// First kicks, strong ones, big ones.
const KICKS_FROM: f64 = 16.0;
const STRONG_FROM: f64 = 24.0;
const BIG_FROM: f64 = 32.0;
/// A kick shows this long; a contraction lasts longer.
pub const KICK_MS: i64 = 1500;
pub const CONTRACTION_MS: i64 = 30_000;
/// The belly goes down over this long after a birth.
pub const BIRTH_MS: i64 = 10_000;
/// Overdue, the belly reaches its largest after this many weeks.
const OVERDUE_WEEKS: f64 = 6.0;
/// How many past pregnancies are kept.
const MAX_PAST: usize = 50;
/// Others the wearer got pregnant, kept at most.
const MAX_OTHERS: usize = 60;
/// How long one that didn't take stays listed.
const SHOW_MISS: i64 = 24 * 3_600_000;
/// People saved with one try. No instance holds more.
const MAX_PEOPLE: usize = 100;
/// Tries kept in one wait.
const MAX_TRIES: usize = 20;

/// How the wearer wants it to go.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Plan {
    /// The bridge runs the pregnancy while the companion app is not there.
    pub run: bool,
    /// How long the next pregnancy lasts, in minutes.
    pub length_min: u32,
    /// Each avatar has its own pregnancy.
    pub per_avatar: bool,
    pub chance: Chance,
    /// Someone finishing in an SPS socket can start a pregnancy.
    pub sps: bool,
    /// Any socket counts, not only vaginal ones.
    pub any_socket: bool,
    /// While another app runs it: the journal, the nursery and what the wearer feels go along.
    pub with_app: bool,
    /// What to do when it looks like someone finished inside, and how to tell.
    pub came: Came,
    pub guess: Guess,
    /// The wearer's own parameter that says so when it comes on. Empty: none.
    pub came_param: String,
    /// How deep counts (percent), and for how long (seconds) with [`Guess::Hold`].
    pub depth: u8,
    pub hold_s: u16,
    /// Minutes until a try's result shows; 0: a twentieth of the pregnancy's length.
    pub wait_min: u32,
    pub eggs: bool,
    pub hatch_h: u16,
    pub labor: LaborStart,
    pub labor_min: u16,
    /// Bigger with more babies and when overdue.
    pub grow_extra: bool,
    /// The belly is hidden, and labor waits, in public instances.
    pub hide_public: bool,
    /// Hide belly, belly sounds and who sees it follow the wearer from avatar to avatar.
    pub follow: bool,
    /// Kicks and contractions on the wearer's own toys, percent. 0: off.
    pub feel: u8,
    /// Show the other parent's name on panels.
    pub show_partner: bool,
    /// The hours with [`Chance::Hours`], in minutes of the wearer's day. May go past midnight.
    pub fertile_from: u16,
    pub fertile_to: u16,
    /// Avatars that share one pregnancy, apart from the others.
    pub groups: Vec<Group>,
    /// By avatar id, then socket name: the wearer's own pick of what counts.
    pub holes: BTreeMap<String, BTreeMap<String, bool>>,
    /// Save who was in the instance with each try, so the wearer can pick the other parent.
    pub people: bool,
    /// The wearer's own plug can get someone else pregnant.
    pub sire: bool,
    pub shock: ShockFeel,
    /// Lines in the VRChat chatbox: when something happens, and the week every now and then.
    pub chat_events: bool,
    pub chat_week: bool,
    /// May hold {week}, {babies} and {left}.
    pub chat_text: String,
    pub chat_every: u16,
    /// Kicks and contractions in the SteamVR controllers, percent. 0: off.
    pub feel_vr: u8,
    /// The same, to OscGoesBrrr.
    pub feel_ogb: u8,
    /// What viewers may do on the panels.
    pub join: Join,
    /// Not the wearer's: the numbers for everyone, put in by the engine.
    #[serde(skip)]
    pub nums: Nums,
}

/// What of [`Tuning`] a pregnancy goes by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Nums {
    /// The chance in percent for each fertile level.
    pub chances: [u8; 4],
    /// The same for someone the wearer finishes in.
    pub sire: u8,
    /// The usual number of babies. 1: mostly one, sometimes twins or more.
    pub litter: u8,
    /// How many of 100 have two, three and four babies.
    pub babies: [u8; 3],
    /// How many of 100 births begin with the water breaking.
    pub water: u8,
}

impl From<&Tuning> for Nums {
    fn from(t: &Tuning) -> Self {
        Self { chances: t.chances, sire: t.sire, litter: t.litter, babies: t.babies, water: t.water }
    }
}

impl Default for Nums {
    fn default() -> Self {
        Self::from(&Tuning::default())
    }
}

/// Avatars with one pregnancy between them.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Group {
    /// Made once and never used again, so a new group can't find an old one's pregnancy.
    pub id: String,
    pub name: String,
    /// Avatar id and the name to show.
    pub avatars: BTreeMap<String, String>,
}

/// Kicks, contractions and births on the wearer's own shockers. Off until they turn it on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShockFeel {
    pub kicks: bool,
    pub contractions: bool,
    pub birth: bool,
    /// Also from another app's pregnancy. Apart, since such an app can drive shockers itself.
    pub app: bool,
    pub how: nyamote_protocol::bridge::ShockAction,
    /// 1–100 for the strongest; never above the shocker's own limit.
    pub strength: u8,
    pub ms: u16,
    /// Ids of the shockers that may do it.
    pub shockers: BTreeSet<String>,
}

impl Default for ShockFeel {
    fn default() -> Self {
        Self { kicks: false, contractions: false, birth: false, app: false, how: nyamote_protocol::bridge::ShockAction::Vibrate, strength: 20, ms: 500, shockers: BTreeSet::new() }
    }
}

impl Default for Plan {
    fn default() -> Self {
        Self {
            run: false,
            length_min: 40 * 24 * 60,
            per_avatar: false,
            chance: Chance::Cycle,
            sps: true,
            any_socket: false,
            with_app: true,
            came: Came::default(),
            guess: Guess::default(),
            came_param: String::new(),
            depth: 30,
            hold_s: 20,
            wait_min: 0,
            eggs: false,
            hatch_h: 72,
            labor: LaborStart::Surprise,
            labor_min: 20,
            grow_extra: true,
            hide_public: true,
            follow: true,
            feel: 0,
            show_partner: false,
            fertile_from: 20 * 60,
            fertile_to: 23 * 60,
            groups: Vec::new(),
            holes: BTreeMap::new(),
            people: true,
            sire: false,
            shock: ShockFeel::default(),
            chat_events: false,
            chat_week: false,
            chat_text: "♡ Week {week}, {left} to go".into(),
            chat_every: 10,
            feel_vr: 0,
            feel_ogb: 0,
            join: Join::default(),
            nums: Nums::default(),
        }
    }
}

impl Plan {
    pub fn length_ms(&self) -> i64 {
        (i64::from(self.length_min) * MIN).clamp(LENGTH_MS.0, LENGTH_MS.1)
    }

    fn wait_ms(&self) -> i64 {
        match self.wait_min {
            0 => (self.length_ms() / 20).clamp(2 * MIN, DAY),
            m => (i64::from(m) * MIN).min(self.length_ms() / 4),
        }
    }

    /// Whether this minute of the day is in the wearer's fertile hours.
    pub fn fertile_at(&self, minute: u16) -> bool {
        let (a, b) = (self.fertile_from.min(1439), self.fertile_to.min(1439));
        if a <= b { (a..b).contains(&minute) } else { minute >= a || minute < b }
    }

    fn labor_ms(&self) -> i64 {
        i64::from(self.labor_min.clamp(1, 24 * 60)) * MIN
    }
}

/// What decides whether a try works.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Chance {
    /// The wearer's Nyamote cycle: one of [`Nums::chances`] by how fertile they are.
    #[default]
    Cycle,
    /// The highest in the hours the wearer picked, else the lowest.
    Hours,
    Always,
    Never,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LaborStart {
    /// A day around week 40, picked when the pregnancy begins. Earlier with more babies.
    #[default]
    Surprise,
    Due,
    /// Only when the wearer says so.
    Manual,
}

/// What the parents are, and so the babies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Kin {
    /// The wearer. `None`: they never picked one, so what they wear now.
    pub own: Option<Species>,
    /// The other parent. `None`: nobody said.
    pub other: Option<Species>,
    /// One bit for each baby: it takes after the other parent.
    takes: u8,
}

impl Kin {
    /// With one bit for each baby that takes after the other parent.
    pub fn both(own: Option<Species>, other: Option<Species>, takes: u8) -> Self {
        Self { own, other, takes }
    }

    /// What each of `n` babies is.
    pub fn of(&self, n: u8, worn: Species) -> Vec<Species> {
        let own = self.own.unwrap_or(worn);
        (0..n).map(|i| self.other.filter(|_| self.takes >> (i % 8) & 1 == 1).unwrap_or(own)).collect()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pregnancy {
    /// When it would have begun had it never been paused or sped up.
    pub began: i64,
    pub length: i64,
    #[serde(default)]
    pub paused: Option<i64>,
    pub babies: u8,
    #[serde(default)]
    pub eggs: bool,
    /// The week labor starts by itself, if it does.
    #[serde(default)]
    pub labor_week: Option<f64>,
    #[serde(default)]
    pub labor: Option<Labor>,
    #[serde(default)]
    pub partner: Option<String>,
    #[serde(default)]
    pub kin: Kin,
    /// Nyamote filled the other parent in; the wearer didn't confirm it yet.
    #[serde(default)]
    pub guessed: bool,
    /// The litter size this body is used to, when it began.
    #[serde(default = "one")]
    pub usual: u8,
    /// Who else was in the instance when it happened, until the wearer picks one or says they don't know.
    /// Only on this PC.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub people: Vec<String>,
    /// How many tries it took; 0: it was started by hand.
    #[serde(default)]
    pub times: u8,
    /// When its wait began, whatever happens to its clock later; 0: it was started by hand.
    #[serde(default)]
    pub since: i64,
    /// The try that worked.
    #[serde(default)]
    pub hit: Option<usize>,
    #[serde(default)]
    pub diary: Diary,
    /// Guesses and votes of viewers, until the birth.
    #[serde(default)]
    pub plays: Plays,
}

fn one() -> u8 {
    1
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Labor {
    /// Time spent in labor so far; it stands still while labor waits.
    pub done: i64,
    pub length: i64,
    /// The water breaks before any contraction.
    #[serde(default)]
    pub water_first: bool,
}

/// `Pregnancy/Labor`.
pub const EARLY: u8 = 1;
pub const WATER: u8 = 2;
pub const PUSHING: u8 = 3;
pub const BORN: u8 = 4;

impl Labor {
    pub(crate) fn phase(&self, eggs: bool) -> u8 {
        let t = self.done as f64 / self.length.max(1) as f64;
        match (eggs, self.water_first) {
            (true, _) if t < 0.6 => EARLY,
            (true, _) => PUSHING,
            (_, true) if t < 0.6 => WATER,
            (_, true) => PUSHING,
            _ if t < 0.5 => EARLY,
            _ if t < 0.8 => WATER,
            _ => PUSHING,
        }
    }

    /// From one contraction to the next, scaled with labor's length (20 minutes is the measure).
    fn gap(&self, eggs: bool) -> i64 {
        let t = self.done as f64 / self.length.max(1) as f64;
        let secs = match self.phase(eggs) {
            EARLY => 300.0 - 180.0 * (t / 0.5).min(1.0),
            WATER => 60.0,
            _ => 45.0,
        };
        let scale = (self.length as f64 / (20 * MIN) as f64).clamp(0.25, 6.0);
        ((secs * scale) as i64 * 1000).max(CONTRACTION_MS + 5000)
    }
}

impl Pregnancy {
    pub fn week(&self, now: i64) -> f64 {
        let t = self.paused.unwrap_or(now) - self.began;
        (t as f64 / self.length.max(1) as f64 * WEEKS).max(0.0)
    }

    pub fn stage(&self, now: i64) -> f64 {
        (self.week(now) / WEEKS).clamp(0.0, 1.0)
    }

    /// When week 40 comes, while the clock runs.
    pub fn due(&self) -> Option<i64> {
        self.paused.is_none().then_some(self.began + self.length)
    }

    /// Beyond a full-term belly: more babies than usual, then slowly up to 1 when overdue.
    pub fn extra(&self, now: i64) -> f64 {
        let over = usize::from(self.babies.saturating_sub(self.usual.max(1)));
        let base = if self.usual <= 1 { [0.0, 0.35, 0.6, 0.8, 0.9].get(over).copied().unwrap_or(0.9) } else { (over as f64 * 0.15).min(0.9) };
        let t = ((self.week(now) - WEEKS) / OVERDUE_WEEKS).clamp(0.0, 1.0);
        base + (1.0 - base) * t * t * (3.0 - 2.0 * t)
    }

    fn set_week(&mut self, week: f64, now: i64) {
        let at = self.paused.unwrap_or(now);
        self.began = at - (week / WEEKS * self.length as f64) as i64;
        self.labor = None;
        if self.labor_week.is_some_and(|w| w <= week) {
            // Jumping past the picked day: labor soon, not at once.
            self.labor_week = Some(week + 0.05);
        }
    }

    fn set_length(&mut self, length: i64, now: i64) {
        let week = self.week(now);
        self.length = length.clamp(LENGTH_MS.0, LENGTH_MS.1);
        self.began = self.paused.unwrap_or(now) - (week / WEEKS * self.length as f64) as i64;
    }
}

/// A try whose result is not known yet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Wait {
    pub since: i64,
    pub until: i64,
    /// Decided at the start, so looking early changes nothing.
    pub babies: u8,
    /// How often someone finished inside so far.
    #[serde(default = "once")]
    pub times: u8,
    /// How much that was in all, in ml.
    #[serde(default)]
    pub ml: f64,
    /// Who else was there at each try.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tries: Vec<Vec<String>>,
    /// The try that worked. Nobody is told before the wait is over.
    #[serde(default)]
    pub hit: Option<usize>,
    /// What the other one was at a try, when their avatar said so.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub kinds: BTreeMap<usize, Species>,
}

/// Someone who follows how it goes for the wearer, through the server.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Carry {
    /// The server's.
    pub id: i64,
    /// Whose pregnancy line it is, and when the wait began.
    pub key: String,
    pub since: i64,
    /// Which tries were theirs.
    pub tries: Vec<usize>,
    pub name: String,
    /// What they were told last.
    pub state: Carried,
}

/// Someone else, with the wearer's baby. Nothing about it ever reaches them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Other {
    /// When it happened; also its id.
    pub at: i64,
    pub until: i64,
    pub length: i64,
    pub babies: u8,
    pub times: u8,
    /// The wait is over.
    #[serde(default)]
    pub known: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub people: Vec<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub guessed: bool,
    /// The wearer was told that they can pick who it is.
    #[serde(default)]
    pub asked: bool,
    #[serde(default)]
    pub born: Option<i64>,
    /// What the wearer was then.
    #[serde(default)]
    pub own: Option<Species>,
    /// Its children are in the nursery.
    #[serde(default)]
    pub raised: bool,
    /// Their own bridge says how it goes, under this id.
    #[serde(default)]
    pub shared: Option<i64>,
    /// And still does: nothing here is a guess or goes by itself.
    #[serde(default)]
    pub live: bool,
    /// Their clock, when it isn't simply `at`.
    #[serde(default)]
    pub began: Option<i64>,
    #[serde(default)]
    pub paused: Option<i64>,
    #[serde(default)]
    pub labor: u8,
    #[serde(default)]
    pub eggs: bool,
    /// How many is still a surprise for them too. `babies` is 1 then.
    #[serde(default)]
    pub unsure: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kin: Vec<Species>,
}

impl Other {
    pub fn pregnant(&self) -> bool {
        self.known && self.babies > 0 && self.born.is_none()
    }

    /// The wait is over and it didn't take.
    pub fn missed(&self) -> bool {
        self.known && self.babies == 0
    }

    pub fn began(&self) -> i64 {
        self.began.unwrap_or(self.at)
    }

    pub fn week(&self, now: i64) -> f64 {
        ((self.born.or(self.paused).unwrap_or(now) - self.began()) as f64 / self.length.max(1) as f64 * WEEKS).max(0.0)
    }

    /// Their bridge said how it goes.
    pub fn follow(&mut self, s: &Carried, name: &str, now: i64) -> Option<Happened> {
        let was = (self.known, self.born.is_some());
        if self.name.is_none() && !self.asked && !name.is_empty() {
            (self.name, self.guessed, self.asked) = (Some(name.to_owned()), false, true);
            self.people.clear();
        }
        self.times = s.times.max(1);
        match s.stage {
            CarryStage::Waiting => {
                self.until = s.until;
                return None;
            }
            CarryStage::Missed => {
                (self.known, self.babies, self.until) = (true, 0, now);
                self.people.clear();
                (self.name, self.guessed) = (None, false);
                return (!was.0).then_some(Happened::TheyDidNot);
            }
            // Its keeper takes it away.
            CarryStage::Ended => return None,
            CarryStage::Pregnant | CarryStage::Born => {}
        }
        (self.known, self.babies, self.unsure) = (true, s.babies.max(1), s.babies == 0);
        (self.began, self.length, self.paused, self.labor, self.eggs) = (Some(s.began), s.length, s.paused, s.labor, s.eggs);
        self.kin.clone_from(&s.kin);
        self.born = s.born;
        if self.born.is_some() {
            if self.name.is_some() {
                self.people.clear();
            }
            return (!was.1).then_some(Happened::TheyHad { babies: self.babies });
        }
        (!was.0).then_some(Happened::TheyConceived)
    }
}

fn once() -> u8 {
    1
}

/// Eggs keeping warm.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Clutch {
    pub eggs: u8,
    pub laid: i64,
    pub hatch: i64,
    #[serde(default)]
    pub kin: Kin,
}

/// A pregnancy that ended in a birth.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Past {
    pub began: i64,
    pub born: i64,
    pub babies: u8,
    pub week10: u16,
    #[serde(default)]
    pub eggs: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub partner: Option<String>,
    #[serde(default)]
    pub kin: Kin,
    /// The other parent is Nyamote's guess, never confirmed.
    #[serde(default)]
    pub guessed: bool,
    /// Who else was there, while no other parent is picked.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub people: Vec<String>,
    #[serde(default)]
    pub diary: Diary,
    /// Its children are in the nursery.
    #[serde(default)]
    pub raised: bool,
    /// The names viewers voted on, the most wanted first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub names: Vec<String>,
    /// As in [`Pregnancy`].
    #[serde(default)]
    pub since: i64,
    #[serde(default)]
    pub hit: Option<usize>,
}

impl Past {
    /// Without the journal and the names, for the status.
    pub fn brief(&self) -> Self {
        Self { people: Vec::new(), diary: Diary::default(), partner: self.partner.clone(), names: Vec::new(), ..*self }
    }
}

/// One pregnancy line: shared by every avatar, or one avatar's own.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Slot {
    pub now: Option<Pregnancy>,
    pub wait: Option<Wait>,
    pub clutches: Vec<Clutch>,
    pub past: Vec<Past>,
}

/// What the wearer last chose for themselves in game, carried to every avatar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Follow {
    pub hide: Option<bool>,
    pub sounds: Option<bool>,
    pub visibility: Option<i32>,
}

/// Everything kept between runs, as its own file.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Book {
    /// By avatar id; the shared one under "".
    pub slots: BTreeMap<String, Slot>,
    pub follow: Follow,
    /// Avatars whose belly we grew. VRChat saves it on each, so it is put back once theirs is over.
    pub grown: BTreeSet<String>,
    /// The avatar worn last, so its pregnancy is at hand while VRChat is closed.
    pub worn: String,
    pub others: Vec<Other>,
    /// Achievements, and when.
    pub awards: BTreeMap<String, i64>,
    /// The nursery, in the order they came.
    pub kids: Vec<Kid>,
    /// What the wearer said about people, by name.
    pub persons: BTreeMap<String, Person>,
    /// Who follows how it goes for the wearer.
    pub carries: Vec<Carry>,
    /// Shared ones the wearer deleted, until the server knows.
    pub let_go: Vec<i64>,
}

impl Book {
    /// Who it probably was: the only one there, or the only one there the wearer already had one with.
    /// Earlier guesses prove nothing.
    pub fn guess(&self, people: &[String]) -> Option<String> {
        if let [one] = people {
            return Some(one.clone());
        }
        let before = |n: &String| {
            self.slots.values().any(|s| s.past.iter().any(|p| !p.guessed && p.partner.as_ref() == Some(n))) || self.others.iter().any(|o| o.known && !o.guessed && o.name.as_ref() == Some(n))
        };
        let mut known = people.iter().filter(|n| before(n));
        known.next().filter(|_| known.next().is_none()).cloned()
    }

    /// The wearer finished in someone else. Gives back whose it is about, by its id, when `people` were kept with it: a name can still come after.
    pub fn sire(&mut self, plan: &Plan, own: Option<Species>, people: Vec<String>, now: i64, rng: &mut impl Rng) -> Option<i64> {
        let hit = rng.gen_range(0..100) < plan.nums.sire;
        let guess = self.guess(&people);
        // The same company again while the wait goes on: most likely the same one.
        let same = |o: &&mut Other| {
            !o.known
                && !o.live
                && match &o.name {
                    Some(n) if !o.guessed => people.contains(n),
                    _ => o.people == people || o.people.iter().any(|p| people.contains(p)),
                }
        };
        if let Some(o) = self.others.iter_mut().rev().find(same) {
            o.times = o.times.saturating_add(1);
            if hit && o.babies == 0 {
                o.babies = Slot::roll_babies(plan, rng);
                // Once the wearer said who it is or isn't, nothing is guessed over it.
                if !o.asked {
                    o.people = people;
                    o.guessed = guess.is_some();
                    o.name = guess;
                    return Some(o.at);
                }
            }
            return None;
        }
        if self.others.len() >= MAX_OTHERS {
            // Room for a new one: the oldest that is over.
            match self.others.iter().position(|o| o.born.is_some() || o.missed()) {
                Some(i) => _ = self.others.remove(i),
                None => return None,
            }
        }
        let babies = if hit { Slot::roll_babies(plan, rng) } else { 0 };
        let mut at = now;
        while self.others.iter().any(|o| o.at == at) {
            at += 1;
        }
        self.others.push(Other { at, until: now + plan.wait_ms(), length: plan.length_ms(), babies, times: 1, people, guessed: guess.is_some(), name: guess, own, ..Other::default() });
        Some(at)
    }

    /// One that their own bridge tells about, and the wearer's didn't count. False when there is no room.
    pub fn other_shared(&mut self, id: i64, own: Option<Species>, now: i64) -> bool {
        if self.others.len() >= MAX_OTHERS {
            match self.others.iter().position(|o| o.born.is_some() || o.missed()) {
                Some(i) => _ = self.others.remove(i),
                None => return false,
            }
        }
        let mut at = now;
        while self.others.iter().any(|o| o.at == at) {
            at += 1;
        }
        self.others.push(Other { at, until: now, length: LENGTH_MS.0, times: 1, own, shared: Some(id), live: true, ..Other::default() });
        true
    }

    /// The avatar of the one the wearer finished in says who it was. A guess, like any other. True when that is new.
    pub fn sire_named(&mut self, id: i64, name: &str) -> bool {
        let Some(o) = self.others.iter_mut().find(|o| o.at == id && !o.known && !o.asked && (o.guessed || o.name.is_none())) else { return false };
        (o.people, o.name, o.guessed) = (vec![name.to_owned()], Some(name.to_owned()), true);
        true
    }

    /// Waits that are over, and births. One that didn't take stays a day without its names, so the wearer sees it.
    pub fn step_others(&mut self, now: i64) -> Vec<Happened> {
        let mut out = Vec::new();
        self.others.retain_mut(|o| {
            if o.live {
                return true;
            }
            if !o.known && o.until <= now {
                o.known = true;
                if o.missed() {
                    o.people.clear();
                    (o.name, o.guessed) = (None, false);
                }
                out.push(if o.babies > 0 { Happened::TheyConceived } else { Happened::TheyDidNot });
            }
            if o.pregnant() && now >= o.at + o.length {
                o.born = Some(o.at + o.length);
                if o.name.is_some() {
                    o.people.clear();
                }
                out.push(Happened::TheyHad { babies: o.babies });
            }
            !o.missed() || now < o.until + SHOW_MISS
        });
        out
    }
    pub fn load(path: &std::path::Path) -> Self {
        let Ok(text) = std::fs::read_to_string(path) else { return Self::default() };
        serde_json::from_str(&text).unwrap_or_else(|e| {
            tracing::warn!("the pregnancy file is unreadable: {e}");
            // Keep what is there for a look, instead of writing over it.
            let _ = std::fs::rename(path, path.with_extension("broken.json"));
            Self::default()
        })
    }

    pub fn save(&self, path: &std::path::Path) -> anyhow::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
        }
        std::fs::rename(&tmp, path)?;
        Ok(())
    }
}

/// Something that just happened, for the wearer.
#[derive(Debug, Clone, PartialEq)]
pub enum Happened {
    /// A try began the wait.
    Waiting,
    Conceived { babies: u8, eggs: bool },
    NotThisTime,
    LaborBegan,
    WaterBroke,
    Born { babies: u8, eggs: bool },
    Hatched { eggs: u8 },
    /// Someone else, from the wearer.
    TheyConceived,
    TheyDidNot,
    TheyHad { babies: u8 },
}

/// What is going on besides the clock.
#[derive(Debug, Clone, Copy)]
pub struct Now {
    pub ms: i64,
    /// Since the last step.
    pub dt: i64,
    /// VRChat runs, an avatar that shows it is worn, and nothing holds labor back.
    pub labor_ok: bool,
    /// The belly shows and the avatar can move it.
    pub kicks_ok: bool,
    /// The hour of the wearer's day, 0–23.
    pub hour: u8,
}

/// How lively it is in there right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mood {
    #[default]
    Usual,
    Quiet,
    Busy,
    /// Woken up by what the wearer is doing.
    Awake,
}

impl Mood {
    fn pace(self) -> f64 {
        match self {
            Mood::Usual => 1.0,
            Mood::Quiet => 0.1,
            Mood::Busy => 3.5,
            Mood::Awake => 4.0,
        }
    }
}

/// The moving parts that are not worth keeping between runs.
#[derive(Debug, Default)]
pub struct Moves {
    /// `Pregnancy/FetalMovement` now, and when it goes back to 0.
    pub movement: u8,
    until: i64,
    next_contraction: i64,
    /// A birth just now: the belly goes down from this size.
    pub birth: Option<(i64, u8)>,
    pub kicks: u32,
    /// A movement that just began, until the engine takes it.
    pub fresh: Option<u8>,
    /// The movement now comes from a viewer's pat: it shows, and nothing else.
    patted: bool,
    /// Who guessed right at a birth just now, until the engine takes it.
    pub right: Option<Right>,
    mood: Mood,
    mood_until: i64,
    awake_until: i64,
}

impl Moves {
    /// It stays awake for a while.
    pub fn wake(&mut self, now: i64) {
        self.awake_until = now + 10 * MIN;
    }

    pub fn mood(&self, now: i64) -> Mood {
        if now < self.awake_until { Mood::Awake } else { self.mood }
    }

    /// Quiet and busy spells follow each other.
    fn sway(&mut self, now: i64, rng: &mut impl Rng) {
        if now < self.mood_until {
            return;
        }
        let (mood, mins) = match rng.gen_range(0..10) {
            0..=4 => (Mood::Usual, 10..=40),
            5..=7 => (Mood::Quiet, 15..=45),
            _ => (Mood::Busy, 4..=12),
        };
        self.mood = mood;
        self.mood_until = now + rng.gen_range(mins) * MIN;
    }

    /// How much of the belly is left after a birth, 1 → 0. `None` when no birth is under way.
    pub fn deflating(&self, now: i64) -> Option<f64> {
        self.birth.map(|(at, _)| 1.0 - ((now - at) as f64 / BIRTH_MS as f64).clamp(0.0, 1.0))
    }

    /// How strong it feels now, 0..1: a kick at once, a contraction as a slow wave.
    pub fn feel(&self, now: i64) -> f64 {
        match self.movement {
            _ if self.patted => 0.0,
            1 => 0.35,
            2 => 0.7,
            3 => 1.0,
            4 => {
                let t = 1.0 - (self.until - now) as f64 / CONTRACTION_MS as f64;
                (t.clamp(0.0, 1.0) * std::f64::consts::PI).sin()
            }
            _ => 0.0,
        }
    }

    /// The movement now is only a viewer's pat.
    pub fn patted(&self) -> bool {
        self.patted && self.movement != 0
    }

    /// A viewer's pat, answered with a little kick. It is no [`Self::fresh`] movement, so it reaches no
    /// shocker, toy or controller, and it doesn't count as a kick. `false`: something moves already.
    pub fn pat(&mut self, now: i64) -> bool {
        if self.movement != 0 {
            return false;
        }
        (self.movement, self.patted, self.until) = (1, true, now + KICK_MS);
        true
    }

    /// The movement is over once its time is.
    pub fn rest(&mut self, now: i64) {
        if self.movement != 0 && now >= self.until {
            self.movement = 0;
        }
    }

    pub fn still(&mut self) {
        (self.movement, self.fresh) = (0, None);
    }

    pub fn play(&mut self, movement: u8, now: i64) {
        self.patted = false;
        self.movement = movement;
        self.fresh = Some(movement);
        self.until = now + if movement == 4 { CONTRACTION_MS } else { KICK_MS };
        if (1..=3).contains(&movement) {
            self.kicks += 1;
        }
    }
}

impl Slot {
    /// How many babies a pregnancy gets.
    fn roll_babies(plan: &Plan, rng: &mut impl Rng) -> u8 {
        let usual = plan.nums.litter.clamp(1, 8);
        if usual == 1 {
            let [two, three, four] = plan.nums.babies;
            let n = rng.gen_range(0..100);
            return 1 + u8::from(n < two.saturating_add(three).saturating_add(four)) + u8::from(n < three.saturating_add(four)) + u8::from(n < four);
        }
        (i16::from(usual) + rng.gen_range(-1i16..=1)).clamp(1, 8) as u8
    }

    fn labor_week(plan: &Plan, babies: u8, rng: &mut impl Rng) -> Option<f64> {
        match plan.labor {
            LaborStart::Manual => None,
            LaborStart::Due => Some(WEEKS),
            LaborStart::Surprise => {
                let early = match (plan.nums.litter, babies) {
                    (2.., _) | (_, 0 | 1) => 0.0,
                    (_, 2) => 1.0,
                    (_, 3) => 2.5,
                    _ => 4.0,
                };
                // Three dice: 37 to 42, most often near the middle.
                let t: f64 = (0..3).map(|_| rng.gen::<f64>()).sum::<f64>() / 3.0;
                Some(37.0 + 5.0 * t - early)
            }
        }
    }

    /// Begin a pregnancy at `week`. Nothing when there is one.
    pub fn start(&mut self, plan: &Plan, week: f64, babies: Option<u8>, now: i64, rng: &mut impl Rng) -> Option<Happened> {
        if self.now.is_some() {
            return None;
        }
        self.wait = None;
        let babies = babies.map_or_else(|| Self::roll_babies(plan, rng), |b| b.clamp(1, 8));
        let mut p = Pregnancy {
            began: now,
            length: plan.length_ms(),
            paused: None,
            babies,
            eggs: plan.eggs,
            labor_week: Self::labor_week(plan, babies, rng),
            labor: None,
            partner: None,
            guessed: false,
            usual: plan.nums.litter.clamp(1, 8),
            people: Vec::new(),
            times: 0,
            since: 0,
            hit: None,
            diary: Diary::new(babies, rng),
            plays: Plays::default(),
            kin: Kin { takes: rng.gen(), ..Kin::default() },
        };
        if week > 0.0 {
            p.set_week(week.min(WEEKS), now);
        }
        p.diary.write(NoteKind::Event, "It began.", week.clamp(0.0, WEEKS), now);
        self.now = Some(p);
        Some(Happened::Conceived { babies, eggs: plan.eggs })
    }

    /// Someone finished inside, with `people` around. The result is decided now and shown later.
    pub fn try_now(&mut self, plan: &Plan, fertile: u8, mut people: Vec<String>, now: i64, rng: &mut impl Rng) -> Option<Happened> {
        if self.now.is_some() {
            return None;
        }
        let chance = match plan.chance {
            Chance::Always => 100,
            Chance::Never => return None,
            Chance::Cycle | Chance::Hours => plan.nums.chances[usize::from(fertile.min(3))],
        };
        let hit = rng.gen_range(0..100) < chance;
        people.truncate(MAX_PEOPLE);
        if let Some(w) = &mut self.wait {
            w.times = w.times.saturating_add(1);
            // Another try in the same wait can still work, and does not make it longer.
            if hit && w.babies == 0 {
                w.babies = Self::roll_babies(plan, rng);
                if w.tries.len() >= MAX_TRIES {
                    w.tries.pop();
                }
                w.hit = Some(w.tries.len());
            }
            if w.tries.len() < MAX_TRIES {
                w.tries.push(people);
            }
            return None;
        }
        let babies = if hit { Self::roll_babies(plan, rng) } else { 0 };
        self.wait = Some(Wait { since: now, until: now + plan.wait_ms(), babies, times: 1, ml: 0.0, tries: vec![people], hit: hit.then_some(0), kinds: BTreeMap::new() });
        Some(Happened::Waiting)
    }

    /// Someone finished inside while another app decides what comes of it: only who and how much.
    pub fn app_try(&mut self, plan: &Plan, mut people: Vec<String>, ml: f64, now: i64) {
        people.truncate(MAX_PEOPLE);
        let w = self.wait.get_or_insert_with(|| Wait { since: now, until: now + plan.wait_ms(), babies: 0, times: 0, ml: 0.0, tries: Vec::new(), hit: None, kinds: BTreeMap::new() });
        w.times = w.times.saturating_add(1);
        w.ml += ml;
        if w.tries.len() < MAX_TRIES {
            w.tries.push(people);
        }
    }

    /// End the wait: the result now, or none at all (`protected`).
    pub fn reveal(&mut self, plan: &Plan, protected: bool, now: i64, rng: &mut impl Rng) -> Option<Happened> {
        let w = self.wait.take()?;
        if protected {
            return None;
        }
        if w.babies == 0 {
            return Some(Happened::NotThisTime);
        }
        let done = self.start(plan, 0.0, Some(w.babies), now, rng);
        if let Some(p) = &mut self.now {
            // It began with the try, not with finding out.
            p.began = w.since;
            p.times = w.times;
            (p.since, p.hit) = (w.since, w.hit);
            p.kin.other = w.hit.and_then(|i| w.kinds.get(&i).copied());
            p.people = w.hit.and_then(|i| w.tries.into_iter().nth(i)).unwrap_or_default();
            if let Some(n) = p.diary.notes.first_mut() {
                n.at = w.since;
            }
            p.diary.write(NoteKind::Event, "Found out!", p.week(now), now);
        }
        done
    }

    pub fn pause(&mut self, now: i64) {
        if let Some(p) = &mut self.now {
            match p.paused.take() {
                Some(at) => p.began += now - at,
                None => p.paused = Some(now),
            }
        }
    }

    pub fn jump(&mut self, week: f64, now: i64) {
        if let Some(p) = &mut self.now {
            p.set_week(week.clamp(0.0, 42.0), now);
        }
    }

    /// A new length keeps how far along it is; only the time left changes.
    pub fn set_length(&mut self, length: i64, now: i64) {
        if let Some(p) = &mut self.now {
            p.set_length(length, now);
        }
    }

    /// As if it never happened.
    pub fn stop(&mut self) {
        self.now = None;
        self.wait = None;
    }

    pub fn begin_labor(&mut self, plan: &Plan, now: i64, rng: &mut impl Rng) -> Option<Happened> {
        let p = self.now.as_mut()?;
        if p.labor.is_some() {
            return None;
        }
        let water_first = !p.eggs && rng.gen_range(0..100) < plan.nums.water;
        p.labor = Some(Labor { done: 0, length: plan.labor_ms(), water_first });
        let week = p.week(now);
        p.diary.write(NoteKind::Event, if water_first { "The water broke." } else { "Labor started." }, week, now);
        Some(if water_first { Happened::WaterBroke } else { Happened::LaborBegan })
    }

    pub fn give_birth(&mut self, plan: &Plan, moves: &mut Moves, now: i64) -> Option<Happened> {
        let mut p = self.now.take()?;
        let text = match (p.babies, p.eggs) {
            (1, true) => "One egg is laid.".to_owned(),
            (n, true) => format!("{n} eggs are laid."),
            (1, _) => "Born!".into(),
            (n, _) => format!("{n} babies are born!"),
        };
        p.diary.write(NoteKind::Event, &text, p.week(now), now);
        moves.birth = Some((now, (p.stage(now) * 100.0) as u8));
        moves.movement = 0;
        moves.right = p.plays.right(p.babies, p.week(now));
        self.past.push(Past {
            began: p.began,
            born: now,
            babies: p.babies,
            week10: (p.week(now) * 10.0) as u16,
            eggs: p.eggs,
            // Once one is picked, the others have no reason to be here.
            people: if p.partner.is_some() { Vec::new() } else { p.people },
            partner: p.partner,
            kin: p.kin,
            guessed: p.guessed,
            diary: p.diary,
            raised: false,
            names: p.plays.wanted(),
            since: p.since,
            hit: p.hit,
        });
        let extra = self.past.len().saturating_sub(MAX_PAST);
        self.past.drain(..extra);
        if p.eggs {
            self.clutches.push(Clutch { eggs: p.babies, laid: now, hatch: now + i64::from(plan.hatch_h.max(1)) * HOUR, kin: p.kin });
        }
        Some(Happened::Born { babies: p.babies, eggs: p.eggs })
    }

    pub fn hatch(&mut self, now: i64, all: bool) -> Vec<Happened> {
        let (done, warm): (Vec<_>, Vec<_>) = std::mem::take(&mut self.clutches).into_iter().partition(|c| all || c.hatch <= now);
        self.clutches = warm;
        for c in &done {
            if let Some(p) = self.past.iter_mut().find(|p| p.born == c.laid) {
                p.diary.write(NoteKind::Event, "Hatched!", f64::from(p.week10) / 10.0, now);
            }
        }
        done.into_iter().map(|c| Happened::Hatched { eggs: c.eggs }).collect()
    }

    /// `Pregnancy/Labor` now.
    pub fn labor(&self, moves: &Moves) -> u8 {
        if moves.birth.is_some() {
            return BORN;
        }
        self.now.as_ref().and_then(|p| Some(p.labor.as_ref()?.phase(p.eggs))).unwrap_or(0)
    }

    /// Called about twice a second.
    pub fn step(&mut self, plan: &Plan, moves: &mut Moves, n: Now, rng: &mut impl Rng) -> Vec<Happened> {
        let mut out = self.hatch(n.ms, false);
        if moves.birth.is_some_and(|(at, _)| n.ms - at > BIRTH_MS + 2000) {
            moves.birth = None;
        }
        moves.rest(n.ms);
        if self.wait.as_ref().is_some_and(|w| w.until <= n.ms) {
            out.extend(self.reveal(plan, false, n.ms, rng));
        }
        let Some(p) = &mut self.now else { return out };
        if p.paused.is_none() && n.labor_ok {
            let week = p.week(n.ms);
            if let Some(l) = &mut p.labor {
                let before = l.phase(p.eggs);
                l.done += n.dt;
                if l.done >= l.length {
                    out.extend(self.give_birth(plan, moves, n.ms));
                    return out;
                }
                if before == EARLY && l.phase(p.eggs) == WATER {
                    out.push(Happened::WaterBroke);
                    p.diary.write(NoteKind::Event, "The water broke.", week, n.ms);
                }
                if n.kicks_ok && moves.movement == 0 && n.ms >= moves.next_contraction {
                    moves.play(4, n.ms);
                    moves.next_contraction = n.ms + l.gap(p.eggs);
                }
                return out;
            }
            // Due: some minutes later, so never while an avatar loads.
            let due = p.labor_week.is_some_and(|w| p.week(n.ms) >= w);
            if due && rng.gen_bool((n.dt as f64 / (3 * MIN) as f64).clamp(0.0, 1.0)) {
                out.extend(self.begin_labor(plan, n.ms, rng));
                moves.next_contraction = n.ms;
                return out;
            }
        }
        let week = p.week(n.ms);
        if p.paused.is_none() {
            p.diary.moment(week, p.eggs, n.ms, rng);
        }
        moves.sway(n.ms, rng);
        if n.kicks_ok && p.labor.is_none() && moves.movement == 0 && week >= KICKS_FROM {
            p.diary.meet(p.babies, rng);
            // From one every four minutes or so to one a minute; more babies, more kicks.
            let t = ((week - KICKS_FROM) / (WEEKS - KICKS_FROM)).clamp(0.0, 1.0);
            let all = f64::from(p.babies.max(1));
            let every = (240.0 - 180.0 * t) * all / (1.0 + 0.35 * (all - 1.0)) / moves.mood(n.ms).pace();
            let strongest = if week >= BIG_FROM { 3 } else if week >= STRONG_FROM { 2 } else { 1 };
            for i in 0..p.diary.natures.len() {
                let nature = p.diary.natures[i];
                if rng.gen_bool((n.dt as f64 / 1000.0 / every * nature.pace(n.hour)).clamp(0.0, 1.0)) {
                    let strength = nature.strength(strongest, rng);
                    moves.play(strength, n.ms);
                    p.diary.kicked(i, strength, week, n.ms);
                    break;
                }
            }
        }
        out
    }
}

/// Whether a socket's name says vagina.
pub fn vaginal(socket: &str) -> bool {
    let s = socket.to_lowercase();
    ["vag", "pussy", "puss", "womb", "cooch", "kitty", "cunt", "vulva", "cervix", "uterus", "labia", "manko", "まんこ", "膣"].iter().any(|w| s.contains(w))
        // Short ones that are also in the middle of other words.
        || words(socket).iter().any(|w| ["slit", "snatch", "twat", "yoni", "quim"].contains(&w.as_str()))
}

/// Whether a socket's name says ass.
pub fn anal(socket: &str) -> bool {
    let s = socket.to_lowercase();
    ["asshole", "tailhole", "butthole", "アナル", "尻"].iter().any(|w| s.contains(w))
        || words(socket).iter().any(|w| ["anal", "anus", "ass", "arse", "butt", "booty", "bum", "rectum", "backdoor"].contains(&w.as_str()))
}

/// Whether a socket's name says mouth.
pub fn oral(socket: &str) -> bool {
    let s = socket.to_lowercase();
    ["mouth", "throat", "blowjob", "口", "フェラ"].iter().any(|w| s.contains(w))
        || words(socket).iter().any(|w| ["oral", "bj", "maw", "muzzle", "jaw", "tongue"].contains(&w.as_str()))
}

/// Whether a socket's name says feet. Nobody gets pregnant there.
pub fn feet(socket: &str) -> bool {
    let s = socket.to_lowercase();
    ["footjob", "feetjob", "steppies", "足コキ", "足"].iter().any(|w| s.contains(w))
        || words(socket).iter().any(|w| ["foot", "feet", "sole", "soles", "toe", "toes", "arches", "steppy", "footpussy"].contains(&w.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn which_sockets_are_feet() {
        assert!(["Steppies", "Footjob", "Soles", "Feet", "Left Foot", "FootJob L", "Toes", "足コキ"].iter().all(|n| feet(n)));
        assert!(!["Pussy", "Anal", "Football", "Console", "Mouth", "Handjob", "Tiptoeing"].iter().any(|n| feet(n)));
    }

    #[test]
    fn which_sockets_are_a_mouth() {
        assert!(["Blowjob", "Mouth", "Deepthroat", "Oral", "BJ", "Maw Socket"].iter().all(|n| oral(n)));
        assert!(!["Pussy", "Anal", "Handjob", "Titjob", "Floral", "Object"].iter().any(|n| oral(n)));
    }
    use rand::{rngs::StdRng, SeedableRng};

    fn rng() -> StdRng {
        StdRng::seed_from_u64(7)
    }

    /// An hour a week: 40 hours.
    fn plan() -> Plan {
        Plan { length_min: 40 * 60, ..Plan::default() }
    }

    fn at(ms: i64, dt: i64) -> Now {
        Now { ms, dt, labor_ok: true, kicks_ok: true, hour: 12 }
    }

    #[test]
    fn the_clock_pauses_jumps_and_changes_speed() {
        let (mut s, mut r) = (Slot::default(), rng());
        s.start(&plan(), 0.0, Some(1), 0, &mut r);
        assert!(s.start(&plan(), 0.0, Some(1), 0, &mut r).is_none(), "one at a time");
        let week = |s: &Slot, now| s.now.as_ref().unwrap().week(now);
        assert_eq!(week(&s, 10 * HOUR), 10.0);
        s.pause(10 * HOUR);
        assert_eq!(week(&s, 30 * HOUR), 10.0, "it stands still");
        assert_eq!(s.now.as_ref().unwrap().due(), None);
        s.pause(30 * HOUR);
        assert_eq!(week(&s, 31 * HOUR), 11.0);
        s.jump(20.0, 31 * HOUR);
        assert_eq!(week(&s, 31 * HOUR), 20.0);
        s.set_length(40 * DAY, 31 * HOUR);
        assert_eq!(week(&s, 31 * HOUR), 20.0, "only the time left changes");
        assert_eq!(week(&s, 31 * HOUR + DAY), 21.0);
        s.stop();
        assert!(s.now.is_none() && s.past.is_empty());
    }

    #[test]
    fn extra_size_from_babies_and_overdue() {
        let mut p = Slot::default();
        p.start(&plan(), 0.0, Some(1), 0, &mut rng());
        let mut p = p.now.unwrap();
        let e = |p: &Pregnancy, w: f64| (p.extra((w * HOUR as f64) as i64) * 100.0).round();
        assert_eq!([39.0, 40.0, 42.0, 43.0, 46.0, 60.0].map(|w| e(&p, w)), [0.0, 0.0, 26.0, 50.0, 100.0, 100.0]);
        p.babies = 2;
        assert_eq!(e(&p, 20.0), 35.0);
        (p.usual, p.babies) = (4, 6);
        assert_eq!(e(&p, 20.0), 30.0, "only babies over the usual litter");
        p.babies = 3;
        assert_eq!(e(&p, 20.0), 0.0);
    }

    #[test]
    fn a_try_waits_and_the_result_stands() {
        let (mut s, mut r) = (Slot::default(), rng());
        let p = Plan { chance: Chance::Always, ..plan() };
        assert_eq!(s.try_now(&p, 0, Vec::new(), 0, &mut r), Some(Happened::Waiting));
        assert_eq!(s.wait.as_ref().unwrap().until, 2 * HOUR, "a twentieth of 40 hours");
        assert!(s.step(&p, &mut Moves::default(), at(HOUR, 500), &mut r).is_empty());
        let out = s.step(&p, &mut Moves::default(), at(2 * HOUR, 500), &mut r);
        assert!(matches!(out[..], [Happened::Conceived { .. }]));
        assert_eq!(s.now.as_ref().unwrap().week(2 * HOUR), 2.0, "it began with the try");
        assert!(s.try_now(&p, 3, Vec::new(), 3 * HOUR, &mut r).is_none(), "already pregnant");

        let mut s = Slot::default();
        assert!(s.try_now(&Plan { chance: Chance::Never, ..plan() }, 3, Vec::new(), 0, &mut r).is_none());
        s.try_now(&p, 3, Vec::new(), 0, &mut r);
        assert!(s.reveal(&p, true, 1, &mut r).is_none() && s.now.is_none() && s.wait.is_none(), "protected");
    }

    #[test]
    fn chances_follow_the_cycle() {
        let mut r = rng();
        let mut hits = |level: u8| {
            (0..4000)
                .filter(|_| {
                    let mut s = Slot::default();
                    s.try_now(&plan(), level, Vec::new(), 0, &mut r);
                    s.wait.unwrap().babies > 0
                })
                .count() as f64
                / 40.0
        };
        for (level, want) in Nums::default().chances.iter().enumerate() {
            let got = hits(level as u8);
            assert!((got - f64::from(*want)).abs() < 3.0, "level {level}: {got}");
        }
    }

    /// Runs until something ends the pregnancy, and collects what happened and the labor values seen.
    fn deliver(p: &Plan, babies: u8) -> (Slot, Vec<Happened>, Vec<u8>, Moves) {
        let (mut s, mut m, mut r) = (Slot::default(), Moves::default(), rng());
        s.start(p, 40.0, Some(babies), 0, &mut r);
        s.now.as_mut().unwrap().labor_week = Some(40.0);
        let (mut seen, mut phases, mut now) = (Vec::new(), Vec::new(), 0);
        while s.now.is_some() && now < 3 * HOUR {
            now += 500;
            seen.extend(s.step(p, &mut m, at(now, 500), &mut r));
            let l = s.labor(&m);
            if phases.last() != Some(&l) {
                phases.push(l);
            }
        }
        (s, seen, phases, m)
    }

    #[test]
    fn labor_runs_its_course() {
        let (s, seen, phases, mut m) = deliver(&plan(), 2);
        assert_eq!(phases, [0, EARLY, WATER, PUSHING, BORN]);
        assert_eq!(seen, [Happened::LaborBegan, Happened::WaterBroke, Happened::Born { babies: 2, eggs: false }]);
        assert_eq!((s.past.len(), s.past[0].babies), (1, 2));
        let born = s.past[0].born;
        assert_eq!(m.deflating(born), Some(1.0));
        assert_eq!(m.deflating(born + BIRTH_MS), Some(0.0));
        Slot::default().step(&plan(), &mut m, at(born + BIRTH_MS + 3000, 500), &mut rng());
        assert!(m.birth.is_none());
    }

    #[test]
    fn eggs_are_laid_then_hatch() {
        let p = Plan { eggs: true, hatch_h: 1, ..plan() };
        let (mut s, seen, phases, mut m) = deliver(&p, 3);
        assert_eq!(phases, [0, EARLY, PUSHING, BORN], "no water breaks");
        assert_eq!(seen.last(), Some(&Happened::Born { babies: 3, eggs: true }));
        let laid = s.clutches[0].laid;
        assert!(s.step(&p, &mut m, at(laid + HOUR - 1, 500), &mut rng()).is_empty());
        assert_eq!(s.step(&p, &mut m, at(laid + HOUR, 500), &mut rng()), [Happened::Hatched { eggs: 3 }]);
        assert!(s.clutches.is_empty());
    }

    #[test]
    fn labor_waits_when_held_back() {
        let (mut s, mut m, mut r) = (Slot::default(), Moves::default(), rng());
        s.start(&plan(), 40.0, Some(1), 0, &mut r);
        s.now.as_mut().unwrap().labor_week = Some(40.0);
        for i in 0..20_000 {
            let out = s.step(&plan(), &mut m, Now { labor_ok: false, ..at(i * 500, 500) }, &mut r);
            assert!(out.is_empty());
        }
        s.begin_labor(&plan(), 0, &mut r);
        s.step(&plan(), &mut m, Now { labor_ok: false, ..at(HOUR, HOUR) }, &mut r);
        assert_eq!(s.now.as_ref().unwrap().labor.as_ref().unwrap().done, 0);
    }

    #[test]
    fn kicks_grow_with_the_weeks() {
        let mut r = rng();
        let mut strongest = |week: f64| {
            let (mut s, mut m, mut top) = (Slot::default(), Moves::default(), 0);
            s.start(&Plan { labor: LaborStart::Manual, length_min: 280 * 24 * 60, ..plan() }, week, Some(1), 0, &mut r);
            for i in 1..40_000 {
                s.step(&plan(), &mut m, at(i * 500, 500), &mut r);
                top = top.max(m.movement);
            }
            (top, m.kicks)
        };
        assert_eq!(strongest(10.0), (0, 0));
        assert_eq!(strongest(17.0).0, 1);
        assert_eq!(strongest(26.0).0, 2);
        let (top, kicks) = strongest(36.0);
        assert_eq!(top, 3);
        assert!((80..900).contains(&kicks), "{kicks} in 5.5 hours");
    }

    #[test]
    fn it_stays_awake_for_a_while() {
        let mut m = Moves::default();
        m.wake(0);
        assert_eq!((m.mood(9 * MIN), m.mood(11 * MIN)), (Mood::Awake, Mood::Usual));
        // Over a day, it is quiet for a while and busy for a while.
        let (mut r, mut seen) = (rng(), BTreeSet::new());
        for i in 0..24 * 60 {
            m.sway((20 + i) * MIN, &mut r);
            seen.insert(m.mood((20 + i) * MIN) as u8);
        }
        assert_eq!(seen.len(), 3);
    }

    #[test]
    fn fertile_hours_may_go_past_midnight() {
        let p = |a: u16, b: u16| Plan { fertile_from: a * 60, fertile_to: b * 60, ..plan() };
        assert!(p(20, 23).fertile_at(20 * 60) && !p(20, 23).fertile_at(23 * 60) && !p(20, 23).fertile_at(0));
        assert!(p(22, 3).fertile_at(23 * 60) && p(22, 3).fertile_at(60) && !p(22, 3).fertile_at(12 * 60));
    }

    #[test]
    fn who_was_there_is_told_only_after_the_wait() {
        let who = |n: &[&str]| n.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let (mut s, mut r) = (Slot::default(), rng());
        let sure = Plan { chance: Chance::Always, ..plan() };
        // One that didn't work, then one that did.
        s.wait = Some(Wait { since: 0, until: HOUR, babies: 0, times: 1, ml: 0.0, tries: vec![who(&["Ash"])], hit: None, kinds: BTreeMap::new() });
        s.try_now(&sure, 0, who(&["Luna", "Mo"]), 5, &mut r);
        s.try_now(&sure, 0, who(&["Zed"]), 6, &mut r);
        assert_eq!(s.wait.as_ref().unwrap().hit, Some(1));
        s.reveal(&sure, false, HOUR, &mut r);
        let p = s.now.as_ref().unwrap();
        assert_eq!((p.people.clone(), p.times), (who(&["Luna", "Mo"]), 3));
        // Kept with the birth while nobody is picked, and gone once someone is.
        s.give_birth(&sure, &mut Moves::default(), 2 * HOUR);
        assert_eq!(s.past[0].people.len(), 2);
        let mut b = Book::default();
        assert_eq!(b.guess(&who(&["Luna"])).as_deref(), Some("Luna"));
        assert_eq!(b.guess(&s.past[0].people), None);
        s.past[0].partner = Some("Mo".into());
        b.slots.insert(String::new(), s.clone());
        assert_eq!(b.guess(&who(&["Luna", "Mo"])).as_deref(), Some("Mo"), "they had one before");
        b.slots.get_mut("").unwrap().past[0].guessed = true;
        assert_eq!(b.guess(&who(&["Luna", "Mo"])), None, "a guess is no proof");
        s.start(&sure, 0.0, Some(1), 0, &mut r);
        let p = s.now.as_mut().unwrap();
        (p.people, p.partner, p.guessed) = (who(&["Luna", "Mo"]), Some("Luna".into()), true);
        s.give_birth(&sure, &mut Moves::default(), 1);
        assert!(s.past[1].people.is_empty() && s.past[1].guessed);
        // Nothing of a try that didn't work stays.
        s.wait = Some(Wait { since: 0, until: 1, babies: 0, times: 1, ml: 0.0, tries: vec![who(&["Ash"])], hit: None, kinds: BTreeMap::new() });
        assert_eq!(s.reveal(&sure, false, 2, &mut r), Some(Happened::NotThisTime));
        assert!(!serde_json::to_string(&s).unwrap().contains("Ash"));
    }

    #[test]
    fn someone_else_carries_one() {
        let who = |n: &str| vec![n.to_owned()];
        let sires = |sire| Plan { nums: Nums { sire, ..Nums::default() }, ..plan() };
        let (mut b, mut r) = (Book::default(), rng());
        let sure = sires(100);
        b.sire(&sure, None, who("Luna"), 0, &mut r);
        b.sire(&sure, None, who("Luna"), MIN, &mut r);
        b.sire(&sires(0), None, who("Mo"), MIN, &mut r);
        assert_eq!(b.others.iter().map(|o| o.times).collect::<Vec<_>>(), [2, 1]);
        assert_eq!((b.others[1].name.as_deref(), b.others[1].guessed), (Some("Mo"), true), "suggested during the wait");
        assert!(b.step_others(HOUR).is_empty() && !b.others[0].pregnant());
        assert_eq!(b.step_others(3 * HOUR), [Happened::TheyConceived, Happened::TheyDidNot]);
        assert!(b.others[1].missed() && !serde_json::to_string(&b.others).unwrap().contains("Mo"), "listed, but without its names");
        assert!(b.people().is_empty());
        assert!(b.step_others(4 * HOUR).is_empty() && b.others.len() == 2, "told once");
        let mut later = b.clone();
        later.step_others(30 * HOUR);
        assert_eq!(later.others.len(), 1, "gone after a day");
        // Who the wearer picked during a wait stays, and the same one again counts there.
        let mut c = Book::default();
        c.sire(&sires(0), None, vec!["Luna".into(), "Mo".into()], 0, &mut r);
        assert_eq!(c.others[0].name, None);
        (c.others[0].name, c.others[0].asked) = (Some("Mo".into()), true);
        c.others[0].people.clear();
        c.sire(&sure, None, vec!["Ash".into(), "Mo".into()], MIN, &mut r);
        assert_eq!((c.others.len(), c.others[0].times, c.others[0].name.as_deref()), (1, 2, Some("Mo")));
        assert!(c.others[0].people.is_empty());
        c.sire(&sure, None, who("Ash"), MIN, &mut r);
        assert_eq!(c.others.len(), 2);
        b.others.truncate(1);
        assert_eq!(b.others[0].week(20 * HOUR), 20.0);
        (b.others[0].name, b.others[0].guessed) = (Some("Luna".into()), true);
        assert_eq!(b.guess(&who("Luna")).as_deref(), Some("Luna"));
        assert_eq!(b.guess(&["Luna".to_owned(), "Mo".into()]), None, "a guess is no proof");
        assert!(matches!(b.step_others(41 * HOUR)[..], [Happened::TheyHad { .. }]));
        assert!(b.others[0].people.is_empty(), "the list goes with the birth");
        assert_eq!(b.others[0].born, Some(40 * HOUR));
        assert!(b.step_others(42 * HOUR).is_empty());
    }

    #[test]
    fn achievements_come_once() {
        let (mut b, mut r) = (Book::default(), rng());
        assert!(crate::diary::award(&mut b, &Default::default(), 1).is_empty());
        let s = b.slots.entry(String::new()).or_default();
        s.start(&Plan { eggs: true, ..plan() }, 41.0, Some(6), 0, &mut r);
        s.give_birth(&plan(), &mut Moves::default(), 5);
        assert_eq!(crate::diary::award(&mut b, &Default::default(), 6), ["begun", "clutch"]);
        assert!(crate::diary::award(&mut b, &Default::default(), 7).is_empty());
        b.slots.get_mut("").unwrap().hatch(8, true);
        assert_eq!(crate::diary::award(&mut b, &Default::default(), 9), ["hatched"]);
        assert_eq!(b.awards["begun"], 6);
    }

    #[test]
    fn scans_fit_the_week() {
        let (mut s, mut r) = (Slot::default(), rng());
        s.start(&plan(), 0.0, Some(2), 0, &mut r);
        let p = s.now.as_mut().unwrap();
        let mut d = std::mem::take(&mut p.diary);
        assert_eq!(d.scan(p, 5 * HOUR), None);
        let a = d.scan(p, 9 * HOUR).unwrap();
        let b = d.scan(p, 30 * HOUR).unwrap();
        assert_eq!(a.babies.len(), 2);
        for i in 0..2 {
            assert!((150..=180).contains(&a.babies[i].bpm) && a.babies[i].bpm > b.babies[i].bpm);
            assert!(a.babies[i].mm < 40.0 && (350.0..450.0).contains(&b.babies[i].mm));
        }
        assert_eq!(d.scans.len(), 2);
    }

    #[test]
    fn surprise_labor_is_near_week_40() {
        let mut r = rng();
        let weeks: Vec<f64> = (0..500).filter_map(|_| Slot::labor_week(&plan(), 1, &mut r)).collect();
        assert!(weeks.iter().all(|w| (37.0..=42.0).contains(w)));
        let mean = weeks.iter().sum::<f64>() / 500.0;
        assert!((39.0..40.0).contains(&mean), "{mean}");
        assert_eq!(Slot::labor_week(&Plan { labor: LaborStart::Manual, ..plan() }, 1, &mut r), None);
    }

    #[test]
    fn the_book_survives_and_a_broken_one_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pregnancy.json");
        assert_eq!(Book::load(&path), Book::default());
        let mut b = Book::default();
        b.slots.entry(String::new()).or_default().start(&plan(), 12.0, Some(2), 5, &mut rng());
        b.follow.hide = Some(true);
        b.save(&path).unwrap();
        assert_eq!(Book::load(&path), b);
        std::fs::write(&path, "{").unwrap();
        assert_eq!(Book::load(&path), Book::default());
        assert!(dir.path().join("pregnancy.broken.json").exists());
    }

    #[test]
    fn socket_names() {
        assert!(vaginal("Vagina") && vaginal("Wet Pussy") && !vaginal("Anal") && !vaginal("Mouth"));
        for n in ["Vulva", "Front Slit", "slit2", "VULVA_1", "SnatchHole", "Cervix", "おまんこ"] {
            assert!(vaginal(n) && !anal(n), "{n}");
        }
        for n in ["Anal", "Ass", "TightAss", "Butt Hole", "Anus", "asshole", "Tailhole"] {
            assert!(anal(n) && !vaginal(n), "{n}");
        }
        for n in ["Vaginal Canal", "Glass", "Bass", "Mouth", "Button", "Sash", "Slither", "Handjob"] {
            assert!(!anal(n), "{n}");
        }
        assert!(!vaginal("Slither") && !vaginal("Handjob"));
    }
}
