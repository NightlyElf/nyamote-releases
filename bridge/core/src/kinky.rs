//! More of the Kinks: hypnosis, spanking, scent, marks, cum drunk, showing off, slime, wax and the bladder. What the
//! wearer sets, what is kept, and what each looks like on an avatar by its name.

use std::collections::BTreeMap;

use nyamote_protocol::kink::KinkWho;
use nyamote_protocol::value::ParamKind;
use serde::{Deserialize, Serialize};

use crate::kink::Hurt;

/// The longest trance, in minutes.
pub const MAX_TRANCE_MIN: u8 = 60;
/// How many controls can say that the wearer shows themself.
pub const MAX_SHOWN: usize = 6;
const HOUR: f64 = 3_600_000.0;
const DAY: i64 = 86_400_000;

/// Something to see on the avatar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Look {
    Trance,
    /// A red butt.
    Red,
    Lips,
    Hickey,
    Bite,
    Blush,
    Drool,
    Hearts,
    Slime,
    Wax,
    Stream,
}

/// How to find one: a word in its name, or two that follow each other written as one, and words that say it is something
/// else. Japanese names have no spaces, so there it is enough that they contain it.
pub struct Words {
    pub any: &'static [&'static str],
    pub not: &'static [&'static str],
    /// Only the first one, as the others are the same in another way.
    pub one: bool,
    pub toggles: bool,
}

impl Look {
    pub const ALL: [Look; 11] = [Look::Trance, Look::Red, Look::Lips, Look::Hickey, Look::Bite, Look::Blush, Look::Drool, Look::Hearts, Look::Slime, Look::Wax, Look::Stream];

    /// What our own package calls it. Marks and wax have one for each place, see [`Place`] and [`Drip`]. It has no red
    /// skin and no stream: those come from other packages.
    pub fn ours(self) -> Option<(&'static str, ParamKind)> {
        match self {
            Look::Trance => Some(("Nyamote/Kink/Trance", ParamKind::Float)),
            Look::Slime => Some(("Nyamote/Kink/Slime", ParamKind::Float)),
            _ => None,
        }
    }

    pub fn words(self) -> Words {
        const PLAIN: Words = Words { any: &[], not: &[], one: false, toggles: false };
        match self {
            // Pheromone Breath is one too: it plays with the eyes and ears of whoever breathes it.
            Look::Trance => Words { any: &["hypno", "hypnosis", "hypnotic", "hypnotize", "hypnotized", "trance", "mesmerize", "pheromonebreath", "催眠"], not: &["blink", "voice", "解除", "拒否"], ..PLAIN },
            Look::Red => Words {
                any: &["handprint", "handprints", "spankmark", "spankmarks", "slapmark", "slapmarks", "assblush", "buttblush", "redbutt", "redass", "手形"],
                not: &["face", "cheekface", "wall", "paint"],
                ..PLAIN
            },
            Look::Lips => Words {
                any: &["kisses", "kissmark", "kissmarks", "lipstickmarks", "decalkiss", "zhomokiss", "cocklipstick"],
                not: &["emission", "emm", "black", "blow", "blowing", "particle", "particles", "depth", "bright", "rbg", "rgb", "setter"],
                toggles: true,
                ..PLAIN
            },
            Look::Hickey => Words { any: &["hickey", "hickeys", "lovebite", "lovebites", "キスマーク"], ..PLAIN },
            Look::Bite => Words { any: &["bitemark", "bitemarks", "toothmark", "toothmarks", "teethmarks", "噛み跡", "噛み痕", "噛跡", "噛痕"], ..PLAIN },
            Look::Blush => Words { any: &["blush", "blushing", "頬染め", "照れ"], not: &["ass", "assblush", "butt", "pussy", "pussyblush", "cock", "emoji", "stare", "quest"], one: true, ..PLAIN },
            Look::Drool => Words { any: &["drool", "drooling", "saliva", "よだれ", "涎"], not: &["emoji", "cock", "tip", "pre"], one: true, ..PLAIN },
            Look::Hearts => Words { any: &["hearteyes", "hearteye", "heartpupils", "eyehearts", "eyesheart", "ahegao", "ハート目", "アヘ"], not: &["emoji"], one: true, ..PLAIN },
            Look::Slime => Words {
                any: &["slime", "slimed", "slimy", "goo", "goop", "latex", "tentacles", "触手", "スライム"],
                not: &["ball", "balls", "tail", "metal", "plug", "sps", "phys", "physics", "shape", "pool", "splash", "stream", "gloves", "boots", "socks", "cock", "stretcher"],
                ..PLAIN
            },
            Look::Wax => Words { any: &["wax", "waxdrops", "candlewax", "蝋"], not: &["candle", "ear"], ..PLAIN },
            Look::Stream => Words { any: &["piss", "pissing", "pee", "peeing", "urine", "urinate", "おしっこ", "放尿"], not: &["brightness", "bright", "noise", "toilet"], one: true, toggles: true },
        }
    }

    /// It is wanted with these settings.
    pub fn on(self, c: &Kinky) -> bool {
        match self {
            Look::Trance => c.trance.on,
            Look::Red => c.spank.on,
            Look::Lips => c.marks.on && c.marks.lips,
            Look::Hickey => c.marks.on && c.marks.hickeys,
            Look::Bite => c.marks.on && c.marks.bites,
            Look::Blush | Look::Drool | Look::Hearts => c.drunk.on,
            Look::Slime => c.slime.on,
            Look::Wax => c.wax.on,
            Look::Stream => c.bladder.on,
        }
    }
}

/// All of these settings.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kinky {
    pub trance: TranceCfg,
    pub spank: SpankCfg,
    pub marks: MarksCfg,
    pub scent: ScentCfg,
    pub drunk: DrunkCfg,
    pub exposed: ExposedCfg,
    pub slime: SlimeCfg,
    pub wax: WaxCfg,
    pub bladder: BladderCfg,
    /// The wearer's own pick for a look, instead of what is found by name.
    pub picks: BTreeMap<Look, String>,
}

impl Kinky {
    /// Something that a panel could show or use.
    pub fn shown(&self) -> bool {
        self.trance.on || self.slime.on || self.bladder.on || self.skin()
    }

    pub fn skin(&self) -> bool {
        self.spank.on && self.spank.show || self.marks.on && self.marks.show || self.scent.on && self.scent.show || self.drunk.on && self.drunk.show || self.exposed.on && self.exposed.show
    }

    /// Someone inside matters.
    pub fn inside(&self) -> bool {
        self.scent.on || self.drunk.on || self.slime.on && self.slime.inside
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TranceCfg {
    pub on: bool,
    pub who: KinkWho,
    /// Minutes until it is as deep as it gets, and until they wake up.
    pub deep_min: u8,
    pub minutes: u8,
    /// Heat brings one.
    pub heat: bool,
}

impl Default for TranceCfg {
    fn default() -> Self {
        Self { on: false, who: KinkWho::Collar, deep_min: 3, minutes: 10, heat: false }
    }
}

impl TranceCfg {
    pub fn long(&self) -> i64 {
        i64::from(self.minutes.clamp(1, MAX_TRANCE_MIN)) * 60_000
    }

    /// How deep they are after so many ms, 0 to 1.
    pub fn deep(&self, ms: i64) -> f64 {
        (0.2 + 0.8 * ms.max(0) as f64 / (f64::from(self.deep_min.clamp(1, 10)) * 60_000.0)).min(1.0)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SpankCfg {
    pub on: bool,
    /// What feels the hand; empty: [`SLAPS`].
    pub sensor: String,
    pub arousal: bool,
    /// Minutes until a red butt is back to normal.
    pub fade_min: u8,
    pub show: bool,
    #[serde(flatten)]
    pub hurt: Hurt,
}

impl Default for SpankCfg {
    fn default() -> Self {
        Self { on: false, sensor: String::new(), arousal: true, fade_min: 10, show: false, hurt: Hurt::default() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MarksCfg {
    pub on: bool,
    pub lips: bool,
    pub hickeys: bool,
    pub bites: bool,
    pub hours: u8,
    pub show: bool,
}

impl Default for MarksCfg {
    fn default() -> Self {
        Self { on: false, lips: true, hickeys: true, bites: true, hours: 4, show: false }
    }
}

impl MarksCfg {
    /// The strongest that a mouth leaves after so many ms.
    pub fn after(&self, ms: i64) -> Option<Mark> {
        [(self.bites, 6_000, Mark::Bite), (self.hickeys, 3_000, Mark::Hickey), (self.lips, 1_000, Mark::Lips)].into_iter().find(|(on, from, _)| *on && ms >= *from).map(|m| m.2)
    }

    pub fn long(&self) -> i64 {
        i64::from(self.hours.clamp(1, 24)) * HOUR as i64
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    Lips = 1,
    Hickey = 2,
    Bite = 3,
}

/// Where a mouth can leave a mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    Neck,
    Chest,
    Thighs,
    /// Told by RealKissSystem. Our package has nothing there.
    Mouth,
}

impl Place {
    pub const ALL: [Place; 4] = [Place::Neck, Place::Chest, Place::Thighs, Place::Mouth];

    /// Someone's mouth is there.
    pub fn felt(self) -> &'static str {
        ["Nyamote/Kink/MouthNeck", "Nyamote/Kink/MouthChest", "Nyamote/Kink/MouthThighs", "superneko.realkiss.contact.mouth"][self as usize]
    }

    /// 0 nothing, or the number of a [`Mark`].
    pub fn ours(self) -> Option<&'static str> {
        ["Nyamote/Kink/MarkNeck", "Nyamote/Kink/MarkChest", "Nyamote/Kink/MarkThighs"].get(self as usize).copied()
    }
}

/// Where wax can land.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Drip {
    Chest,
    Belly,
    Back,
}

impl Drip {
    pub const ALL: [Drip; 3] = [Drip::Chest, Drip::Belly, Drip::Back];

    pub fn felt(self) -> &'static str {
        ["Nyamote/Kink/DripChest", "Nyamote/Kink/DripBelly", "Nyamote/Kink/DripBack"][self as usize]
    }

    pub fn ours(self) -> &'static str {
        ["Nyamote/Kink/WaxChest", "Nyamote/Kink/WaxBelly", "Nyamote/Kink/WaxBack"][self as usize]
    }
}

/// A hand hit the wearer's butt: ours, and those of avatars that have it built in.
pub const SLAPS: &[&str] = &["Nyamote/Kink/SlapL", "Nyamote/Kink/SlapR", "assSlap/clapL", "assSlap/clapR"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScentCfg {
    pub on: bool,
    pub hours: u8,
    /// A long hug marks them too.
    pub hugs: bool,
    pub show: bool,
    /// Panels see who it was, if that is a linked partner.
    pub names: bool,
}

impl Default for ScentCfg {
    fn default() -> Self {
        Self { on: false, hours: 2, hugs: true, show: false, names: false }
    }
}

impl ScentCfg {
    pub fn long(&self) -> i64 {
        i64::from(self.hours.clamp(1, 24)) * HOUR as i64
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DrunkCfg {
    pub on: bool,
    /// Until they are sober again, in minutes.
    pub minutes: u8,
    pub show: bool,
}

impl Default for DrunkCfg {
    fn default() -> Self {
        Self { on: false, minutes: 15, show: false }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExposedCfg {
    pub on: bool,
    /// Any of these says that they show themself.
    pub when: Vec<Exposed>,
    pub viewers: bool,
    pub close: bool,
    /// How far arousal climbs by it, in percent.
    pub most: u8,
    pub show: bool,
}

impl Default for ExposedCfg {
    fn default() -> Self {
        Self { on: false, when: Vec::new(), viewers: true, close: true, most: 80, show: false }
    }
}

/// A control of the wearer's clothes.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Exposed {
    pub param: String,
    /// They show themself while it is off: a toggle for the clothes, not for being naked.
    pub off: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SlimeCfg {
    pub on: bool,
    pub who: KinkWho,
    /// It climbs while someone is inside, and while a foot stands on them.
    pub inside: bool,
    pub foot: bool,
    /// Seconds from nothing to all the way up.
    pub secs: u16,
}

impl Default for SlimeCfg {
    fn default() -> Self {
        Self { on: false, who: KinkWho::Collar, inside: true, foot: true, secs: 60 }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WaxCfg {
    pub on: bool,
    /// Until it falls off, in minutes.
    pub minutes: u8,
    #[serde(flatten)]
    pub hurt: Hurt,
}

impl Default for WaxCfg {
    fn default() -> Self {
        Self { on: false, minutes: 5, hurt: Hurt::default() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BladderCfg {
    pub on: bool,
    pub who: KinkWho,
    /// From empty to full.
    pub hours: u8,
    /// Too full for a minute, and it goes by itself.
    pub accident: bool,
}

impl Default for BladderCfg {
    fn default() -> Self {
        Self { on: false, who: KinkWho::Collar, hours: 3, accident: false }
    }
}

/// How bad it is: from a quarter full on.
pub fn urge(full: f64) -> u8 {
    [0.25, 0.5, 0.75, 0.95].into_iter().filter(|from| full >= *from).count() as u8
}

/// What is kept between starts. No names.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KinkyBook {
    pub spanks: u32,
    pub spanks_today: u32,
    pub spanks_day: i32,
    /// How red, 0 to 1.
    pub red: f64,
    pub marks: BTreeMap<Place, (Mark, i64)>,
    pub scented: u8,
    pub scent_until: i64,
    pub bladder: f64,
    pub accidents: u32,
}

impl KinkyBook {
    /// Time goes by.
    pub fn pass(&mut self, c: &Kinky, ms: i64, now: i64) {
        let ms = ms as f64;
        self.red = if c.spank.on { (self.red - ms / (f64::from(c.spank.fade_min.clamp(1, 60)) * 60_000.0)).clamp(0.0, 1.0) } else { 0.0 };
        // One from the future is of a clock that was set back.
        self.marks.retain(|_, (_, at)| c.marks.on && (0..c.marks.long()).contains(&(now - *at)));
        if !c.scent.on || !(0..=DAY).contains(&(self.scent_until - now)) {
            (self.scented, self.scent_until) = (0, 0);
        }
        self.bladder = if c.bladder.on { (self.bladder + ms / (f64::from(c.bladder.hours.clamp(1, 8)) * HOUR)).clamp(0.0, 1.0) } else { 0.0 };
    }

    pub fn spank(&mut self, day: i32) {
        if self.spanks_day != day {
            (self.spanks_day, self.spanks_today) = (day, 0);
        }
        (self.spanks, self.spanks_today) = (self.spanks.saturating_add(1), self.spanks_today.saturating_add(1));
        self.red = (self.red + 0.1).min(1.0);
    }

    pub fn today(&self, day: i32) -> u32 {
        if self.spanks_day == day { self.spanks_today } else { 0 }
    }

    /// A stronger mark takes the place of the one before. True when something new is there.
    pub fn mark(&mut self, at: Place, what: Mark, now: i64) -> bool {
        let new = self.marks.get(&at).is_none_or(|m| m.0 < what);
        if new || self.marks.get(&at).is_some_and(|m| m.0 == what) {
            self.marks.insert(at, (what, now));
        }
        new
    }

    pub fn scent(&mut self, c: &ScentCfg, now: i64) {
        (self.scented, self.scent_until) = (self.scented.saturating_add(1).min(99), now + c.long());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: i64 = 1_790_000_000_000;

    #[test]
    fn off_at_first_and_old_settings_load() {
        let k: Kinky = serde_json::from_str("{}").unwrap();
        assert_eq!(k, Kinky::default());
        assert!(Look::ALL.into_iter().all(|l| !l.on(&k)) && !k.shown() && !k.inside());
        for h in [&k.spank.hurt, &k.wax.hurt] {
            assert!(!h.vest && !h.toys && !h.estim && !h.shock);
        }
        assert_eq!([k.trance.who, k.slime.who, k.bladder.who], [KinkWho::Collar; 3]);
        let mut k = k;
        k.picks.insert(Look::Hearts, "Eyes".into());
        k.spank.hurt.toys = true;
        assert_eq!(serde_json::from_str::<Kinky>(&serde_json::to_string(&k).unwrap()).unwrap(), k);
    }

    #[test]
    fn a_trance_gets_deeper_and_a_mouth_leaves_more_the_longer_it_stays() {
        let t = TranceCfg::default();
        assert!(t.deep(0) == 0.2 && t.deep(90_000) > 0.5 && t.deep(180_000) == 1.0 && t.deep(i64::MAX / 2) == 1.0);
        assert_eq!((TranceCfg { minutes: 255, ..t.clone() }.long(), TranceCfg { minutes: 0, ..t }.long()), (3_600_000, 60_000));
        let m = MarksCfg::default();
        assert_eq!([500, 1_000, 3_000, 9_000].map(|ms| m.after(ms)), [None, Some(Mark::Lips), Some(Mark::Hickey), Some(Mark::Bite)]);
        assert_eq!(MarksCfg { bites: false, hickeys: false, ..m }.after(9_000), Some(Mark::Lips));
    }

    #[test]
    fn everything_fades_and_a_clock_set_back_leaves_nothing_forever() {
        let mut c = Kinky::default();
        (c.spank.on, c.marks.on, c.scent.on, c.bladder.on) = (true, true, true, true);
        let mut b = KinkyBook::default();
        (0..20).for_each(|_| b.spank(7));
        assert_eq!((b.red, b.today(7), b.today(8), b.spanks), (1.0, 20, 0, 20));
        assert!(b.mark(Place::Neck, Mark::Hickey, T) && !b.mark(Place::Neck, Mark::Lips, T) && !b.mark(Place::Neck, Mark::Hickey, T) && b.mark(Place::Neck, Mark::Bite, T));
        b.scent(&c.scent, T);
        b.pass(&c, 300_000, T + 300_000);
        assert!((b.red - 0.5).abs() < 1e-9 && b.marks.len() == 1 && b.scented == 1 && b.bladder > 0.0);
        b.pass(&c, 4 * 3_600_000, T + 4 * 3_600_000);
        assert!(b.red == 0.0 && b.marks.is_empty() && b.scented == 0 && b.bladder == 1.0);
        b.mark(Place::Chest, Mark::Lips, T);
        b.scent(&c.scent, T);
        b.pass(&c, 0, T - 30 * DAY);
        assert!(b.marks.is_empty() && b.scented == 0);
        assert_eq!([0.0, 0.25, 0.6, 0.8, 1.0].map(urge), [0, 1, 2, 3, 4]);
    }
}
