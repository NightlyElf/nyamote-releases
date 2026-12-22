//! A pregnancy on a clock, for avatars with the VRChat Pregnancy System: how far along it is, when the
//! baby kicks, how labor goes, whether a try worked. Pure logic on millisecond timestamps, with no OSC:
//! `engine/preg.rs` reads the avatar and writes to it.
//!
//! A pregnancy is stored as the moment it began, never as a size, so it is right after any time away.

use std::collections::{BTreeMap, BTreeSet};

use rand::Rng;
use serde::{Deserialize, Serialize};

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
    /// A try on an SPS socket can start a pregnancy.
    pub sps: bool,
    /// Any socket counts, not only vaginal ones.
    pub any_socket: bool,
    /// How deep (percent) and how long (seconds) counts.
    pub depth: u8,
    pub hold_s: u16,
    /// Minutes until a try's result shows; 0: a twentieth of the pregnancy's length.
    pub wait_min: u32,
    /// The usual number of babies. 1: mostly one, sometimes twins or more.
    pub litter: u8,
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
            depth: 30,
            hold_s: 20,
            wait_min: 0,
            litter: 1,
            eggs: false,
            hatch_h: 72,
            labor: LaborStart::Surprise,
            labor_min: 20,
            grow_extra: true,
            hide_public: true,
            follow: true,
            feel: 0,
            show_partner: false,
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

    fn labor_ms(&self) -> i64 {
        i64::from(self.labor_min.clamp(1, 24 * 60)) * MIN
    }
}

/// What decides whether a try works.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Chance {
    /// The wearer's Nyamote cycle: 2, 12, 30 or 60 percent by how fertile they are.
    #[default]
    Cycle,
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

/// The chance in percent for each fertile level.
pub const CHANCES: [u8; 4] = [2, 12, 30, 60];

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
    /// The litter size this body is used to, when it began.
    #[serde(default = "one")]
    pub usual: u8,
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
    fn phase(&self, eggs: bool) -> u8 {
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
}

/// Eggs keeping warm.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Clutch {
    pub eggs: u8,
    pub laid: i64,
    pub hatch: i64,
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
}

impl Book {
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
}

impl Moves {
    /// How much of the belly is left after a birth, 1 → 0. `None` when no birth is under way.
    pub fn deflating(&self, now: i64) -> Option<f64> {
        self.birth.map(|(at, _)| 1.0 - ((now - at) as f64 / BIRTH_MS as f64).clamp(0.0, 1.0))
    }

    /// How strong it feels now, 0..1: a kick at once, a contraction as a slow wave.
    pub fn feel(&self, now: i64) -> f64 {
        match self.movement {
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

    pub fn play(&mut self, movement: u8, now: i64) {
        self.movement = movement;
        self.until = now + if movement == 4 { CONTRACTION_MS } else { KICK_MS };
        if (1..=3).contains(&movement) {
            self.kicks += 1;
        }
    }
}

impl Slot {
    /// How many babies a pregnancy gets.
    fn roll_babies(plan: &Plan, rng: &mut impl Rng) -> u8 {
        let usual = plan.litter.clamp(1, 8);
        if usual == 1 {
            return match rng.gen_range(0..100) {
                0..=83 => 1,
                84..=95 => 2,
                96..=98 => 3,
                _ => 4,
            };
        }
        (i16::from(usual) + rng.gen_range(-1i16..=1)).clamp(1, 8) as u8
    }

    fn labor_week(plan: &Plan, babies: u8, rng: &mut impl Rng) -> Option<f64> {
        match plan.labor {
            LaborStart::Manual => None,
            LaborStart::Due => Some(WEEKS),
            LaborStart::Surprise => {
                let early = match (plan.litter, babies) {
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
            usual: plan.litter.clamp(1, 8),
        };
        if week > 0.0 {
            p.set_week(week.min(WEEKS), now);
        }
        self.now = Some(p);
        Some(Happened::Conceived { babies, eggs: plan.eggs })
    }

    /// Someone finished deep enough for long enough. The result is decided now and shown later.
    pub fn try_now(&mut self, plan: &Plan, fertile: u8, now: i64, rng: &mut impl Rng) -> Option<Happened> {
        if self.now.is_some() {
            return None;
        }
        let chance = match plan.chance {
            Chance::Always => 100,
            Chance::Never => return None,
            Chance::Cycle => CHANCES[usize::from(fertile.min(3))],
        };
        let hit = rng.gen_range(0..100) < chance;
        if let Some(w) = &mut self.wait {
            // Another try in the same wait can still work, and does not make it longer.
            if hit && w.babies == 0 {
                w.babies = Self::roll_babies(plan, rng);
            }
            return None;
        }
        let babies = if hit { Self::roll_babies(plan, rng) } else { 0 };
        self.wait = Some(Wait { since: now, until: now + plan.wait_ms(), babies });
        Some(Happened::Waiting)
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

    pub fn begin_labor(&mut self, plan: &Plan, rng: &mut impl Rng) -> Option<Happened> {
        let p = self.now.as_mut()?;
        if p.labor.is_some() {
            return None;
        }
        let water_first = !p.eggs && rng.gen_range(0..100) < 15;
        p.labor = Some(Labor { done: 0, length: plan.labor_ms(), water_first });
        Some(if water_first { Happened::WaterBroke } else { Happened::LaborBegan })
    }

    pub fn give_birth(&mut self, plan: &Plan, moves: &mut Moves, now: i64) -> Option<Happened> {
        let p = self.now.take()?;
        moves.birth = Some((now, (p.stage(now) * 100.0) as u8));
        moves.movement = 0;
        self.past.push(Past {
            began: p.began,
            born: now,
            babies: p.babies,
            week10: (p.week(now) * 10.0) as u16,
            eggs: p.eggs,
            partner: p.partner,
        });
        let extra = self.past.len().saturating_sub(MAX_PAST);
        self.past.drain(..extra);
        if p.eggs {
            self.clutches.push(Clutch { eggs: p.babies, laid: now, hatch: now + i64::from(plan.hatch_h.max(1)) * HOUR });
        }
        Some(Happened::Born { babies: p.babies, eggs: p.eggs })
    }

    pub fn hatch(&mut self, now: i64, all: bool) -> Vec<Happened> {
        let (done, warm): (Vec<_>, Vec<_>) = std::mem::take(&mut self.clutches).into_iter().partition(|c| all || c.hatch <= now);
        self.clutches = warm;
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
        if moves.movement != 0 && n.ms >= moves.until {
            moves.movement = 0;
        }
        if self.wait.as_ref().is_some_and(|w| w.until <= n.ms) {
            out.extend(self.reveal(plan, false, n.ms, rng));
        }
        let Some(p) = &mut self.now else { return out };
        if p.paused.is_none() && n.labor_ok {
            if let Some(l) = &mut p.labor {
                let before = l.phase(p.eggs);
                l.done += n.dt;
                if l.done >= l.length {
                    out.extend(self.give_birth(plan, moves, n.ms));
                    return out;
                }
                if before == EARLY && l.phase(p.eggs) == WATER {
                    out.push(Happened::WaterBroke);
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
                out.extend(self.begin_labor(plan, rng));
                moves.next_contraction = n.ms;
                return out;
            }
        }
        let week = p.week(n.ms);
        if n.kicks_ok && p.labor.is_none() && moves.movement == 0 && week >= KICKS_FROM {
            // From one every four minutes or so to one a minute; more babies, more kicks.
            let t = ((week - KICKS_FROM) / (WEEKS - KICKS_FROM)).clamp(0.0, 1.0);
            let every = (240.0 - 180.0 * t) / (1.0 + 0.35 * f64::from(p.babies.saturating_sub(1)));
            if rng.gen_bool((n.dt as f64 / 1000.0 / every).clamp(0.0, 1.0)) {
                let strongest = if week >= BIG_FROM { 3 } else if week >= STRONG_FROM { 2 } else { 1 };
                moves.play(rng.gen_range(1..=strongest), n.ms);
            }
        }
        out
    }
}

/// Watches the deepest SPS socket and says when a try counts: long enough past the depth, once per
/// session. A session ends after two quiet minutes.
#[derive(Debug, Default)]
pub struct Tries {
    held: i64,
    counted: bool,
    last_in: i64,
}

const SESSION_GAP: i64 = 2 * MIN;

impl Tries {
    pub fn step(&mut self, depth: f32, plan: &Plan, now: i64, dt: i64) -> bool {
        if depth * 100.0 < f32::from(plan.depth.clamp(5, 100)) {
            if now - self.last_in > SESSION_GAP {
                (self.held, self.counted) = (0, false);
            }
            return false;
        }
        self.last_in = now;
        self.held += dt;
        if self.counted || self.held < i64::from(plan.hold_s.max(1)) * 1000 {
            return false;
        }
        self.counted = true;
        true
    }
}

/// Whether a socket's name says vagina.
pub fn vaginal(socket: &str) -> bool {
    let s = socket.to_ascii_lowercase();
    ["vag", "pussy", "puss", "womb", "coochie", "kitty", "cunt"].iter().any(|w| s.contains(w))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::{rngs::StdRng, SeedableRng};

    fn rng() -> StdRng {
        StdRng::seed_from_u64(7)
    }

    /// An hour a week: 40 hours.
    fn plan() -> Plan {
        Plan { length_min: 40 * 60, ..Plan::default() }
    }

    fn at(ms: i64, dt: i64) -> Now {
        Now { ms, dt, labor_ok: true, kicks_ok: true }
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
        assert_eq!(s.try_now(&p, 0, 0, &mut r), Some(Happened::Waiting));
        assert_eq!(s.wait.as_ref().unwrap().until, 2 * HOUR, "a twentieth of 40 hours");
        assert!(s.step(&p, &mut Moves::default(), at(HOUR, 500), &mut r).is_empty());
        let out = s.step(&p, &mut Moves::default(), at(2 * HOUR, 500), &mut r);
        assert!(matches!(out[..], [Happened::Conceived { .. }]));
        assert_eq!(s.now.as_ref().unwrap().week(2 * HOUR), 2.0, "it began with the try");
        assert!(s.try_now(&p, 3, 3 * HOUR, &mut r).is_none(), "already pregnant");

        let mut s = Slot::default();
        assert!(s.try_now(&Plan { chance: Chance::Never, ..plan() }, 3, 0, &mut r).is_none());
        s.try_now(&p, 3, 0, &mut r);
        assert!(s.reveal(&p, true, 1, &mut r).is_none() && s.now.is_none() && s.wait.is_none(), "protected");
    }

    #[test]
    fn chances_follow_the_cycle() {
        let mut r = rng();
        let mut hits = |level: u8| {
            (0..4000)
                .filter(|_| {
                    let mut s = Slot::default();
                    s.try_now(&plan(), level, 0, &mut r);
                    s.wait.unwrap().babies > 0
                })
                .count() as f64
                / 40.0
        };
        for (level, want) in CHANCES.iter().enumerate() {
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
        s.begin_labor(&plan(), &mut r);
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
        assert!((150..500).contains(&kicks), "{kicks} in 5.5 hours");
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
    fn tries_count_once_a_session() {
        let (mut t, p) = (Tries::default(), plan());
        let mut n = 0;
        let mut now = 0;
        let mut run = |t: &mut Tries, depth: f32, secs: i64| {
            for _ in 0..secs * 2 {
                now += 500;
                n += usize::from(t.step(depth, &p, now, 500));
            }
            n
        };
        assert_eq!(run(&mut t, 0.2, 60), 0, "not deep enough");
        assert_eq!(run(&mut t, 0.8, 10), 0, "not long enough");
        assert_eq!(run(&mut t, 0.0, 10), 0);
        assert_eq!(run(&mut t, 0.8, 11), 1, "pulling out for a moment is the same session");
        assert_eq!(run(&mut t, 0.8, 300), 1);
        assert_eq!(run(&mut t, 0.0, 130), 1);
        assert_eq!(run(&mut t, 0.8, 21), 2, "a new session");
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
    }
}
