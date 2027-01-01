//! What the wearer's avatar is. Each species has its own amounts, and some leave eggs. The wearer picks
//! it per avatar; the bridge only suggests one, from the names of the avatar's parts.

use nyamote_protocol::prefabs::{is_sps, words, PHYSBONE_SUFFIXES};
use nyamote_protocol::value::{ParamKind, Value};
use serde::{Deserialize, Serialize};

pub use nyamote_protocol::species::Species;
use nyamote_protocol::tuning::Tuning;

/// What the wearer said about one avatar.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Body {
    /// The avatar's name, for the list.
    pub name: String,
    /// `None`: not picked, counts as humanoid.
    pub species: Option<Species>,
    /// Leaves eggs too; `None`: as the species does.
    pub eggs: Option<bool>,
    /// A slider for the size of the balls changes the amount.
    pub balls: bool,
    /// That slider; empty: found by name.
    pub balls_param: String,
    /// Size sliders the wearer picked for the figure; the others are found by name.
    pub sliders: std::collections::BTreeMap<crate::shape::Part, String>,
    /// Only for the figure.
    pub build: crate::shape::Build,
    /// The figure's sizes go much further.
    pub hyper: bool,
    /// Holes that are a pussy although their name doesn't say so. For the stats and the figure; the pregnancy has its own picks.
    pub pussy: std::collections::BTreeSet<String>,
    /// Cocks the wearer says are always on or never, by name. Of the others the bridge notices it.
    pub cocks: std::collections::BTreeMap<String, Wear>,
    /// Shows the avatar's own model on the Body page, when there is one (`models.rs`).
    pub model: bool,
    /// The model moves and reacts to a touch. Only in the window.
    pub lively: bool,
}

/// Whether a cock on the avatar is on, in the wearer's words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Wear {
    On,
    Off,
}

impl Default for Body {
    fn default() -> Self {
        Self { name: String::new(), species: None, eggs: None, balls: true, balls_param: String::new(), sliders: Default::default(), build: Default::default(), hyper: false, pussy: Default::default(), cocks: Default::default(), model: true, lively: true }
    }
}

impl Body {
    /// One the wearer said is never on.
    pub fn without(&self, cock: &str) -> bool {
        self.cocks.get(cock) == Some(&Wear::Off)
    }

    pub fn kind(&self) -> Species {
        self.species.unwrap_or_default()
    }

    pub fn lays(&self, tune: &Tuning) -> bool {
        self.eggs.unwrap_or(tune.kind(self.kind()).eggs)
    }
}

/// How much the slider for the balls does: at 0 nothing, all the way up `most` times as much.
pub fn balls_factor(slider: Option<f32>, most: f64) -> f64 {
    1.0 + (most - 1.0) * f64::from(slider.filter(|v| v.is_finite()).unwrap_or(0.0).clamp(0.0, 1.0))
}

const GENITAL: &[&str] = &["penis", "cock", "dick", "shaft", "phall", "genital", "peen", "schlong", "dong", "sheath"];
const NOT_GENITAL: &[&str] = &["cockpit", "cocktail", "cockat", "cockroach", "dickens", "peeng"];
/// Words that make a knot something else.
const NOT_KNOT: &[&str] = &["hair", "tie", "rope", "bow", "bun", "shirt", "scarf", "ribbon", "band", "belt", "bandana", "prtl", "portal"];

const NAMES: &[(Species, &[&str])] = &[
    (Species::Humanoid, &["human", "humanoid"]),
    (Species::Canine, &["canine", "canid", "dog", "wolf", "fox", "husky", "werewolf", "hyena", "vulpine", "knot", "knotted"]),
    (Species::Feline, &["feline", "cat", "tiger", "lion", "leopard", "panther", "lynx", "barb", "barbs", "barbed"]),
    (Species::Equine, &["equine", "horse", "stallion", "zebra", "donkey", "unicorn", "flare", "flared", "medial"]),
    (Species::Bovine, &["bovine", "bull", "cow", "minotaur"]),
    (Species::Rabbit, &["rabbit", "bunny", "hare"]),
    (Species::Reptile, &["reptile", "reptilian", "lizard", "snake", "gecko", "crocodile", "kobold", "naga", "hemipenis", "hemipenes", "hemi"]),
    (Species::Dragon, &["dragon", "draconic", "drake", "wyvern"]),
    (Species::Avian, &["avian", "bird", "gryphon", "griffin", "avali"]),
    (Species::Aquatic, &["aquatic", "shark", "dolphin", "orca", "whale", "cetacean"]),
    (Species::Insectoid, &["insect", "insectoid", "bug", "bee", "wasp", "moth", "mantis", "ovipositor", "ovi"]),
    (Species::Robot, &["robot", "robotic", "synth", "synthetic", "protogen", "mecha", "mechanical", "cyborg", "android", "gynoid", "femban", "ban", "runa"]),
    (Species::Alien, &["alien", "xeno", "xenomorph", "tentacle", "tentacles"]),
    (Species::Demon, &["demon", "demonic", "incubus", "succubus", "imp"]),
    (Species::Slime, &["slime", "goo", "gooey"]),
];

/// Japanese words have no spaces between them.
const JAPANESE: &[(Species, &[&str])] = &[
    (Species::Canine, &["犬", "狼", "狐"]),
    (Species::Feline, &["猫", "虎"]),
    (Species::Equine, &["馬"]),
    (Species::Bovine, &["牛"]),
    (Species::Dragon, &["竜", "龍", "ドラゴン"]),
    (Species::Insectoid, &["虫", "産卵管"]),
    (Species::Robot, &["ロボ"]),
    (Species::Alien, &["触手"]),
    (Species::Slime, &["スライム"]),
];
const JAPANESE_GENITAL: &[&str] = &["ペニス", "ちんこ", "ちんぽ", "チンコ", "チンポ", "男性器"];
const JAPANESE_BALLS: &[&str] = &["睾丸", "金玉", "陰嚢"];

fn genital(word: &str) -> bool {
    GENITAL.iter().any(|g| word.starts_with(g)) && !NOT_GENITAL.iter().any(|n| word.starts_with(n))
}

/// The words of a name, with `horsecock` as `horse` and `cock`. The second: it is about a cock.
fn parts(name: &str) -> (Vec<String>, bool) {
    let mut out = Vec::new();
    let mut about = JAPANESE_GENITAL.iter().any(|g| name.contains(g));
    for w in words(name) {
        about |= genital(&w);
        match GENITAL.iter().find_map(|g| w.strip_suffix(g)).filter(|rest| !rest.is_empty()) {
            // `peacock` leaves nothing known, so it says nothing.
            Some(rest) if NAMES.iter().any(|(_, l)| l.contains(&rest)) => {
                about = true;
                out.push(rest.to_owned());
            }
            _ => out.push(w),
        }
    }
    (out, about)
}

fn named(name: &str, words: &[String]) -> Vec<Species> {
    let knot = !words.iter().any(|w| NOT_KNOT.contains(&w.as_str()));
    let has = |s: &str| words.iter().any(|w| w == s) && (knot || !s.starts_with("knot"));
    let known = NAMES.iter().filter(|(_, l)| l.iter().any(|s| has(s)));
    let japanese = JAPANESE.iter().filter(|(_, l)| l.iter().any(|s| name.contains(s)));
    let mut out: Vec<Species> = known.chain(japanese).map(|(s, _)| *s).collect();
    out.dedup();
    out
}

/// Parts that name a species by themselves, wherever they are.
fn telling(words: &[String]) -> bool {
    words.iter().any(|w| ["knot", "knotted", "ovipositor", "hemipenis", "hemipenes"].contains(&w.as_str()))
}

/// Something on the avatar that names a species.
#[derive(Debug, Clone, PartialEq)]
pub struct Hint {
    species: Species,
    /// The plug, parameter or avatar name that says so.
    from: String,
    weight: u8,
    /// An on/off parameter: worth more while on, and less while off.
    switch: bool,
}

impl Hint {
    pub fn is(&self, species: Species) -> bool {
        self.species == species
    }
}

const FROM_AVATAR: u8 = 1;
const OFF: u8 = 2;
const FROM_PARAM: u8 = 3;
const FROM_PLUG: u8 = 4;
const ON: u8 = 5;

/// Packs of cocks that say it with all their names together: the parameters that only they have.
const PACKS: &[(Species, &[&str])] = &[
    (Species::Equine, &["zquine_toggle_cock"]),
    (Species::Equine, &["EquineMember"]),
    (Species::Equine, &["MEAT_SCALE", "FLARE"]),
    (Species::Equine, &["ShaftErection", "FlareSize"]),
    (Species::Equine, &["DickState", "Chonker"]),
    (Species::Equine, &["HorseToggle", "Flare"]),
    (Species::Equine, &["TypeN_hors_tintin_SW"]),
    (Species::Equine, &["Equine Penis Menu/Toggle Penis"]),
    (Species::Aquatic, &["Slit Peen Menu/Toggle Penis"]),
    // Their dragon has the same names as their dog, so both are offered.
    (Species::Canine, &["ShaftErection", "HasPiercingLadder"]),
    (Species::Dragon, &["ShaftErection", "HasPiercingLadder"]),
    (Species::Demon, &["DemonPlug", "DemonDscale"]),
    (Species::Dragon, &["DragonPlug", "DragonDscale"]),
    (Species::Canine, &["MEAT_SCALE", "KNOT"]),
    (Species::Canine, &["ReduceSag", "CockScale"]),
    (Species::Canine, &["Knot_Toggle", "Sleeve_Toggle"]),
    (Species::Dragon, &["MEAT_SCALE", "BARB"]),
    (Species::Reptile, &["ShaftErection", "DualShaft"]),
];

/// What the avatar's plugs, parameters and name say. Sockets say nothing about the wearer's own.
pub fn hints<'a>(avatar: Option<&str>, plugs: impl Iterator<Item = &'a str>, params: impl Iterator<Item = (&'a str, ParamKind)>) -> Vec<Hint> {
    let params: Vec<_> = params.collect();
    let mut out = Vec::new();
    let mut add = |name: &str, list: Vec<Species>, weight, switch| {
        out.extend(list.into_iter().map(|species| Hint { species, from: name.to_owned(), weight, switch }));
    };
    for p in plugs {
        add(p, named(p, &parts(p).0), FROM_PLUG, false);
    }
    let has = |n: &str| params.iter().find(|(p, _)| crate::engine::plain(p) == n).map(|p| p.0);
    for (species, names) in PACKS {
        if let (true, Some(first)) = (names.iter().all(|n| has(n).is_some()), has(names[0])) {
            // In a bag of several, the one that is on.
            add(first, vec![*species], FROM_PARAM, names[0].ends_with("Plug"));
        }
    }
    for (p, kind) in params.iter().copied().filter(|(p, _)| !is_sps(p)) {
        let (words, about) = parts(p);
        if about || telling(&words) {
            add(p, named(p, &words), FROM_PARAM, kind == ParamKind::Bool);
        }
    }
    if let Some(a) = avatar {
        add(a, named(a, &parts(a).0), FROM_AVATAR, false);
    }
    out
}

/// The species to suggest now, each with what it was told from: every one the avatar has a part of, the
/// likeliest first. Its name counts only without any part.
pub fn suggest(hints: &[Hint], value: impl Fn(&str) -> Option<Value>) -> Vec<(Species, String)> {
    let weight = |h: &Hint| match h.switch {
        true if value(&h.from).is_some_and(|v| v.as_f32() != 0.0) => ON,
        true => OFF,
        false => h.weight,
    };
    let mut list: Vec<&Hint> = hints.iter().collect();
    list.sort_by_key(|h| std::cmp::Reverse(weight(h)));
    let parts = list.first().is_some_and(|h| h.weight > FROM_AVATAR);
    let mut out: Vec<(Species, String)> = Vec::new();
    for h in list.into_iter().filter(|h| !parts || h.weight > FROM_AVATAR) {
        if !out.iter().any(|o| o.0 == h.species) {
            out.push((h.species, h.from.clone()));
        }
    }
    out
}

/// The slider for the size of the balls, by name.
pub fn balls_slider<'a>(params: impl Iterator<Item = (&'a str, ParamKind)>) -> Option<String> {
    const SIZE: &[&str] = &["size", "scale", "slider", "big", "bigger", "grow", "growth", "volume"];
    const OTHER: &[&str] = &["hue", "color", "colour", "sway", "jiggle", "rotation", "physics", "gravity", "sat", "saturation", "brightness"];
    const BALLS: &[&str] = &["balls", "testicle", "testicles", "testes", "scrotum", "nutsack", "ballsack", "testicular", "testiclular"];
    let rate = |name: &str| {
        let words = words(name);
        let any = |l: &[&str]| words.iter().any(|w| l.contains(&w.as_str()));
        if is_sps(name) || any(OTHER) || PHYSBONE_SUFFIXES.iter().any(|s| name.ends_with(s)) {
            return None;
        }
        // `ballsize` and `BallsSize`.
        let joined = words.iter().any(|w| SIZE.iter().any(|s| w.strip_suffix(s).is_some_and(|b| b == "ball" || BALLS.contains(&b))));
        let sure = any(BALLS) || JAPANESE_BALLS.iter().any(|b| name.contains(b));
        // One ball without a size is a toy.
        if joined || ((sure || any(&["ball"])) && any(SIZE)) { Some(2) } else { sure.then_some(1) }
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

    fn all(avatar: &str, plugs: &[&str], params: &[(&str, bool)]) -> Vec<Species> {
        let h = hints(Some(avatar), plugs.iter().copied(), params.iter().map(|(n, _)| (*n, ParamKind::Bool)));
        suggest(&h, |n| params.iter().find(|p| p.0 == n).map(|p| Value::Bool(p.1))).into_iter().map(|s| s.0).collect()
    }

    /// The only one.
    fn told(avatar: &str, plugs: &[&str], params: &[(&str, bool)]) -> Option<Species> {
        let all = all(avatar, plugs, params);
        assert!(all.len() < 2, "{all:?}");
        all.first().copied()
    }

    #[test]
    fn a_part_tells_the_species() {
        for (plug, species) in [
            ("HorseCock", Species::Equine),
            ("horsecock", Species::Equine),
            ("Canine Penis", Species::Canine),
            ("Red Knot", Species::Canine),
            ("Barbed", Species::Feline),
            ("The Ovipositor", Species::Insectoid),
            ("Dragon_Dick", Species::Dragon),
            ("馬ペニス", Species::Equine),
        ] {
            assert_eq!(told("Me", &[plug], &[]), Some(species), "{plug}");
        }
        for plug in ["Wsome_Lollipop", "Penis", "Peacock", "Category"] {
            assert_eq!(told("Me", &[plug], &[]), None, "{plug}");
        }
    }

    #[test]
    fn other_parameters_need_a_cock_in_the_name() {
        assert_eq!(told("Me", &[], &[("Horse Mask", true), ("Hair/Knot", true), ("Cat Ears", true), ("Cockpit/Bird", true)]), None);
        assert_eq!(told("Me", &[], &[("Toggles/Horse_Penis", false)]), Some(Species::Equine));
        assert_eq!(told("Me", &[], &[("Knot", true)]), Some(Species::Canine));
        assert_eq!(told("Me", &[], &[("OGB/Orf/Horse/PenOthers", true)]), None, "a socket");
    }

    #[test]
    fn several_are_all_offered_and_the_one_that_is_on_is_first() {
        let menu = |horse, dog| all("Fox", &[], &[("Cock/Horse", horse), ("Cock/Dog", dog)]);
        assert_eq!(menu(false, false), [Species::Equine, Species::Canine], "but not the fox in the name twice");
        assert_eq!(menu(true, false), [Species::Equine, Species::Canine]);
        assert_eq!(menu(false, true), [Species::Canine, Species::Equine]);
        assert_eq!(all("Me", &["Knotted Horse", "Dragon"], &[]), [Species::Canine, Species::Equine, Species::Dragon]);
        assert_eq!(told("Blue Protogen", &[], &[("Hat", true)]), Some(Species::Robot), "the avatar's name is all there is");
        assert_eq!(told("Blue Protogen", &["Horse"], &[]), Some(Species::Equine));
    }

    #[test]
    fn packs_of_cocks_tell_the_species() {
        let is = |names: &[&str]| suggest(&hints(None, std::iter::empty(), names.iter().map(|n| (*n, ParamKind::Float))), |_| None).first().map(|s| s.0);
        assert_eq!(is(&["MEAT_SCALE", "ERECT", "FLARE"]), Some(Species::Equine));
        assert_eq!(is(&["MEAT_SCALE", "ERECT", "KNOT"]), Some(Species::Canine));
        assert_eq!(is(&["MEAT_SCALE", "ERECT", "BARB"]), Some(Species::Dragon));
        assert_eq!(is(&["ShaftErection", "DualShaft"]), Some(Species::Reptile));
        assert_eq!(is(&["MEAT_SCALE", "ERECT"]), None);
        assert_eq!(is(&["TypeN_hors_tintin_SW"]), Some(Species::Equine));
        assert_eq!(is(&["DraCanineNoKnot", "VF1_Equine Penis Menu/Toggle Penis"]), Some(Species::Equine));
        assert_eq!(is(&["CanineSheathPiss", "VF1_Slit Peen Menu/Toggle Penis"]), Some(Species::Aquatic));
        assert_eq!(all("Me", &[], &[("ShaftErection", true), ("HasPiercingLadder", false), ("KnotSize", true)]), [Species::Canine, Species::Dragon]);
        assert_eq!(all("Me", &["Dragon Penis"], &[("ShaftErection", true), ("HasPiercingLadder", false)]), [Species::Dragon, Species::Canine], "its plug says it");
        let bag = [("DemonPlug", false), ("DemonDscale", true), ("DragonPlug", true), ("DragonDscale", true)];
        assert_eq!(all("Me", &[], &bag), [Species::Dragon, Species::Demon]);
        assert_eq!(told("Me", &[], &[("PRTL Knot Lock", true)]), None, "a portal");
    }

    #[test]
    fn the_slider_for_the_balls() {
        let find = |l: &[&str]| balls_slider(l.iter().map(|n| (*n, ParamKind::Float)));
        assert_eq!(find(&["Balls_Hue", "Balls", "Cock/BallSize"]).as_deref(), Some("Cock/BallSize"));
        assert_eq!(find(&["ballsize"]).as_deref(), Some("ballsize"));
        assert_eq!(find(&["Balls"]).as_deref(), Some("Balls"));
        assert_eq!(find(&["Balls_Angle", "Ball", "Football", "BreastSize", "OGB/Pen/Balls/Size"]), None);
        assert_eq!(balls_slider([("BallSize", ParamKind::Bool)].into_iter()), None);
        assert_eq!([None, Some(0.5), Some(9.0), Some(f32::NAN)].map(|v| balls_factor(v, 3.0)), [1.0, 2.0, 3.0, 1.0]);
    }
}
