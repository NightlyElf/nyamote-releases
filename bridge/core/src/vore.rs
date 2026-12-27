//! Vore: who is inside the wearer, how far along they are, how big that makes the wearer, and what is
//! kept of it. Only the arithmetic and the file; the engine moves the avatar. The file stays on this PC.

use std::collections::{BTreeMap, VecDeque};

use nyamote_protocol::bridge::{VoreKind, VoreStage, MAX_VORE};
use nyamote_protocol::prefabs::{is_sps, words, PHYSBONE_SUFFIXES};
use nyamote_protocol::value::ParamKind;
use crate::diary::Step;
use serde::{Deserialize, Serialize};

/// The longest name, in characters.
pub const NAME_CHARS: usize = 32;
const MAX_PAST: usize = 100;
/// One struggle.
pub const STRUGGLE_MS: i64 = 1500;

/// What the wearer set. Off until they turn it on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VoreSettings {
    pub enabled: bool,
    pub oral: Way,
    pub cock: Way,
    pub breast: Way,
    pub anal: Way,
    /// Seconds to go down, 3–600.
    pub swallow_s: u16,
    /// Whoever is held long enough gets digested. Off: they stay until the wearer lets them out.
    pub digest: bool,
    /// Minutes held before that starts, 0–1440.
    pub hold_min: u16,
    /// Minutes it takes, 1–1440.
    pub digest_min: u16,
    /// As many people as make the wearer as big as it gets, 1–20.
    pub full_at: u8,
    /// They struggle by themselves now and then.
    pub struggle: bool,
    /// Viewers may make them struggle.
    pub viewers_struggle: bool,
    /// Viewers may ask to be eaten; the wearer answers each time.
    pub viewers_ask: bool,
    /// A yes to them opens a seat in the wearer's own vore system, and closes it again.
    pub open_seat: bool,
    /// Struggles are felt on the haptic vest.
    pub vest: bool,
    /// Write `chat_text` in the VRChat chatbox while someone is inside.
    pub chatbox: bool,
    /// May hold {inside}, {time}, {stage} and {total}.
    pub chat_text: String,
    pub eaten: EatenSettings,
}

/// The wearer getting eaten.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EatenSettings {
    pub on: bool,
    /// The sensor on the wearer's avatar; empty: found by name.
    pub sensor: String,
    /// Panels with the card show it, never who.
    pub show: bool,
    /// What Avatar Comms says about digestion goes on to PreyThing.
    pub prey_thing: bool,
    /// The chatbox line while the wearer is inside someone. May hold {time} and {stage}.
    pub chat_text: String,
}

impl Default for EatenSettings {
    fn default() -> Self {
        Self { on: true, sensor: String::new(), show: true, prey_thing: false, chat_text: "♡ Inside someone for {time}".into() }
    }
}

impl Default for VoreSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            oral: Way { on: true, ..Way::default() },
            cock: Way::default(),
            breast: Way::default(),
            anal: Way::default(),
            swallow_s: 20,
            digest: false,
            hold_min: 5,
            digest_min: 10,
            full_at: 3,
            struggle: true,
            viewers_struggle: true,
            viewers_ask: true,
            open_seat: false,
            vest: false,
            chatbox: false,
            chat_text: "♡ {inside} inside for {time}".into(),
            eaten: EatenSettings::default(),
        }
    }
}

/// One way to eat someone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Way {
    pub on: bool,
    /// Before 0.23 the size slider was picked here; now it is in [`crate::species::Body`], per avatar.
    pub slider: String,
    /// How far that slider goes, in percent, 10–100.
    pub max: u8,
    /// A sensor or toggle on the avatar that eats someone when it goes on; empty: none.
    pub sensor: String,
    /// Everyone is let out when `sensor` goes off: for another system's toggle that stays on meanwhile.
    pub follow: bool,
    /// A parameter that tells another system on the avatar: a bool is on while someone is inside, an int is how
    /// many, a float how full. Empty: none.
    pub tell: String,
    /// Eat whoever is all the way on the wearer's plug for a few seconds (cock vore only).
    pub sps: bool,
}

impl Default for Way {
    fn default() -> Self {
        Self { on: false, slider: String::new(), max: 100, sensor: String::new(), follow: false, tell: String::new(), sps: false }
    }
}

impl VoreSettings {
    pub fn way(&self, kind: VoreKind) -> &Way {
        match kind {
            VoreKind::Oral => &self.oral,
            VoreKind::Cock => &self.cock,
            VoreKind::Breast => &self.breast,
            VoreKind::Anal => &self.anal,
        }
    }

    pub fn on(&self, kind: VoreKind) -> bool {
        self.enabled && self.way(kind).on
    }

    fn swallow_ms(&self) -> i64 {
        i64::from(self.swallow_s.clamp(3, 600)) * 1000
    }

    fn digest_ms(&self) -> i64 {
        i64::from(self.digest_min.clamp(1, 1440)) * 60_000
    }
}

/// Our own parameters, for any avatar that wants to talk to us: `Nyamote/Vore/<Oral|Cock|Breast|Anal>/<what>`.
/// To us: `In` and `Out` (someone goes in, the last one gets out), `Struggle`. From us: `Size` (0 to 1) and
/// `Count`. They work without picking them.
pub fn own(kind: VoreKind, what: &str) -> String {
    let kind = match kind {
        VoreKind::Oral => "Oral",
        VoreKind::Cock => "Cock",
        VoreKind::Breast => "Breast",
        VoreKind::Anal => "Anal",
    };
    format!("Nyamote/Vore/{kind}/{what}")
}

/// Ours for the one who is eaten: on while they are inside someone.
pub fn own_eaten() -> String {
    "Nyamote/Vore/Eaten".into()
}

/// Someone inside.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Prey {
    pub id: u32,
    /// Empty: not known.
    #[serde(default)]
    pub name: String,
    pub kind: VoreKind,
    /// Unix ms.
    pub at: i64,
    /// When digestion began.
    #[serde(default)]
    pub digest: Option<i64>,
    #[serde(default)]
    pub struggles: u32,
    /// The viewer who asked, as the server made them up.
    #[serde(default)]
    pub who: Option<String>,
}

fn part(from: i64, len: i64, now: i64) -> f64 {
    ((now - from) as f64 / len.max(1) as f64).clamp(0.0, 1.0)
}

impl Prey {
    /// The stage, and how far it is, 0 to 1.
    pub fn stage(&self, s: &VoreSettings, now: i64) -> (VoreStage, f64) {
        if let Some(d) = self.digest.filter(|_| s.digest) {
            return (VoreStage::Digest, part(d, s.digest_ms(), now));
        }
        match part(self.at, s.swallow_ms(), now) {
            p if p < 1.0 => (VoreStage::Swallow, p),
            _ => (VoreStage::Held, 0.0),
        }
    }

    /// How much room they take, 0 to 1.
    fn weight(&self, s: &VoreSettings, now: i64) -> f64 {
        let ease = |p: f64| p * p * (3.0 - 2.0 * p);
        match self.stage(s, now) {
            (VoreStage::Swallow, p) => ease(p),
            (VoreStage::Held, _) => 1.0,
            (VoreStage::Digest, p) => 1.0 - ease(p),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum End {
    Out,
    Digested,
}

/// Someone who was inside.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Past {
    #[serde(default)]
    pub name: String,
    pub kind: VoreKind,
    pub at: i64,
    pub until: i64,
    pub end: End,
    #[serde(default)]
    pub struggles: u32,
}

/// The wearer inside someone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Trip {
    /// Who has them. Empty: not known.
    #[serde(default)]
    pub name: String,
    /// Where they are. Avatar Comms tells, or the wearer says.
    #[serde(default)]
    pub kind: Option<VoreKind>,
    pub at: i64,
    /// How far they are digested, 0–100.
    #[serde(default)]
    pub digest: u8,
    /// Felt by the avatar, so it ends when that does.
    #[serde(default)]
    pub sensor: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PastTrip {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub kind: Option<VoreKind>,
    pub at: i64,
    pub until: i64,
    pub end: End,
}

/// All that ever were, of one kind.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sum {
    pub eaten: u32,
    pub out: u32,
    pub digested: u32,
    pub struggles: u32,
    pub longest_ms: i64,
}

/// Everything kept.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Book {
    pub inside: Vec<Prey>,
    /// The newest last.
    pub past: VecDeque<Past>,
    pub sums: BTreeMap<VoreKind, Sum>,
    /// The most inside at once.
    pub most: u32,
    /// How many times the wearer still comes more, after digesting someone in their balls.
    pub boost: u32,
    /// The wearer is inside someone now.
    pub me: Option<Trip>,
    pub me_past: VecDeque<PastTrip>,
    pub me_sum: Sum,
    /// How often the wearer was digested, by where.
    pub me_digested: BTreeMap<VoreKind, u32>,
    /// Got, by id, and when.
    pub awards: BTreeMap<String, i64>,
    /// The avatars' sliders that are moved now, and where the wearer had them: by avatar, then name.
    pub was: BTreeMap<String, BTreeMap<String, f32>>,
    /// When [`Book::step`] last looked.
    stepped: i64,
    next: u32,
}

/// One line, no longer than a name may be.
pub fn clean_name(s: &str) -> String {
    let s: String = s.chars().filter(|c| !c.is_control()).collect();
    s.trim().chars().take(NAME_CHARS).collect::<String>().trim().to_owned()
}

impl Book {
    pub fn load(path: &std::path::Path) -> Self {
        let Ok(text) = std::fs::read_to_string(path) else { return Self::default() };
        serde_json::from_str(&text).unwrap_or_else(|e| {
            tracing::warn!("the vore file is unreadable: {e}");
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
        std::fs::write(&tmp, serde_json::to_vec(self)?)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
        }
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    /// Someone goes in. `None`: no room.
    pub fn eat(&mut self, kind: VoreKind, name: &str, who: Option<String>, now: i64) -> Option<u32> {
        if self.inside.len() >= MAX_VORE {
            return None;
        }
        self.next = self.next.wrapping_add(1);
        let id = self.next;
        self.inside.push(Prey { id, name: clean_name(name), kind, at: now, digest: None, struggles: 0, who });
        self.most = self.most.max(self.inside.len() as u32);
        self.sums.entry(kind).or_default().eaten += 1;
        Some(id)
    }

    fn end(&mut self, i: usize, end: End, until: i64) -> Prey {
        let p = self.inside.remove(i);
        let sum = self.sums.entry(p.kind).or_default();
        match end {
            End::Out => sum.out += 1,
            End::Digested => sum.digested += 1,
        }
        sum.longest_ms = sum.longest_ms.max(until - p.at);
        self.past.push_back(Past { name: p.name.clone(), kind: p.kind, at: p.at, until, end, struggles: p.struggles });
        while self.past.len() > MAX_PAST {
            self.past.pop_front();
        }
        p
    }

    /// Let someone out.
    pub fn out(&mut self, id: u32, now: i64) -> Option<Prey> {
        let i = self.inside.iter().position(|p| p.id == id)?;
        Some(self.end(i, End::Out, now))
    }

    /// It never happened.
    pub fn undo(&mut self, id: u32) -> bool {
        let Some(i) = self.inside.iter().position(|p| p.id == id) else { return false };
        let p = self.inside.remove(i);
        if let Some(s) = self.sums.get_mut(&p.kind) {
            s.eaten = s.eaten.saturating_sub(1);
            s.struggles = s.struggles.saturating_sub(p.struggles);
        }
        true
    }

    /// The wearer gets eaten.
    pub fn go_in(&mut self, name: &str, kind: Option<VoreKind>, sensor: bool, now: i64) {
        if self.me.is_none() {
            self.me = Some(Trip { name: clean_name(name), kind, at: now, digest: 0, sensor });
            self.me_sum.eaten += 1;
        }
    }

    pub fn go_out(&mut self, end: End, now: i64) {
        let Some(t) = self.me.take() else { return };
        match end {
            End::Out => self.me_sum.out += 1,
            End::Digested => {
                self.me_sum.digested += 1;
                if let Some(k) = t.kind {
                    *self.me_digested.entry(k).or_default() += 1;
                }
            }
        }
        self.me_sum.longest_ms = self.me_sum.longest_ms.max(now - t.at);
        self.me_past.push_back(PastTrip { name: t.name, kind: t.kind, at: t.at, until: now, end });
        while self.me_past.len() > MAX_PAST {
            self.me_past.pop_front();
        }
    }

    /// Digestion begins or goes on. Who is gone now, and whether anything changed.
    pub fn step(&mut self, s: &VoreSettings, now: i64) -> (Vec<Prey>, bool) {
        let mut changed = false;
        let hold = s.swallow_ms() + i64::from(s.hold_min.min(1440)) * 60_000;
        let last = std::mem::replace(&mut self.stepped, now);
        for p in &mut self.inside {
            if !s.digest {
                // Switched off: whoever was in the middle of it is whole again.
                changed |= p.digest.take().is_some();
            } else if p.digest.is_none() && now - p.at >= hold {
                // The bridge may have been closed since, and digestion went on without it. But nobody is
                // digested for the time before the wearer switched it on.
                p.digest = Some((p.at + hold).max(last));
                changed = true;
            }
        }
        let mut gone = Vec::new();
        while let Some(i) = self.inside.iter().position(|p| s.digest && p.digest.is_some_and(|d| now - d >= s.digest_ms())) {
            let until = self.inside[i].digest.unwrap_or(now) + s.digest_ms();
            gone.push(self.end(i, End::Digested, until));
        }
        changed |= !gone.is_empty();
        (gone, changed)
    }

    /// How big one part of the wearer is, 0 to 1.
    pub fn load_of(&self, kind: VoreKind, s: &VoreSettings, now: i64) -> f64 {
        let sum: f64 = self.inside.iter().filter(|p| p.kind == kind).map(|p| p.weight(s, now)).sum();
        (sum / f64::from(s.full_at.clamp(1, 20))).min(1.0)
    }

    fn reached(&self, now: i64) -> impl Iterator<Item = &'static Award> + '_ {
        AWARDS.iter().filter(move |a| !self.awards.contains_key(a.id) && a.got(self, now))
    }

    pub fn would_earn(&self, now: i64) -> bool {
        self.reached(now).next().is_some()
    }

    /// Awards reached now that weren't before.
    pub fn earn(&mut self, now: i64) -> Vec<&'static Award> {
        let new: Vec<&'static Award> = self.reached(now).collect();
        for a in &new {
            self.awards.insert(a.id.to_owned(), now);
        }
        new
    }

    pub fn total(&self) -> Sum {
        self.sums.values().fold(Sum::default(), |a, b| Sum {
            eaten: a.eaten + b.eaten,
            out: a.out + b.out,
            digested: a.digested + b.digested,
            struggles: a.struggles + b.struggles,
            longest_ms: a.longest_ms.max(b.longest_ms),
        })
    }
}

/// Something to reach.
pub struct Award {
    pub id: &'static str,
    pub name: &'static str,
    pub hint: &'static str,
    /// How much of what it counts there is, and how much it takes: 1 for something that happened or not.
    have: fn(&Book, i64) -> u64,
    need: u64,
    unit: &'static str,
}

impl Award {
    fn got(&self, b: &Book, now: i64) -> bool {
        (self.have)(b, now) >= self.need
    }

    pub fn step(&self, b: &Book, now: i64) -> Option<Step> {
        Step::of((self.have)(b, now), self.need, self.unit)
    }
}

impl std::fmt::Debug for Award {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.id)
    }
}

#[cfg(test)]
const HOUR: i64 = 3_600_000;

fn kinds_eaten(b: &Book) -> u64 {
    b.sums.values().filter(|s| s.eaten > 0).count() as u64
}

fn minutes(ms: i64) -> u64 {
    (ms / 60_000).max(0) as u64
}

const fn once(id: &'static str, name: &'static str, hint: &'static str, have: fn(&Book, i64) -> u64) -> Award {
    Award { id, name, hint, have, need: 1, unit: "" }
}

const fn count(id: &'static str, name: &'static str, hint: &'static str, need: u64, have: fn(&Book, i64) -> u64) -> Award {
    Award { id, name, hint, have, need, unit: "" }
}

pub const AWARDS: &[Award] = &[
    once("first", "Swallow, don't spit", "Eat someone.", |b, _| b.total().eaten.into()),
    count("ten", "Always hungry for more", "Eat 10 people.", 10, |b, _| b.total().eaten.into()),
    count("hundred", "Take them all", "Eat 100 people.", 100, |b, _| b.total().eaten.into()),
    count("three", "Stuffed full", "Have 3 people inside at once.", 3, |b, _| b.most.into()),
    count("ways", "Any hole will do", "Do three kinds.", 3, |b, _| kinds_eaten(b)),
    Award {
        id: "hour",
        name: "Held deep inside",
        hint: "Hold someone for an hour.",
        need: 60,
        unit: "min",
        have: |b, now| minutes(b.inside.iter().map(|p| now - p.at).fold(b.total().longest_ms, i64::max)),
    },
    count("struggle", "Squirm for me", "Someone struggles 25 times.", 25, |b, _| b.inside.iter().map(|p| p.struggles).chain(b.past.iter().map(|p| p.struggles)).max().unwrap_or(0).into()),
    once("gone", "Melted into me", "Digest someone.", |b, _| b.total().digested.into()),
    count("mercy", "Pull-out game", "Let 10 people out.", 10, |b, _| b.total().out.into()),
    once("me", "Swallow me whole", "Get eaten.", |b, _| b.me_sum.eaten.into()),
    Award {
        id: "me_hour",
        name: "Warm, wet and tight",
        hint: "Stay inside someone for an hour.",
        need: 60,
        unit: "min",
        have: |b, now| minutes(b.me_sum.longest_ms.max(b.me.as_ref().map_or(0, |t| now - t.at))),
    },
    once("me_gone", "All yours now", "Get digested.", |b, _| b.me_sum.digested.into()),
    once("me_cum", "Shot out in one load", "Get digested into cum.", |b, _| b.me_digested.contains_key(&VoreKind::Cock).into()),
    once("me_milk", "Milk me dry", "Get digested into breast milk.", |b, _| b.me_digested.contains_key(&VoreKind::Breast).into()),
];

/// How far a struggle pushes the slider, `ms` after it began: to and fro, and it fades.
pub fn wobble(ms: i64) -> f64 {
    if !(0..STRUGGLE_MS).contains(&ms) {
        return 0.0;
    }
    let t = ms as f64 / STRUGGLE_MS as f64;
    0.09 * (1.0 - t) * (t * std::f64::consts::TAU * 3.5).sin()
}

const SIZE: &[&str] = &["size", "scale", "slider", "big", "bigger", "grow", "growth", "volume", "inflate", "inflation", "inflat", "fat", "full", "thickness", "thicc", "enlarge"];
/// The other way round, only a part of it, or what a menu saves.
const NO_SIZE: &[&str] = &[
    "small", "smaller", "tiny", "less", "shrink", "slim", "slimmer", "thin", "flat", "squish", "gap", "stretch", "blush", "finger", "limb", "save", "saves",
    "emis", "emission", "up", "down", "shape", "type", "angle",
];
const BREASTS: &[&str] = &["breast", "breasts", "boob", "boobs", "booba", "boobie", "boobies", "tit", "tits", "bust", "oppai"];
const OTHER: &[&str] = &[
    "hue", "color", "colour", "sway", "jiggle", "rotation", "physics", "gravity", "sat", "saturation", "brightness", "chain", "piercing", "button",
    "resizer", "toggle", "hide", "rub", "touch", "poke", "contact", "sensor", "proximity", "ring", "shirt", "top", "sound", "slap", "tattoo", "pcs", "sps",
];

fn slider_words(kind: VoreKind) -> &'static [&'static str] {
    match kind {
        VoreKind::Oral | VoreKind::Anal => &["belly", "stomach", "tummy", "vore"],
        VoreKind::Cock => &["balls", "testicle", "testicles", "testes", "scrotum", "nutsack", "ballsack"],
        VoreKind::Breast => BREASTS,
    }
}

/// The avatar's slider for the size of this part, by name.
pub fn slider<'a>(kind: VoreKind, params: impl Iterator<Item = (&'a str, ParamKind)>) -> Option<String> {
    match kind {
        VoreKind::Breast => breasts(params),
        _ => by_words(slider_words(kind), &[], false, params),
    }
}

pub(crate) fn breasts<'a>(params: impl Iterator<Item = (&'a str, ParamKind)>) -> Option<String> {
    let params: Vec<_> = params.collect();
    by_words(BREASTS, &[], false, params.iter().copied()).or_else(|| loosely(&["chest"], &params))
}

/// For words that are often something else: the name says that it is a size, or a part of the body.
pub(crate) fn loosely(of: &[&str], params: &[(&str, ParamKind)]) -> Option<String> {
    let body = |name: &str| {
        let words = words(name);
        words.len() > 1 && words.iter().all(|w| of.contains(&w.as_str()) || ["body", "bod", "slider"].contains(&w.as_str()))
    };
    let not = &["ball", "balls", "testicles", "knot", "harness", "strap", "fluff", "hair"];
    by_words(of, not, true, params.iter().copied()).or_else(|| by_words(of, not, false, params.iter().copied().filter(|p| body(p.0))))
}

/// The slider whose name best tells the size of a part. `strict`: the name has to say that it is a size.
pub(crate) fn by_words<'a>(of: &[&str], not: &[&str], strict: bool, params: impl Iterator<Item = (&'a str, ParamKind)>) -> Option<String> {
    let rate = |name: &str| {
        let words = words(name);
        let any = |l: &[&str]| words.iter().any(|w| l.contains(&w.as_str()));
        if is_sps(name) || any(OTHER) || any(NO_SIZE) || any(not) || PHYSBONE_SUFFIXES.iter().any(|s| name.ends_with(s)) {
            return None;
        }
        // `bellysize` and `BellySize`.
        let joined = words.iter().any(|w| SIZE.iter().any(|s| w.strip_suffix(s).is_some_and(|b| of.contains(&b))));
        if any(of) && any(&["vore", "cv", "bv"]) {
            Some(3)
        } else if joined || (any(of) && any(SIZE)) {
            Some(2)
        } else {
            (any(of) && !strict).then_some(1)
        }
    };
    let mut best: Option<(u8, &str)> = None;
    for (name, _) in params.filter(|(_, k)| *k == ParamKind::Float) {
        if let Some(r) = rate(name).filter(|r| best.is_none_or(|(b, _)| *r > b)) {
            best = Some((r, name));
        }
    }
    best.map(|(_, n)| n.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: i64 = 1_790_000_000_000;
    const MIN: i64 = 60_000;

    #[test]
    fn nobody_is_digested_unless_the_wearer_wants_it() {
        let (mut b, s) = (Book::default(), VoreSettings::default());
        assert!(!s.enabled && !s.digest);
        b.eat(VoreKind::Oral, "Sam", None, T0).unwrap();
        assert_eq!(b.inside[0].stage(&s, T0 + 10_000), (VoreStage::Swallow, 0.5));
        assert_eq!(b.step(&s, T0 + 30 * 24 * HOUR), (vec![], false));
        assert_eq!(b.inside[0].stage(&s, T0 + 30 * 24 * HOUR), (VoreStage::Held, 0.0));

        let on = VoreSettings { digest: true, ..s.clone() };
        let start = T0 + 20_000 + 5 * MIN;
        assert!(!b.step(&on, start - 1).1);
        assert!(b.step(&on, start).1);
        assert_eq!(b.inside[0].stage(&on, start + 5 * MIN), (VoreStage::Digest, 0.5));
        assert!((b.load_of(VoreKind::Oral, &on, start + 5 * MIN) - 0.5 / 3.0).abs() < 1e-9);
        // Switched off half way: whole again, and it starts from the beginning when it is on once more.
        assert!(b.step(&s, start + 6 * MIN).1);
        assert_eq!(b.load_of(VoreKind::Oral, &s, start + 6 * MIN), 1.0 / 3.0);
        assert!(b.step(&on, start + 7 * MIN).0.is_empty());
        assert!(b.step(&on, start + 15 * MIN).0.is_empty(), "the time before it was on doesn't count");
        let (gone, _) = b.step(&on, start + 16 * MIN);
        assert_eq!((gone.len(), gone[0].name.as_str(), b.inside.len()), (1, "Sam", 0));
        assert_eq!((b.past[0].end, b.past[0].until), (End::Digested, start + 16 * MIN));
        assert_eq!(b.total().digested, 1);
    }

    #[test]
    fn digestion_goes_on_while_the_bridge_is_closed() {
        let s = VoreSettings { digest: true, ..VoreSettings::default() };
        let mut b = Book::default();
        b.eat(VoreKind::Cock, "", None, T0);
        assert_eq!(b.step(&s, T0 + 24 * HOUR).0.len(), 1);
        assert_eq!(b.past[0].until, T0 + 20_000 + 15 * MIN, "when it was over, not when the bridge came back");
    }

    #[test]
    fn more_people_make_it_bigger_up_to_the_most() {
        let (mut b, s) = (Book::default(), VoreSettings::default());
        let later = T0 + HOUR;
        let mut last = 0.0;
        for n in 1..=5 {
            b.eat(VoreKind::Breast, "", None, T0);
            let load = b.load_of(VoreKind::Breast, &s, later);
            assert!(if n <= 3 { load > last } else { load == 1.0 }, "{n}: {load}");
            last = load;
        }
        assert_eq!(b.load_of(VoreKind::Oral, &s, later), 0.0);
        for _ in 5..MAX_VORE {
            assert!(b.eat(VoreKind::Oral, "", None, T0).is_some());
        }
        assert_eq!(b.eat(VoreKind::Oral, "", None, T0), None, "no room");
    }

    #[test]
    fn out_counts_and_undo_does_not() {
        let mut b = Book::default();
        let a = b.eat(VoreKind::Oral, "  A\nname that is much longer than it may be, really ", None, T0).unwrap();
        assert_eq!(b.inside[0].name.chars().count(), NAME_CHARS);
        let c = b.eat(VoreKind::Oral, "", None, T0).unwrap();
        assert!(b.undo(c) && !b.undo(c) && b.out(c, T0).is_none());
        assert!(b.out(a, T0 + 2 * HOUR).is_some());
        assert_eq!(b.total(), Sum { eaten: 1, out: 1, digested: 0, struggles: 0, longest_ms: 2 * HOUR });
        for i in 0..150 {
            let id = b.eat(VoreKind::Oral, "", None, T0 + i).unwrap();
            b.out(id, T0 + i);
        }
        assert_eq!(b.past.len(), MAX_PAST);
    }

    #[test]
    fn every_achievement_has_a_picture() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui/awards");
        for a in AWARDS {
            assert!(dir.join(format!("vore_{}.webp", a.id)).is_file(), "{}", a.id);
        }
    }

    #[test]
    fn awards_come_once() {
        let mut b = Book::default();
        assert!(b.earn(T0).is_empty());
        for k in [VoreKind::Oral, VoreKind::Cock, VoreKind::Breast] {
            b.eat(k, "", None, T0);
        }
        let ids: Vec<_> = b.earn(T0).iter().map(|a| a.id).collect();
        assert_eq!(ids, ["first", "three", "ways"]);
        assert!(b.earn(T0).is_empty());
        let hour = AWARDS.iter().find(|a| a.id == "hour").unwrap();
        assert_eq!(hour.step(&b, T0 + HOUR / 2).map(|s| (s.have, s.need)), Some((30, 60)));
        assert_eq!(b.earn(T0 + HOUR).iter().map(|a| a.id).collect::<Vec<_>>(), ["hour"]);
    }

    #[test]
    fn the_slider_is_found_by_its_name() {
        let find = |kind, l: &[&str]| slider(kind, l.iter().map(|n| (*n, ParamKind::Float)));
        assert_eq!(find(VoreKind::Oral, &["Hat", "BellyRub", "Belly", "Belly Size"]).as_deref(), Some("Belly Size"));
        assert_eq!(find(VoreKind::Oral, &["Belly Size", "Vore Belly"]).as_deref(), Some("Vore Belly"));
        assert_eq!(find(VoreKind::Oral, &["bellysize"]).as_deref(), Some("bellysize"));
        assert_eq!(find(VoreKind::Breast, &["BreastPhysics", "Boobs_Stretch", "BoobSize"]).as_deref(), Some("BoobSize"));
        assert_eq!(find(VoreKind::Cock, &["Ball", "BallsHue", "Balls"]).as_deref(), Some("Balls"));
        assert_eq!(find(VoreKind::Cock, &["OGB/Pen/Balls/Size", "Belly"]), None);
        assert_eq!(slider(VoreKind::Oral, [("Belly", ParamKind::Bool)].into_iter()), None, "a toggle has no size");
    }

    #[test]
    fn a_struggle_fades() {
        assert_eq!((wobble(-1), wobble(0), wobble(STRUGGLE_MS)), (0.0, 0.0, 0.0));
        assert!((0..STRUGGLE_MS).all(|t| wobble(t).abs() < 0.1));
        assert!((0..STRUGGLE_MS).any(|t| wobble(t) > 0.05) && (0..STRUGGLE_MS).any(|t| wobble(t) < -0.04));
    }

    #[test]
    fn the_file_keeps_everyone() {
        let dir = std::env::temp_dir().join(format!("nyamote-vore-{}", std::process::id()));
        let f = dir.join("vore.json");
        assert_eq!(Book::load(&f), Book::default());
        let mut b = Book::default();
        b.eat(VoreKind::Oral, "Sam", Some("abc".into()), T0);
        b.was.entry("avtr".into()).or_default().insert("Belly".into(), 0.25);
        b.earn(T0);
        b.save(&f).unwrap();
        assert_eq!(Book::load(&f), b);
        std::fs::write(&f, "{oops").unwrap();
        assert_eq!(Book::load(&f), Book::default());
        assert!(dir.join("vore.broken.json").exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}
