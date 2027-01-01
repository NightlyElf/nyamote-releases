//! The avatar's cock reacts to the wearer: it throbs when someone gets them close, and a condom fills up by how
//! much they come. Packs of many makers call these parts almost the same, so they are found by name.

use nyamote_protocol::prefabs::words;
use nyamote_protocol::rules::is_reserved;
use nyamote_protocol::value::{ParamKind, Value};
use nyamote_protocol::ParamInfo;
use serde::{Deserialize, Serialize};

use super::cum::plain;
use super::hold::Who;
use super::{is_blocked, Action, Engine, OscOut};

/// Close enough to throb, and not any more.
const CLOSE: f64 = 0.6;
const CALM: f64 = 0.4;
/// Seconds of someone at a usual pace until they are as close as it gets, and to calm down again.
const RISE: f64 = 180.0;
const FALL: f64 = 90.0;
/// The plug was in someone this long ago at most.
const STILL: i64 = 2_000;
/// How much of a condom fills in a second, and how often that is sent.
const FLOW: f64 = 0.1;
const FLOW_EVERY: i64 = 200;
/// Seconds of touch from soft to hard, and back again once nothing happened for a while.
const STIFFEN: f64 = 12.0;
const SOFTEN: f64 = 45.0;
const STAYS: i64 = 60_000;
/// After a finish it stays hard this long, if nobody goes on.
const STAYS_AFTER: i64 = 8_000;
/// Packs that are only soft or hard go over from here.
const HARD: f64 = 0.3;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CockReacts {
    /// Hard by itself while it is touched or used.
    pub hard: bool,
    /// Empty: found by name.
    pub hard_param: String,
    pub throb: bool,
    /// Empty: found by name.
    pub throb_param: String,
    pub condom: bool,
    /// What fills the condom; empty: found by name.
    pub condom_param: String,
    /// Usual loads until it is full, 1–20.
    pub loads: u8,
    /// The balls get smaller with each rope, and grow back while they rest.
    pub empty: bool,
    /// How big they still are then, in percent of the wearer's size, 0–90.
    pub empty_size: u8,
}

impl Default for CockReacts {
    fn default() -> Self {
        Self { hard: false, hard_param: String::new(), throb: false, throb_param: String::new(), condom: false, condom_param: String::new(), loads: 3, empty: false, empty_size: 0 }
    }
}

const COCK: &[&str] = &["cock", "dick", "penis", "shaft", "peen", "pp", "junk", "canine", "horse", "nchin", "tintin", "longdick", "smchin"];
const CUM: &[&str] = &["cum", "cumming", "cumshot", "ejaculate", "ejaculation", "coom", "jizz", "syasei", "shasei", "ej"];
const NO_THROB: &[&str] = &["sound", "sounds", "sfx", "trigger", "off", "tail", "ear", "height", "slow", "barbz"];
const NO_ERECT: &[&str] = &[
    "direction", "speed", "scale", "style", "menu", "lock", "command", "half", "set", "reset", "int", "sound", "sounds", "nipple", "nipples", "nip", "ear",
    "ears", "tail", "clit", "auto", "arousal", "deer", "off", "proxy", "smooth", "smoothed", "hat", "hair", "wand", "grabbed", "physbone", "zlock",
];

/// How a pack gets hard.
#[derive(Debug, Default, Clone, PartialEq)]
pub(super) struct Erect {
    pub name: String,
    /// In steps: what is soft, and what that is hard. None: a slider or a switch, up to 1.
    steps: Option<Steps>,
    /// With buttons: the one that makes it soft again.
    soften: Option<String>,
    /// That one is a switch: on is soft, and getting hard only starts from there.
    grows: Option<Grows>,
    /// Others that have to be on too, and those that keep it soft while they are on.
    with: Vec<String>,
    without: Vec<String>,
    /// This only lets it out: how hard it is comes from the arousal framework.
    arousal: bool,
}

/// A pack that plays getting hard by itself.
#[derive(Debug, Default, Clone, PartialEq)]
pub(super) struct Grows {
    /// The plug, which the pack switches off then.
    plug: Option<String>,
    /// It grows only while its button is held, and is done once that is let go: how long to hold it, in ms.
    held: Option<i64>,
}

type Steps = &'static [(f32, f32)];

impl Erect {
    fn by(name: &str) -> Self {
        Self { name: name.to_owned(), ..Self::default() }
    }
}

/// Packs whose name for it says little: the parameter, its kind, another one that they have too, and the steps.
type Pack = (&'static str, ParamKind, &'static str, Option<Steps>);
const EQUINE: Steps = &[(0.0, 3.0), (1.0, 3.0), (2.0, 3.0), (6.0, 7.0)];
const ERECT_PACKS: &[Pack] = &[
    ("HeftyBits/JunkState", ParamKind::Bool, "HeftyBits/JunkToggle", None),
    ("DickState", ParamKind::Int, "Chonker", Some(&[(0.0, 2.0), (1.0, 2.0), (3.0, 4.0)])),
    ("EM State", ParamKind::Int, "EquineMember", Some(EQUINE)),
    ("EquineMember State", ParamKind::Int, "EquineMember", Some(EQUINE)),
    // On is soft here.
    ("GetHard", ParamKind::Bool, "Cumming", Some(&[(1.0, 0.0)])),
    ("bokki_manual", ParamKind::Int, "tinact", Some(&[(0.0, 1.0)])),
    ("N_longdick_upcontrol", ParamKind::Float, "N_longdick_sw", None),
    ("HorseRadial", ParamKind::Float, "Horse/ShaftSize", None),
    // -1 is hidden: that stays. The other values are angles while it is hard, and from 0 it is a slider.
    ("zw_ris_pState", ParamKind::Float, "zw_ris_spsToggle", Some(&[(-0.2, -0.6), (-0.3, -0.6), (-0.4, -0.6), (-0.5, -0.6), (-0.7, -0.6)])),
    ("Dick", ParamKind::Float, "Dick Interaction", None),
    // The other one alone is only how stiff it hangs.
    ("penis.out", ParamKind::Bool, "penis.hard", None),
    // Its own touch sensor takes it half way, and never below that.
    ("humi/nsfw/dick/dick_status", ParamKind::Float, "humi/nsfw/dick/dick_toggle", None),
];

/// Sliders that say less, for when there is nothing else.
const ERECT_LAST: &[(&str, &str)] = &[("DemonAngle", "DemonThrob"), ("DragonAngle", "DragonThrob")];
/// A style, on from the start.
const NOT_ERECT: &[&str] = &["Erect1"];
/// Packs where that alone doesn't get it hard.
const BY_AROUSAL: &[&str] = &["GetHard"];

/// What our own avatar installer puts on a cock that can't do it.
const OURS: &str = "Nyamote/Cock/Hard";

/// Packs with buttons instead: what gets it hard, and what makes it soft again.
const ERECT_BUTTONS: &[(&str, &str)] = &[("Nchin_automatic_up", "Nchin_reset_chinchin")];
/// Packs that play getting hard once, from soft: what starts it, the switch for soft, and the plug.
const ERECT_GROWS: &[(&str, &str, &str, Option<i64>)] = &[("Cock_Erect", "Cock_Shrunk", "Cock_SPS", None), ("Knot_Erect", "Knot_Shrunk", "Knot_SPS", Some(40_000))];
/// How long such a button is held again when it wasn't enough.
const HOLD_MORE: i64 = 10_000;
/// Packs that go in steps, each with a switch: the last one alone does nothing.
const ERECT_WITH: &[(&str, &[&str])] = &[
    ("Erect", &["Tip", "HalfErect"]),
    ("penis.out", &["penis.hard"]),
    // The pack switches this on along with it, and leaves it on.
    ("zquine_erect", &["zquine_flaccid"]),
];
/// Switches that keep a pack soft.
const ERECT_WITHOUT: &[(&str, &[&str])] = &[("Erect", &["Resting", "Half mast"])];
/// A pack's own way of coming, where the name says little, and what is on the avatar with it.
const CUM_PACKS: &[(&str, ParamKind, &str)] = &[
    ("particle.state", ParamKind::Int, "penis.out"),
    ("zw_ris_twCToggle", ParamKind::Bool, "zw_ris_pState"),
    ("EFPenis/Cum_NotOrifice", ParamKind::Bool, "EFPenis/Erection"),
];
/// A condom that fills by a button: so many presses until it is full, each this long and this far apart.
const STAGES: f64 = 6.0;
const STAGE: i64 = 450;
const STAGE_EVERY: i64 = 1_250;
/// A button of ours is held this long.
const PRESS: i64 = 500;
/// The pack is done stopping after this long, and with getting hard after the other.
const SETTLE: i64 = 1_000;
const GROWN: i64 = 15_000;

/// What packs are called, by parameters that only they have.
const NAMES: &[(&str, &[&str])] = &[
    ("HeftyBits", &["HeftyBits/JunkState"]),
    ("Equine Member", &["EM State", "EquineMember"]),
    ("Equine Member", &["EquineMember State"]),
    ("BananaBread", &["Cock_SPS", "Cock_Shrunk"]),
    ("BananaMuffin", &["Cock_SPS", "Cock_Veins"]),
    ("Cinnamon Knot", &["Knot_SPS", "Knot_Shrunk"]),
    ("Bento DnB", &["DnB_Hardness"]),
    ("CC Horsecock", &["NSFW/Horsecock Menu/Toggle Junk"]),
    ("Heavy Homo", &["NSFW/Shmeat Menu/Toggle Junk"]),
    ("Weighty Wolf Cock", &["NSFW/Wolf Cock Menu/Toggle Junk"]),
    ("Hot Rod", &["GetHard", "NoSlosh"]),
    ("EFPenis", &["EFPenis/Erection"]),
    ("Hefty Horsin Hose", &["DickState", "Chonker"]),
    ("HorseCock", &["HorseToggle", "MuskDrips"]),
    ("humi", &["humi/nsfw/dick/dick_toggle"]),
    ("N式", &["Nchin_select_ONOFF"]),
    ("N式", &["Nchin_typeL_sw"]),
    ("N式", &["Nchin_ModelR_SW"]),
    ("N式", &["N_smchin_ONOFF"]),
    ("N式", &["N_longdick_sw"]),
    ("N式", &["TypeN_hors_tintin_SW"]),
    ("PsiCorpVR", &["ShaftErection", "ShaftSize", "Throbbing"]),
    ("Saintly Horse Meat", &["HorseRadial", "Horse/ShaftSize"]),
    ("Scarlett Hotdog", &["Dick", "Dick Interaction"]),
    ("Big bag of dicks", &["DemonDscale", "DragonDscale"]),
    ("Triple Thunder", &["TripleThunder"]),
    ("Penetrator Pack", &["FutaErect", "FutaScale"]),
    ("Wholesome Lollipop", &["WH Lollipop/Erection"]),
    ("WLK Meat", &["meat_enabled", "MEAT_SCALE"]),
    ("ZCanine", &["CockToggle", "ReduceSag"]),
    ("ZQuine", &["zquine_toggle_cock"]),
    ("Winterpaw", &["penis.out", "penis.hard"]),
    ("ZHomo", &["zhomo_toggle"]),
    ("Rock-it Shaft", &["zw_ris_pState"]),
    ("ZealotDKD", &["Slit Peen Menu/Toggle Penis"]),
    ("ZealotDKD", &["Equine Penis Menu/Toggle Penis"]),
    ("ZealotDKD", &["Werewolf Junk Menu/Toggle Junk"]),
];

/// The cock pack on this avatar, by its name if we know it.
pub(super) fn pack<'a>(params: impl Iterator<Item = &'a ParamInfo> + Clone) -> Option<&'static str> {
    let on: std::collections::HashSet<&str> = params.clone().map(|p| plain(&p.name)).collect();
    if let Some((name, _)) = NAMES.iter().find(|(_, all)| all.iter().all(|n| on.contains(n))) {
        return Some(name);
    }
    let p = parts(params.clone());
    (p.erect.is_some() || p.throb.is_some() || p.throb_speed.is_some() || p.fill.is_some()).then_some("Cock pack")
}

fn erect(all: &[(&str, ParamKind, Vec<String>)]) -> Option<Erect> {
    let named = |n: &str, k: Option<ParamKind>| all.iter().find(|p| plain(p.0) == n && k.is_none_or(|k| k == p.1));
    let bool = |n: &str| named(n, Some(ParamKind::Bool)).map(|p| p.0.to_owned());
    let with = |n: &str| {
        let all = ERECT_WITH.iter().find(|w| w.0 == plain(n)).and_then(|w| w.1.iter().map(|n| bool(n)).collect::<Option<Vec<_>>>());
        all.unwrap_or_default()
    };
    let without = |n: &str| ERECT_WITHOUT.iter().filter(|w| w.0 == plain(n)).flat_map(|w| w.1.iter().filter_map(|n| bool(n))).collect();
    if let Some((p, steps)) = ERECT_PACKS.iter().find_map(|(n, k, with, steps)| named(with, None).and(named(n, Some(*k))).map(|p| (p, *steps))) {
        return Some(Erect { steps, with: with(p.0), arousal: BY_AROUSAL.contains(&plain(p.0)), ..Erect::by(p.0) });
    }
    if let Some((up, down)) = ERECT_BUTTONS.iter().find_map(|(up, down)| Some((named(up, Some(ParamKind::Bool))?, named(down, Some(ParamKind::Bool))?))) {
        return Some(Erect { soften: Some(down.0.to_owned()), ..Erect::by(up.0) });
    }
    if let Some(e) = ERECT_GROWS.iter().find_map(|(up, soft, plug, held)| Some(Erect { soften: Some(bool(soft)?), grows: Some(Grows { plug: bool(plug), held: *held }), ..Erect::by(&bool(up)?) })) {
        return Some(e);
    }
    let of_cock = |w: &[String]| w.iter().any(|w| COCK.contains(&w.as_str()));
    let fits = |w: &[String]| {
        !w.iter().any(|w| NO_ERECT.contains(&w.as_str()))
            && (w.iter().any(|w| (w.contains("erect") && !w.contains("interect")) || w == "boner" || w == "bokki") || (w.iter().any(|w| w == "hard" || w == "hardness") && (of_cock(w) || w[0] == "dn")))
    };
    all.iter()
        .filter(|(n, k, w)| *k != ParamKind::Int && fits(w) && !NOT_ERECT.contains(&plain(n)))
        .min_by_key(|(n, k, w)| (*k != ParamKind::Float, !of_cock(w), w.len(), *n))
        .map(|(n, ..)| Erect { with: with(n), without: without(n), ..Erect::by(n) })
        .or_else(|| ERECT_LAST.iter().find_map(|(n, with)| named(with, None).and(named(n, Some(ParamKind::Float)))).map(|p| Erect::by(p.0)))
}

/// Packs with steps below zero have a slider from there.
fn slides(v: f32, float: bool) -> bool {
    float && v >= -0.1
}

/// A switch that is on while it does not throb.
fn stops_throb(name: &str) -> bool {
    plain(name) == "ThrobOff"
}

/// What a cock pack has, with the names as this avatar has them.
#[derive(Debug, Default, Clone, PartialEq)]
pub(super) struct Parts {
    pub erect: Option<Erect>,
    pub throb: Option<String>,
    /// How fast it throbs, for packs with a slider for that.
    pub throb_speed: Option<String>,
    /// Coming, without a condom and in one.
    pub cum: Option<String>,
    pub cum_in: Option<String>,
    /// The condom is worn.
    pub worn: Option<String>,
    pub fill: Option<(String, ParamKind)>,
    /// A switch for a condom that is more than half full.
    pub fill_more: Option<String>,
    /// The fill is a button that adds a bit, and this one empties it. The plug, which empties it too.
    pub fill_empty: Option<(String, Option<String>)>,
    /// Filling shows only while this is on.
    pub fill_on: Option<String>,
}

pub(super) fn parts<'a>(params: impl Iterator<Item = &'a ParamInfo> + Clone) -> Parts {
    let ours = params.clone().find(|p| p.kind == ParamKind::Float && p.access.writable() && plain(&p.name) == OURS).map(|p| Erect::by(&p.name));
    let all: Vec<(&str, ParamKind, Vec<String>)> =
        params.filter(|p| p.access.writable() && !is_reserved(&p.name)).map(|p| (p.name.as_str(), p.kind, words(plain(&p.name)))).collect();
    let has = |w: &[String], l: &[&str]| w.iter().any(|w| l.contains(&w.as_str()));
    let only = |w: &[String], l: &[&str]| w.iter().all(|w| l.contains(&w.as_str()));
    // VRCFury makes a name from the whole menu: what it is comes last.
    let last = |n: &str| words(plain(n).rsplit('/').next().unwrap_or(n));
    // The one about a cock first, then the shortest name.
    let best = |kind: ParamKind, fits: &dyn Fn(&str, &[String]) -> bool| {
        all.iter().filter(|(n, k, w)| *k == kind && fits(n, w)).min_by_key(|(n, _, w)| (!has(w, COCK), w.len(), *n)).map(|(n, ..)| (*n).to_owned())
    };
    let switch = |fits: &dyn Fn(&str, &[String]) -> bool| best(ParamKind::Bool, fits);
    let throbs = |_: &str, w: &[String]| {
        (w.iter().any(|w| w.contains("throb") && !w.contains("slow")) || (has(w, &["twitch", "twich"]) && has(w, COCK)))
            && !w.iter().any(|w| w.contains("throbs") || w.contains("arousal") || NO_THROB.contains(&w.as_str()))
    };
    let named = |n: &str, k: ParamKind| all.iter().find(|p| plain(p.0) == n && p.1 == k).map(|p| p.0.to_owned());
    let throb = switch(&throbs).or_else(|| all.iter().find(|p| p.1 == ParamKind::Bool && stops_throb(p.0)).map(|p| p.0.to_owned()));
    // `Cum` alone says little: only next to something else of a cock.
    let pack = throb.is_some() || all.iter().any(|(_, _, w)| has(w, &["erect", "erection", "bokki"]));
    let cums = |n: &str, w: &[String]| {
        let l = last(n);
        !has(w, &["sound", "sounds", "sfx", "condom", "mask", "mouth"])
            && has(&l, CUM)
            && (pack || has(w, COCK))
            && l.iter().all(|w| CUM.contains(&w.as_str()) || COCK.contains(&w.as_str()) || ["toggle", "effect", "fx", "model", "r", "sw", "type", "l", "n", "hors"].contains(&w.as_str()))
    };
    // Jizz is often only what is left on it.
    let mess = |n: &String| has(&last(n), &["jizz"]);
    let known = CUM_PACKS.iter().find_map(|(n, k, with)| all.iter().find(|p| plain(p.0) == *with).and(named(n, *k)));
    let cum = known.or_else(|| switch(&|n, w| cums(n, w) && !has(&last(n), &["jizz"]))).or_else(|| switch(&cums).filter(mess));
    let not = &["toggle", "empty", "drop", "hand", "prop", "more"];
    let worn = |n: &str, w: &[String]| only(w, &["condom", "toggle"]) && has(w, &["condom"]) || only(&last(n), &["condom", "toggle", "on"]) && has(&last(n), &["condom"]);
    let fill = all
        .iter()
        .map(|(n, k, _)| (*n, *k, last(n)))
        .filter(|(n, k, w)| *k != ParamKind::Int && has(w, &["condom"]) && has(w, &["fill"]) && !has(w, not) && !has(&words(n), &["prop"]))
        .min_by_key(|(n, k, _)| (*k != ParamKind::Float, *n))
        .map(|(n, k, _)| (n.to_owned(), k));
    let bool_fill = matches!(fill, Some((_, ParamKind::Bool)));
    Parts {
        erect: ours.or_else(|| erect(&all)),
        throb_speed: best(ParamKind::Float, &throbs).filter(|_| throb.is_none()),
        cum,
        cum_in: switch(&|n, _| has(&last(n), &["condom"]) && has(&last(n), CUM)),
        worn: switch(&worn),
        fill,
        fill_more: switch(&|n, _| bool_fill && ["condom", "fill", "more"].iter().all(|w| has(&last(n), &[w]))),
        fill_empty: named("Condom_Fill_Empty", ParamKind::Bool).filter(|_| bool_fill).map(|n| (n, named("Knot_SPS", ParamKind::Bool))),
        fill_on: switch(&|n, _| has(&last(n), &["condom"]) && has(&last(n), &["fill"]) && has(&last(n), &["toggle"])),
        throb,
    }
}

/// One condom, on one avatar.
#[derive(Debug, Clone)]
struct Fill {
    avatar: String,
    /// Where it goes, and how far it is.
    to: f64,
    is: f64,
    at: i64,
    /// The button that adds a bit is down.
    down: bool,
}

#[derive(Debug, Default)]
pub(super) struct React {
    pub parts: Parts,
    /// How close the wearer is, 0 to 1. A guess.
    pub close: f64,
    /// They finished: no throbbing until they get close again, wherever an avatar leaves its own level.
    pub spent: bool,
    /// What we switched on, and where.
    ours: Option<(String, String)>,
    /// They switched it off themself: not again until they calmed down.
    enough: bool,
    fill: Option<Fill>,
    at: i64,
    /// How hard, 0 to 1, and when something last made it so.
    stiff: f64,
    stirred: Option<i64>,
    /// The wearer made it softer themself: not again until it went down.
    leave: bool,
    held_at: i64,
    /// We got it hard with a button, on this avatar.
    raised: Option<String>,
    /// What we switch later, on which avatar, to what and when: a button we hold goes off again.
    later: Vec<(String, String, bool, i64)>,
    /// When a pack is done with the last of those.
    settled: Option<i64>,
    /// The plug was on when we made it soft.
    plug: bool,
}

impl Engine {
    /// Our own change. VRChat's echo of it is then none.
    pub(super) fn own_set(&mut self, out: &mut Vec<Action>, name: &str, value: Value) {
        if self.kept_for_later(name, value) {
            return;
        }
        let Some(a) = self.avatar.as_mut().filter(|a| a.params.contains_key(name)) else { return };
        a.values.insert(name.to_owned(), value);
        out.push(Action::Osc(OscOut::Param { name: name.to_owned(), value }));
        if !is_blocked(name, &self.extra_blocklist) && !self.suppressed.contains(name) {
            self.pending.insert(name.to_owned(), value);
        }
    }

    fn is_on(&self, name: &str) -> bool {
        self.avatar_value(name).is_some_and(|v| v.as_f32() > 0.5)
    }

    fn throbs(&self, name: &str) -> bool {
        self.is_on(name) != stops_throb(name)
    }

    pub(super) fn refresh_react(&mut self) {
        let s = &self.integ.settings.adult.sps;
        let mut found = Parts::default();
        if let Some(a) = self.avatar.as_ref().filter(|_| self.sps_cock()) {
            found = parts(a.params.values());
            let named = |n: &str| a.params.get(n).or_else(|| a.params.values().find(|p| plain(&p.name) == plain(n))).filter(|p| p.access.writable() && !is_reserved(&p.name));
            if !s.reacts.throb_param.trim().is_empty() {
                let own = named(s.reacts.throb_param.trim());
                let of = |k| own.filter(|p| p.kind == k).map(|p| p.name.clone());
                (found.throb, found.throb_speed) = (of(ParamKind::Bool), of(ParamKind::Float));
            }
            if !s.reacts.hard_param.trim().is_empty() {
                found.erect = named(s.reacts.hard_param.trim()).filter(|p| p.kind != ParamKind::Int).map(|p| Erect::by(&p.name));
            }
            // The Z Arousal Framework gets it hard itself, and Arousal here works with it.
            if self.integ.settings.adult.arousal.enabled && a.params.keys().any(|n| plain(n).eq_ignore_ascii_case("ZArousal")) && s.reacts.hard_param.trim().is_empty() && !found.erect.as_ref().is_some_and(|e| e.arousal) {
                found.erect = None;
            }
            if !s.reacts.condom_param.trim().is_empty() {
                found.fill = named(s.reacts.condom_param.trim()).filter(|p| p.kind != ParamKind::Int).map(|p| (p.name.clone(), p.kind));
            }
        }
        self.react.parts = found;
    }

    /// A condom is on, and we fill it.
    pub(super) fn fills(&self) -> bool {
        let p = &self.react.parts;
        self.sps_cock() && self.integ.settings.adult.sps.reacts.condom && p.fill.is_some() && p.worn.as_ref().is_some_and(|w| self.is_on(w))
    }

    /// The toggle for coming in a condom, while one is on.
    pub(super) fn cum_inside(&self) -> Option<String> {
        let p = &self.react.parts;
        p.cum_in.clone().filter(|_| !self.cum_none() && p.worn.as_ref().is_some_and(|w| self.is_on(w)))
    }

    /// The wearer finished, with this much.
    pub(super) fn react_came(&mut self, ml: f64) {
        (self.react.close, self.react.spent) = (0.0, true);
        self.react.stirred = self.react.stirred.map(|t| t.min(self.react.at - STAYS + STAYS_AFTER));
        let reacts = &self.integ.settings.adult.sps.reacts;
        // Without a toggle for the condom it is always on.
        let worn = self.react.parts.worn.as_ref().is_none_or(|w| self.is_on(w));
        let (Some((name, _)), Some(a), true) = (&self.react.parts.fill, &self.avatar, reacts.condom && worn) else { return };
        if self.safe_mode || self.safety != 0 || !ml.is_finite() {
            return;
        }
        // One time of someone 1.6 m tall.
        let more = ml.max(0.0) / (self.tune().ml * f64::from(reacts.loads.clamp(1, 20)));
        let is = f64::from(a.values.get(name).map_or(0.0, |v| v.as_f32())).clamp(0.0, 1.0);
        let f = self.react.fill.take().filter(|f| f.avatar == a.id).unwrap_or(Fill { avatar: a.id.clone(), to: is, is, at: 0, down: false });
        self.react.fill = Some(Fill { to: (f.to + more).min(1.0), ..f });
    }

    /// Called every ~50 ms.
    pub(super) fn react_tick(&mut self, out: &mut Vec<Action>, now: i64) {
        let gap = (now - self.react.at).clamp(0, 1000);
        self.react.at = now;
        let stop = self.safe_mode || self.safety != 0 || !self.sps_cock();
        let busy = self.cum.plug_at().is_some_and(|t| now - t <= STILL);
        let secs = gap as f64 / 1000.0;
        let pace = f64::from(self.sps.pace(now).min(120));
        // An avatar that keeps this itself knows better than our guess.
        let known = self.aroused().map(f64::from);
        let r = &mut self.react;
        let close = known.unwrap_or((r.close + if busy { secs * (0.25 + pace / 60.0 * 0.75) / RISE } else { -secs / FALL }).clamp(0.0, 1.0));
        r.spent &= close >= CLOSE;
        r.close = if r.spent { 0.0 } else { close };
        if self.rehearse_throb() {
            (self.react.close, self.react.spent, self.react.enough) = (1.0, false, false);
        }

        // Throbbing.
        let id = self.avatar.as_ref().map(|a| a.id.clone());
        if let Some((avatar, name)) = self.react.ours.clone() {
            if id.as_ref() != Some(&avatar) {
                self.react.ours = None;
            } else if !self.throbs(&name) {
                (self.react.ours, self.react.enough) = (None, true);
            } else if stop || self.react.close < CALM || !self.integ.settings.adult.sps.reacts.throb || self.react.parts.throb.as_ref() != Some(&name) {
                self.throb_end(out);
            }
        } else if !stop && self.integ.settings.adult.sps.reacts.throb && self.react.close >= CLOSE && !self.react.enough {
            if let (Some(name), Some(id)) = (self.react.parts.throb.clone().filter(|n| !self.throbs(n)), id) {
                self.own_set(out, &name, Value::Bool(!stops_throb(&name)));
                self.react.ours = Some((id, name));
            }
        }
        if self.react.close < CALM {
            self.react.enough = false;
        }
        self.react_fill(out, now, stop);
        self.react_hold(out, now, secs, stop);
    }

    /// The strongest toy that a viewer runs. A buzz of our own, for a word or a treat, is none.
    pub(super) fn viewer_toys(&self) -> f32 {
        self.integ.toy_levels.iter().filter(|(k, l)| !self.kink_runs(k, **l)).map(|(_, l)| *l).fold(0.0, f32::max)
    }

    /// Someone touches or uses the wearer, or a viewer runs a toy.
    pub(super) fn stirs(&self, now: i64) -> bool {
        let used = |t: Option<i64>| t.is_some_and(|t| now - t <= STILL);
        let touch = |n: &str| (n.starts_with("OGB/Pen/") || n.starts_with("VFH/Zone/Pen/")) && ["/TouchOthers", "/TouchSelf", "/FrotOthers"].iter().any(|e| n.ends_with(e));
        used(self.cum.plug_at())
            || self.rehearse_touch()
            || self.sps.tracker_depth() > 0.0
            || self.viewer_toys() > 0.0
            || self.avatar.as_ref().is_some_and(|a| a.values.iter().any(|(n, v)| v.as_f32() > 0.0 && touch(n)))
    }

    /// Getting hard, and throbbing faster: sliders that go back to the wearer's own.
    fn react_hold(&mut self, out: &mut Vec<Action>, now: i64, secs: f64, stop: bool) {
        if self.stirs(now) {
            self.react.stirred = Some(now);
        }
        let (cfg, stirs) = (self.integ.settings.adult.sps.reacts.clone(), self.stirs(now));
        let r = &mut self.react;
        if stirs {
            r.stiff += secs / STIFFEN;
        } else if r.stirred.is_none_or(|t| now - t > STAYS) {
            r.stiff -= secs / SOFTEN;
        }
        r.stiff = r.stiff.clamp(0.0, 1.0);
        r.leave &= r.stiff > 0.0;
        let hard = cfg.hard && !stop && !r.leave && r.stiff > 0.0;
        self.react_buttons(out, now, hard, stop);
        let r = &mut self.react;
        let erect = r.parts.erect.clone().filter(|e| hard && e.soften.is_none());
        let speed = r.parts.throb_speed.clone().filter(|_| cfg.throb && !stop && r.close > CALM);
        // While something else here holds it, it is theirs: two that both set it would never stop.
        let with: Vec<String> = erect.iter().flat_map(|e| e.with.iter().chain(&e.without).cloned()).collect();
        let theirs: Vec<String> = [&self.react.parts.erect.as_ref().map(|e| e.name.clone()), &self.react.parts.throb_speed].into_iter().flatten().filter(|n| self.kink_holds(n) || self.vore_holds(n)).cloned().collect();
        let (erect, speed) = (erect.filter(|e| !theirs.contains(&e.name)), speed.filter(|n| !theirs.contains(n)));
        let (r, holds) = (&mut self.react, &mut self.holds);
        let Some(a) = self.avatar.as_mut() else { return };
        let back = holds.back(Who::React, a, out, |n| !theirs.iter().any(|t| t == n) && erect.as_ref().is_none_or(|e| e.name != n) && speed.as_deref() != Some(n) && !with.iter().any(|w| w == n));
        if (0..FLOW_EVERY).contains(&(now - r.held_at)) {
            return self.tell_server(back);
        }
        r.held_at = now;
        let (stiff, close) = (r.stiff, r.close);
        if let Some(e) = erect {
            for n in &e.with {
                holds.set(Who::React, a, out, n, |own| own.max(stiff as f32), now);
            }
            for n in &e.without {
                holds.set(Who::React, a, out, n, |own| if stiff > 0.5 { 0.0 } else { own }, now);
            }
            let float = a.params.get(&e.name).is_some_and(|p| p.kind == ParamKind::Float);
            holds.set(Who::React, a, out, &e.name, |own| match e.steps {
                Some(_) if slides(own, float) => own.max(stiff as f32),
                Some(steps) => steps.iter().find(|s| stiff >= HARD && (s.0 - own).abs() < 0.02).map_or(own, |s| s.1),
                // Never softer than they have it. A switch goes over half way.
                None => own.max(stiff as f32),
            }, now);
        }
        if let Some(n) = speed {
            holds.set(Who::React, a, out, &n, |own| own + (1.0 - own) * ((close - CALM) / (1.0 - CALM)) as f32, now);
        }
        self.tell_server(back);
    }

    /// Packs with one button to get hard and one to get soft again.
    fn react_buttons(&mut self, out: &mut Vec<Action>, now: i64, hard: bool, stop: bool) {
        self.react_later(out, now);
        let Some(a) = self.avatar.as_ref().map(|a| a.id.clone()) else { return };
        let Some(e) = self.react.parts.erect.clone() else { return };
        let Some(down) = e.soften else { return };
        self.react.raised.take_if(|r| *r != a);
        let raised = self.react.raised.is_some();
        let raise = !raised && hard && self.react.stiff >= HARD && !self.kink_holds(&e.name) && !self.vore_holds(&e.name);
        if let Some(Grows { plug, held }) = e.grows {
            let waits = self.react.later.iter().any(|l| l.1 == e.name || l.1 == down);
            // Only from soft. And soft takes the condom off: that stays on, with what is in it.
            if raise && self.is_on(&down) && !waits {
                self.own_set(out, &e.name, Value::Bool(true));
                self.react.raised = Some(a.clone());
                if let Some(ms) = held {
                    self.react.later.push((a.clone(), e.name.clone(), false, now + ms));
                }
                let grown = held.map_or(GROWN, |ms| ms + SETTLE);
                if let Some(p) = plug.filter(|_| std::mem::take(&mut self.react.plug)) {
                    self.react.later.push((a, p, true, now + grown));
                }
            } else if let (Some(_), true, true, false) = (held, raised && hard, self.is_on(&down), waits) {
                // Let go for a moment, and still soft: a slow computer needs longer.
                if !self.is_on(&e.name) && self.react.settled.is_some_and(|t| now >= t) {
                    self.own_set(out, &e.name, Value::Bool(true));
                    self.react.later.push((a, e.name, false, now + HOLD_MORE));
                }
            } else if raised && !hard && (stop || !self.react.parts.worn.as_ref().is_some_and(|w| self.is_on(w))) {
                self.shrink(out, &a, &e.name, &down, plug.as_deref());
                self.react.later.push((a, down, true, now + SETTLE));
            }
            return;
        }
        let press = if raise { e.name } else if raised && !hard { down } else { return };
        // One after the other: both at once would go back and forth.
        if self.react.later.is_empty() {
            self.react.raised = hard.then(|| a.clone());
            self.own_set(out, &press, Value::Bool(true));
            self.react.later.push((a, press, false, now + PRESS));
        }
    }

    /// Stop getting hard, before the switch for soft goes on.
    fn shrink(&mut self, out: &mut Vec<Action>, avatar: &str, up: &str, down: &str, plug: Option<&str>) {
        self.react.raised = None;
        let waits = plug.is_some_and(|p| self.react.later.iter().any(|l| l.0 == avatar && l.1 == p));
        self.react.later.retain(|l| l.0 != avatar || (l.1 != up && l.1 != down && plug != Some(l.1.as_str())));
        self.react.plug = waits || plug.is_some_and(|p| self.is_on(p));
        if self.is_on(up) {
            self.own_set(out, up, Value::Bool(false));
        }
    }

    /// Switch what is due.
    fn react_later(&mut self, out: &mut Vec<Action>, now: i64) {
        let (due, stays) = std::mem::take(&mut self.react.later).into_iter().partition::<Vec<_>, _>(|l| now >= l.3);
        self.react.later = stays;
        for (avatar, name, on, _) in due {
            self.react.settled = Some(now.saturating_add(SETTLE));
            if self.avatar.as_ref().is_some_and(|a| a.id == avatar) {
                self.own_set(out, &name, Value::Bool(on));
            }
        }
    }

    /// Z Arousal gets this avatar hard, and nothing else does, or not alone: it hears that they are touched.
    pub(super) fn hard_by_arousal(&self) -> bool {
        let r = &self.integ.settings.adult.sps.reacts;
        r.hard && r.hard_param.trim().is_empty() && self.react.parts.erect.as_ref().is_none_or(|e| e.arousal) && self.sps_cock()
    }

    /// A value from VRChat of something held here.
    pub(super) fn react_param(&mut self, name: &str, value: Value, top: Option<Who>, theirs: bool) -> bool {
        // The wearer pressed the button themself.
        if value.as_f32() > 0.5 && self.react.raised.is_some() && self.react.parts.erect.as_ref().is_some_and(|e| e.soften.as_deref() == Some(name)) && !self.react.later.iter().any(|l| l.1 == name) {
            (self.react.raised, self.react.leave) = (None, true);
        }
        let Some(a) = self.avatar.as_ref().filter(|_| top == Some(Who::React)) else { return false };
        let is = a.values.get(name).map_or(0.0, |v| v.as_f32());
        let erect = self.react.parts.erect.as_ref();
        let (v, float) = (value.as_f32(), matches!(value, Value::Float(_)));
        // One that keeps it soft, switched on again.
        let blocks = erect.is_some_and(|e| e.without.iter().any(|n| n == name)) && v > 0.5;
        let steps = erect.filter(|e| e.name == name).and_then(|e| e.steps).filter(|_| !slides(v, float));
        let softer = blocks || steps.map_or(v < is, |s| s.iter().any(|s| (s.0 - v).abs() < 0.02));
        if theirs && softer {
            self.react.leave = true;
        }
        true
    }

    /// A viewer moves something held here: it goes there afterwards, or now when that is more.
    pub(super) fn react_viewer(&mut self, name: &str, value: Value) -> bool {
        let Some(a) = self.avatar.as_ref().filter(|a| self.holds.top(a, name) == Some(Who::React)) else { return false };
        let Some(kind) = a.params.get(name).map(|p| p.kind) else { return false };
        self.holds.choose(a, name, value.coerce(kind).sanitized());
        true
    }

    /// Values we changed, for the panels.
    pub(super) fn tell_server(&mut self, values: Vec<(String, Value)>) {
        for (name, value) in values {
            if !is_blocked(&name, &self.extra_blocklist) && !self.suppressed.contains(&name) {
                self.pending.insert(name, value);
            }
        }
    }

    fn react_fill(&mut self, out: &mut Vec<Action>, now: i64, stop: bool) {
        let Some(mut f) = self.react.fill.take() else { return };
        let here = self.avatar.as_ref().is_some_and(|a| a.id == f.avatar) && self.integ.settings.adult.sps.reacts.condom;
        // Another avatar, or switched off: it stays as it is.
        let Some((name, kind)) = self.react.parts.fill.clone().filter(|_| here) else { return };
        // It came off: the next one is empty.
        if self.react.parts.worn.as_ref().is_some_and(|w| !self.is_on(w)) {
            self.own_set(out, &name, if kind == ParamKind::Bool { Value::Bool(false) } else { Value::Float(0.0) });
            if let Some(more) = self.react.parts.fill_more.clone().filter(|n| self.is_on(n)) {
                self.own_set(out, &more, Value::Bool(false));
            }
            if let Some((empty, _)) = self.react.parts.fill_empty.clone() {
                self.own_set(out, &empty, Value::Bool(true));
                self.react.later.push((f.avatar, empty, false, now + PRESS));
            }
            return;
        }
        if let Some((_, plug)) = self.react.parts.fill_empty.clone() {
            self.fill_stage(out, &mut f, &name, plug, now, stop);
            self.react.fill = Some(f);
            return;
        }
        let gap = now - f.at;
        if !stop && gap >= FLOW_EVERY && f.is < f.to {
            if let Some(on) = self.react.parts.fill_on.clone().filter(|n| !self.is_on(n)) {
                self.own_set(out, &on, Value::Bool(true));
            }
            f.is = (f.is + FLOW * gap.min(1000) as f64 / 1000.0).min(f.to);
            f.at = now;
            let value = if kind == ParamKind::Bool { Value::Bool(true) } else { Value::Float((f.is * 1000.0).round() as f32 / 1000.0) };
            if self.avatar_value(&name) != Some(value) {
                self.own_set(out, &name, value);
            }
            if let Some(more) = self.react.parts.fill_more.clone().filter(|n| f.is > 0.5 && !self.is_on(n)) {
                self.own_set(out, &more, Value::Bool(true));
            }
        }
        self.react.fill = Some(f);
    }

    /// A short press for each bit. The plug empties it: then it waits, and fills again after.
    fn fill_stage(&mut self, out: &mut Vec<Action>, f: &mut Fill, name: &str, plug: Option<String>, now: i64, stop: bool) {
        let plugged = plug.is_some_and(|p| self.is_on(&p));
        if f.down && (stop || plugged || now - f.at >= STAGE) {
            f.down = false;
            self.own_set(out, name, Value::Bool(false));
        }
        if plugged {
            f.is = 0.0;
        } else if !stop && now - f.at >= STAGE_EVERY && (f.is * STAGES).round() < (f.to * STAGES).round() {
            (f.is, f.at, f.down) = (f.is + 1.0 / STAGES, now, true);
            self.own_set(out, name, Value::Bool(true));
        }
    }

    /// Switch off what we switched on.
    pub fn react_end(&mut self, out: &mut Vec<Action>) {
        self.throb_end(out);
        self.react_later(out, i64::MAX);
        if let (true, Some((name, _))) = (self.react.fill.as_mut().is_some_and(|f| std::mem::take(&mut f.down)), self.react.parts.fill.clone()) {
            self.own_set(out, &name, Value::Bool(false));
        }
        let grown = self.react.parts.erect.clone().filter(|e| e.grows.is_some()).zip(self.react.raised.clone());
        if let Some((e, a)) = grown.filter(|(_, a)| self.avatar.as_ref().is_some_and(|b| b.id == *a)) {
            let down = e.soften.unwrap_or_default();
            self.shrink(out, &a, &e.name, &down, None);
            self.own_set(out, &down, Value::Bool(true));
        }
        if let Some(a) = self.avatar.as_mut() {
            self.holds.back(Who::React, a, out, |_| true);
        }
    }

    /// Soft again at once, as if nobody had touched them.
    pub(super) fn react_rest(&mut self) {
        (self.react.stiff, self.react.stirred, self.react.leave) = (0.0, None, false);
    }

    /// The condom is what it was; or it came off now, and empties.
    pub(super) fn react_unfill(&mut self, out: &mut Vec<Action>, off: bool) {
        if off {
            self.react_fill(out, self.react.at, false);
        }
        self.react.fill = None;
    }

    fn throb_end(&mut self, out: &mut Vec<Action>) {
        let Some((avatar, name)) = self.react.ours.take() else { return };
        if self.avatar.as_ref().is_some_and(|a| a.id == avatar) {
            self.own_set(out, &name, Value::Bool(stops_throb(&name)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{desc_with, male, ready};
    use super::*;
    use crate::integrations::IntegrationSettings;
    use ParamKind::{Bool, Float};

    const PLUG: &str = "OGB/Pen/P/PenOthers";
    /// As a cock pack calls them.
    const PACK: &[(&str, ParamKind)] = &[
        (PLUG, Float), ("Cock_Cum", Bool), ("Cock_Throb", Bool), ("Cock_Drip", Bool), ("Cock_Size", Float), ("Condom_Toggle", Bool), ("Condom_Cum", Bool),
        ("Condom_Fill", Float), ("Condom_Fill_Toggle", Bool), ("Condom_Hue", Float),
    ];

    struct Rig {
        e: Engine,
        now: i64,
    }

    impl Rig {
        fn new(names: &[(&str, ParamKind)]) -> Self {
            let mut s = IntegrationSettings::default();
            let sps = &mut s.adult.sps;
            (sps.enabled, sps.recover, sps.reacts.throb, sps.reacts.condom, sps.effect.on, sps.effect.voice) = (true, false, true, true, true, true);
            male(&mut s);
            let mut e = ready();
            e.set_integrations(s);
            e.on_avatar(desc_with(names));
            let mut r = Self { e, now: 1_790_000_000_000 };
            r.run(6);
            r
        }

        fn run(&mut self, secs: i64) -> Vec<(String, f32)> {
            let mut out = Vec::new();
            for _ in 0..secs * 20 {
                self.now += 50;
                out.extend(self.e.sps_tick(self.now).0);
            }
            sent(out)
        }

        fn came(&mut self, ml: f64) -> Vec<(String, f32)> {
            let mut out = Vec::new();
            self.e.cum_start(&mut out, true, false, None);
            self.e.react_came(ml);
            let mut all = sent(out);
            all.extend(self.run(20));
            all
        }

        /// In someone, moving.
        fn use_it(&mut self, secs: i64) -> Vec<(String, f32)> {
            (0..secs)
                .flat_map(|n| {
                    self.e.on_param(PLUG, Value::Float(if n % 2 == 0 { 0.8 } else { 0.3 }));
                    self.run(1)
                })
                .collect()
        }

        fn is(&self, name: &str) -> f32 {
            self.e.avatar_value(name).unwrap().as_f32()
        }
    }

    fn sent(out: Vec<Action>) -> Vec<(String, f32)> {
        out.into_iter().filter_map(|a| match a { Action::Osc(OscOut::Param { name, value }) => Some((name, value.as_f32())), _ => None }).collect()
    }

    fn only(l: &[(String, f32)], name: &str) -> Vec<f32> {
        l.iter().filter(|(n, _)| n == name).map(|(_, v)| *v).collect()
    }

    fn of(names: &[(&str, ParamKind)]) -> Parts {
        parts(desc_with(names).params.iter())
    }

    #[test]
    fn finds_the_parts_of_a_pack_and_nothing_else() {
        let p = of(PACK);
        assert_eq!((p.throb.as_deref(), p.cum.as_deref(), p.cum_in.as_deref(), p.worn.as_deref()), (Some("Cock_Throb"), Some("Cock_Cum"), Some("Condom_Cum"), Some("Condom_Toggle")));
        assert_eq!((p.fill, p.fill_on.as_deref()), (Some(("Condom_Fill".into(), Float)), Some("Condom_Fill_Toggle")));
        let p = of(&[("Condom_Fill", Bool), ("Condom_Fill_Empty", Bool), ("Knot_Throb", Bool)]);
        assert_eq!((p.throb.as_deref(), p.fill), (Some("Knot_Throb"), Some(("Condom_Fill".into(), Bool))));
        for yes in ["WH Lollipop/Throbbing", "PP Throb", "DickThrob", "PenisThrob", "cock_throb", "cock_twich", "humi/nsfw/body/throb_control"] {
            assert_eq!(of(&[(yes, Bool)]).throb.as_deref(), Some(yes));
        }
        let none = ["throbsound", "ThrobSounds", "tail_throb", "NSFW/SFX/Throb/1", "ear_twitch", "CumCover", "CumOff", "MouthCum", "Cum", "Override Cumming", "Cumslut", "HorseCumSounds", "Lifejacket"];
        assert_eq!(of(&none.map(|n| (n, Bool))), Parts::default());
        assert_eq!(of(&[("Cum", Bool), ("Throb", Bool)]).cum.as_deref(), Some("Cum"));
    }

    #[test]
    fn throbs_when_close_and_stops_after() {
        let mut r = Rig::new(PACK);
        assert!(only(&r.use_it(30), "Cock_Throb").is_empty());
        assert_eq!(only(&r.use_it(400), "Cock_Throb"), [1.0]);
        r.e.on_param(PLUG, Value::Float(0.0));
        assert_eq!(only(&r.came(125.0), "Cock_Throb"), [0.0]);
    }

    #[test]
    fn throbbing_ends_with_safety_and_leaves_the_wearers_choice_alone() {
        let mut r = Rig::new(PACK);
        r.use_it(430);
        r.e.set_safe_mode(true);
        assert_eq!(only(&r.use_it(1), "Cock_Throb"), [0.0]);
        assert!(r.use_it(60).is_empty());
        r.e.set_safe_mode(false);
        assert_eq!(only(&r.use_it(5), "Cock_Throb"), [1.0]);
        // They switch it off themself.
        r.e.on_param("Cock_Throb", Value::Bool(false));
        assert!(only(&r.use_it(60), "Cock_Throb").is_empty());
        // On by their own hand: never switched off.
        r.e.on_param("Cock_Throb", Value::Bool(true));
        r.e.on_param(PLUG, Value::Float(0.0));
        assert!(only(&r.run(200), "Cock_Throb").is_empty());
    }

    #[test]
    fn a_condom_fills_by_how_much_and_the_next_one_is_empty() {
        let mut r = Rig::new(PACK);
        assert_eq!(only(&r.came(125.0), "Cock_Cum"), [1.0, 0.0], "without one, the usual effect");
        assert_eq!(r.is("Condom_Fill"), 0.0);
        r.run(60);
        r.e.on_param("Condom_Toggle", Value::Bool(true));
        let out = r.came(125.0);
        assert!(only(&out, "Cock_Cum").is_empty() && only(&out, "Condom_Cum").is_empty(), "both would empty it: {out:?}");
        assert_eq!(only(&out, "Condom_Fill_Toggle"), [1.0]);
        assert!((r.is("Condom_Fill") - 1.0 / 3.0).abs() < 0.01);
        assert!(only(&out, "Condom_Fill").windows(2).all(|w| w[0] < w[1] && w[1] - w[0] < 0.05), "slowly");
        r.came(5_000.0);
        assert_eq!(r.is("Condom_Fill"), 1.0, "never more than full");
        r.e.on_param("Condom_Toggle", Value::Bool(false));
        assert_eq!(only(&r.run(1), "Condom_Fill"), [0.0]);
        r.e.on_param("Condom_Toggle", Value::Bool(true));
        r.came(125.0);
        assert!((r.is("Condom_Fill") - 1.0 / 3.0).abs() < 0.01);
    }

    #[test]
    fn a_condom_fills_nothing_in_safety_mode_or_while_off() {
        let mut r = Rig::new(PACK);
        r.e.on_param("Condom_Toggle", Value::Bool(true));
        r.e.set_safe_mode(true);
        assert!(only(&r.came(500.0), "Condom_Fill").is_empty());
        r.e.set_safe_mode(false);
        assert!(only(&r.run(5), "Condom_Fill").is_empty(), "nor afterwards");
        let mut s = r.e.integrations().clone();
        s.adult.sps.reacts.condom = false;
        r.e.set_integrations(s);
        let out = r.came(500.0);
        assert!(only(&out, "Condom_Fill").is_empty() && only(&out, "Cock_Cum").is_empty());
        assert_eq!(only(&out, "Condom_Cum"), [1.0, 0.0], "the pack's own way");
    }

    fn hard(names: &[(&str, ParamKind)]) -> Rig {
        let mut r = Rig::new(names);
        let mut s = r.e.integrations().clone();
        s.adult.sps.reacts.hard = true;
        r.e.set_integrations(s);
        r
    }

    #[test]
    fn finds_how_the_packs_get_hard() {
        for (name, kind) in [
            ("WH Lollipop/Erection", Float), ("ShaftErection", Float), ("ERECT", Float), ("EFPenis/Erection", Float), ("Erect", Float), ("FutaErect", Bool), ("DnB_Hardness", Float),
            ("zquine_erect", Bool), ("Erect", Bool), ("zhomo_manual_erection", Bool), ("Nchin_ModelR_bokki", Float), ("bokki/nae", Float), ("Cock_Erect", Bool),
        ] {
            assert_eq!(of(&[("Hat", Bool), (name, kind)]).erect.map(|e| e.name).as_deref(), Some(name));
        }
        assert_eq!(of(&[("zhomo_erection_speed", Float), ("zhomo_erection_scale", Float), ("zhomo_int_erection_state", Bool), ("zhomo_manual_erection", Bool)]).erect.unwrap().name, "zhomo_manual_erection");
        for name in ["EFPenis/Erection_Direction_X", "HalfErect", "Nipples Erect", "ErectCommand", "ZLockErection", "HardLight", "Direct", "Erection Speed", "Anal_Interection", "wand_dragon_A/Erection", "Penis/PhysBone/Hard_IsGrabbed", "Erect1", "VF5_Arousal Options/Erect Toggle"] {
            assert_eq!(of(&[(name, Float), (name, Bool)]).erect, None, "{name}");
        }
        assert_eq!(of(&[("DickState", ParamKind::Int)]).erect, None, "another pack's");
        for (name, kind, with, steps) in [
            ("DickState", ParamKind::Int, "Chonker", true), ("EquineMember State", ParamKind::Int, "EquineMember", true), ("GetHard", Bool, "Cumming", true),
            ("penis.out", Bool, "penis.hard", false), ("bokki_manual", ParamKind::Int, "tinact", true), ("N_longdick_upcontrol", Float, "N_longdick_sw", false), ("HorseRadial", Float, "Horse/ShaftSize", false),
        ] {
            let e = of(&[(name, kind), (with, Bool)]).erect.unwrap();
            assert_eq!((e.name.as_str(), e.steps.is_some()), (name, steps));
        }
    }

    #[test]
    fn finds_the_other_parts_of_more_packs() {
        for yes in ["zquine_throb", "zhomo_cock_throb", "penisthrob.toggle", "DemonThrob", "THROB", "caninePeenThrob", "zw_ris_throbToggle"] {
            assert_eq!(of(&[(yes, Bool)]).throb.as_deref(), Some(yes));
        }
        assert_eq!(of(&[("BARBZ THROB", Bool), ("penisthrobslow.toggle", Bool), ("EFPenis/Height_Throbbing", Bool)]).throb, None);
        assert_eq!(of(&[("THROB", Float)]).throb_speed.as_deref(), Some("THROB"));
        let menu = "VF12_NSFW/Horsecock Menu/Customize/Condom/";
        let names: Vec<String> = ["Condom Toggle", "Condom Fill", "Toggle Condom Hand", "Toggle Condom Drop"].iter().map(|n| format!("{menu}{n}")).collect();
        let p = of(&names.iter().map(|n| (n.as_str(), Bool)).collect::<Vec<_>>());
        assert_eq!((p.worn.as_ref(), p.fill.map(|f| f.0).as_ref()), (Some(&names[0]), Some(&names[1])));
        assert_eq!(of(&[("COOM", Bool), ("THROB", Bool)]).cum.as_deref(), Some("COOM"));
        for (cum, with) in [
            ("Nchin_typeL_syasei", "Nchin_typeL_sw"), ("Nchin_syasei", "Nchin_EJ_SoundONOFF"), ("TypeN_hors_tintin_Syasei", "TypeN_hors_tintin_Sound"), ("N_smchin_syasei", "N_smchin_A"),
            ("N_longdick_EJ", "N_longdick_EJSound"), ("Nchin_ModelR_syasei_SW", "Nchin_ModelR_SW"), ("cum", "bokki/nae"),
        ] {
            assert_eq!(of(&[(with, Bool), (cum, Bool)]).cum.as_deref(), Some(cum));
        }
        let menu = "VF1_NSFW/The Horsecock/Effects/Dick Jizz";
        assert_eq!(of(&[(menu, Bool), ("Cumming", Bool), ("Throb", Bool)]).cum.as_deref(), Some("Cumming"));
        assert_eq!(of(&[(menu, Bool), ("Throb", Bool)]).cum.as_deref(), Some(menu));
    }

    #[test]
    fn a_pack_where_on_is_soft_gets_hard_too_and_stays_soft_when_the_wearer_says_so() {
        let mut r = hard(&[(PLUG, Float), ("GetHard", Bool), ("Cumming", Bool)]);
        assert!(only(&r.use_it(15), "GetHard").is_empty(), "off is hard already");
        let mut r = hard(&[(PLUG, Float), ("GetHard", Bool), ("Cumming", Bool)]);
        r.e.on_param("GetHard", Value::Bool(true));
        assert_eq!(only(&r.use_it(15), "GetHard"), [0.0]);
        r.now += 3_000;
        r.use_it(1);
        r.e.on_param("GetHard", Value::Bool(true));
        assert!(only(&r.use_it(15), "GetHard").iter().all(|v| *v == 1.0));
        assert_eq!(r.is("GetHard"), 1.0);
    }

    #[test]
    fn a_pack_with_buttons_gets_a_short_press_for_each() {
        const N: &[(&str, ParamKind)] = &[(PLUG, Float), ("Nchin_automatic_up", Bool), ("Nchin_direct_up", Bool), ("Nchin_reset_chinchin", Bool)];
        let mut r = hard(N);
        let out = r.use_it(20);
        assert_eq!((only(&out, "Nchin_automatic_up"), only(&out, "Nchin_reset_chinchin")), (vec![1.0, 0.0], vec![]));
        r.e.on_param(PLUG, Value::Float(0.0));
        let out = r.run(120);
        assert_eq!((only(&out, "Nchin_automatic_up"), only(&out, "Nchin_reset_chinchin")), (vec![], vec![1.0, 0.0]));
        // Safety mode makes it soft at once.
        r.use_it(20);
        r.e.set_safe_mode(true);
        assert_eq!(only(&r.run(2), "Nchin_reset_chinchin"), [1.0, 0.0]);
        // The wearer made it soft themself: not again until it went down.
        let mut r = hard(N);
        r.use_it(20);
        r.e.on_param("Nchin_reset_chinchin", Value::Bool(true));
        r.e.on_param("Nchin_reset_chinchin", Value::Bool(false));
        assert!(only(&r.use_it(20), "Nchin_automatic_up").is_empty());
        // Closing lets go of a button that is down.
        let mut r = hard(N);
        while r.is("Nchin_automatic_up") < 0.5 { r.use_it(1); r.now -= 900; }
        let mut out = Vec::new();
        r.e.react_end(&mut out);
        assert_eq!(r.is("Nchin_automatic_up"), 0.0);
    }

    /// BananaBread: it plays getting hard once, only from soft, and switches that off by itself.
    #[test]
    fn a_pack_that_grows_from_soft_goes_soft_again_only_when_it_was() {
        const B: &[(&str, ParamKind)] = &[(PLUG, Float), ("Cock_Erect", Bool), ("Cock_Shrunk", Bool), ("Cock_SPS", Bool), ("Condom_Toggle", Bool)];
        let set = |r: &mut Rig, n: &str, v: bool| drop(r.e.on_param(n, Value::Bool(v)));
        let grown = |r: &mut Rig| {
            // What the pack does by itself.
            set(r, "Cock_Shrunk", false);
            r.use_it(3);
            set(r, "Cock_Erect", false);
        };
        let idle = |r: &mut Rig| {
            r.e.on_param(PLUG, Value::Float(0.0));
            r.run(120)
        };
        let mut r = hard(B);
        let mut out = r.use_it(20);
        out.extend(idle(&mut r));
        assert!(out.iter().all(|o| !o.0.starts_with("Cock_")), "hard already: that is how they want it");

        set(&mut r, "Cock_Shrunk", true);
        assert_eq!(only(&r.use_it(10), "Cock_Erect"), [1.0]);
        grown(&mut r);
        assert!(only(&r.use_it(10), "Cock_Erect").is_empty(), "it is hard");
        set(&mut r, "Cock_SPS", true);
        // A condom stays on, and so it stays hard.
        set(&mut r, "Condom_Toggle", true);
        assert!(only(&idle(&mut r), "Cock_Shrunk").is_empty());
        set(&mut r, "Condom_Toggle", false);
        assert_eq!(only(&idle(&mut r), "Cock_Shrunk"), [1.0]);
        set(&mut r, "Cock_SPS", false);
        // The next time the plug comes back on, once it is hard.
        r.use_it(10);
        grown(&mut r);
        assert_eq!(only(&r.use_it(20), "Cock_SPS"), [1.0]);
        // They made it soft themself.
        set(&mut r, "Cock_Shrunk", true);
        assert!(only(&r.use_it(20), "Cock_Erect").is_empty());

        // Safety mode: soft again, half way too.
        let mut r = hard(B);
        set(&mut r, "Cock_Shrunk", true);
        r.use_it(10);
        set(&mut r, "Cock_Shrunk", false);
        r.e.set_safe_mode(true);
        let out = r.run(3);
        assert_eq!((only(&out, "Cock_Erect"), only(&out, "Cock_Shrunk")), (vec![0.0], vec![1.0]));
        assert_eq!(of(&[("Knot_Erect", Bool), ("Knot_Shrunk", Bool)]).erect.unwrap().soften.as_deref(), Some("Knot_Shrunk"));
    }

    #[test]
    fn a_pack_with_steps_gets_all_of_them_on() {
        let mut r = hard(&[(PLUG, Float), ("Tip", Bool), ("HalfErect", Bool), ("Erect", Bool)]);
        r.e.on_param("Tip", Value::Bool(true));
        r.use_it(15);
        assert_eq!([r.is("Tip"), r.is("HalfErect"), r.is("Erect")], [1.0; 3]);
        r.e.on_param(PLUG, Value::Float(0.0));
        r.run(120);
        assert_eq!([r.is("Tip"), r.is("HalfErect"), r.is("Erect")], [1.0, 0.0, 0.0], "back to their own");
        assert!(of(&[("Erect", Bool)]).erect.unwrap().with.is_empty());
    }

    #[test]
    fn our_own_part_comes_first_and_no_viewer_may_set_it() {
        assert_eq!(of(&[("Cock_Erect", Bool), (OURS, Float)]).erect.unwrap().name, OURS);
        assert!(is_reserved(OURS));
        let mut r = hard(&[(PLUG, Float), (OURS, Float)]);
        r.use_it(15);
        assert_eq!(r.is(OURS), 1.0);
        r.e.on_param(PLUG, Value::Float(0.0));
        r.run(120);
        assert_eq!(r.is(OURS), 0.0);
    }

    #[test]
    fn humi_gets_hard_and_half_by_its_own_touch_is_no_wish() {
        let mut r = hard(&[(PLUG, Float), ("humi/nsfw/dick/dick_status", Float), ("humi/nsfw/dick/dick_toggle", Bool)]);
        r.use_it(2);
        r.e.on_param("humi/nsfw/dick/dick_status", Value::Float(0.5));
        r.use_it(15);
        assert_eq!(r.is("humi/nsfw/dick/dick_status"), 1.0);
    }

    #[test]
    fn names_the_pack() {
        let is = |names: &[&str]| pack(desc_with(&names.iter().map(|n| (*n, Float)).collect::<Vec<_>>()).params.iter());
        for (names, want) in [
            (&["Cock_SPS", "Cock_Veins"][..], "BananaMuffin"), (&["VF4_NSFW/Wolf Cock Menu/Toggle Junk"], "Weighty Wolf Cock"), (&["ShaftErection", "ShaftSize", "Throbbing"], "PsiCorpVR"),
            (&["MEAT_SCALE", "meat_enabled"], "WLK Meat"), (&["VF1_Slit Peen Menu/Toggle Penis"], "ZealotDKD"), (&["N_longdick_sw"], "N式"), (&["ShaftErection"], "Cock pack"), (&["penis.out", "penis.hard"], "Winterpaw"),
        ] {
            assert_eq!(is(names), Some(want));
        }
        assert_eq!(is(&["Hat", "Dick", "CockToggle"]), None);
    }

    #[test]
    fn gets_hard_when_used_and_soft_again_later() {
        let names = [(PLUG, Float), ("ShaftErection", Float), ("OGB/Pen/P/TouchOthers", Float)];
        let mut off = Rig::new(&names);
        assert!(only(&off.use_it(20), "ShaftErection").is_empty(), "off until switched on");
        let mut r = hard(&names);
        r.e.on_param("OGB/Pen/P/TouchOthers", Value::Float(0.5));
        let up = only(&r.run(14), "ShaftErection");
        assert!(up.windows(2).all(|w| w[0] < w[1]) && *up.last().unwrap() == 1.0, "{up:?}");
        r.e.on_param("OGB/Pen/P/TouchOthers", Value::Float(0.0));
        assert!(only(&r.run(50), "ShaftErection").is_empty());
        let down = only(&r.run(60), "ShaftErection");
        assert!(down.windows(2).all(|w| w[0] > w[1]) && *down.last().unwrap() == 0.0, "{down:?}");
    }

    #[test]
    fn hardness_leaves_the_last_word_to_the_wearer() {
        let names = [(PLUG, Float), ("ShaftErection", Float)];
        let mut r = hard(&names);
        r.use_it(15);
        r.e.set_safe_mode(true);
        assert_eq!(only(&r.run(1), "ShaftErection"), [0.0]);
        r.e.set_safe_mode(false);
        r.use_it(15);
        // Softer in the menu: that stays.
        r.e.on_param("ShaftErection", Value::Float(0.3));
        assert_eq!(only(&r.use_it(20), "ShaftErection"), [0.3]);
        assert_eq!(r.is("ShaftErection"), 0.3);
        let mut r = hard(&names);
        r.use_it(15);
        assert!(r.e.react_viewer("ShaftErection", Value::Float(0.6)));
        let mut out = Vec::new();
        r.e.react_end(&mut out);
        assert_eq!(only(&sent(out), "ShaftErection"), [0.6]);
        // The framework does it itself, where Nyamote works with it.
        for works in [true, false] {
            let mut r = hard(&[(PLUG, Float), ("WH Lollipop/Erection", Float), ("ZArousal", Float)]);
            let mut s = r.e.integrations().clone();
            s.adult.arousal.enabled = works;
            r.e.set_integrations(s);
            assert_eq!(only(&r.use_it(15), "WH Lollipop/Erection").is_empty(), works);
        }
    }

    #[test]
    fn each_kind_of_soft_has_its_own_hard() {
        for (name, with, pairs) in [("DickState", "Chonker", &[(0, 2), (1, 2), (3, 4)][..]), ("EM State", "EquineMember", &[(0, 3), (2, 3), (6, 7), (4, 4)])] {
            for (soft, up) in pairs {
                let mut r = hard(&[(PLUG, Float), (name, ParamKind::Int), (with, Bool)]);
                r.e.on_param(name, Value::Int(*soft));
                r.use_it(15);
                assert_eq!(r.is(name), *up as f32, "{name} {soft}");
                r.e.on_param(PLUG, Value::Float(0.0));
                r.run(120);
                assert_eq!(r.is(name), *soft as f32);
            }
        }
    }

    #[test]
    fn switches_that_keep_it_soft_go_off_and_come_back() {
        let names = [(PLUG, Float), ("Erect", Bool), ("Resting", Bool), ("Half mast", Bool)];
        let mut r = hard(&names);
        r.e.on_param("Resting", Value::Bool(true));
        r.use_it(15);
        assert_eq!([r.is("Erect"), r.is("Resting"), r.is("Half mast")], [1.0, 0.0, 0.0]);
        r.e.on_param(PLUG, Value::Float(0.0));
        r.run(120);
        assert_eq!([r.is("Erect"), r.is("Resting"), r.is("Half mast")], [0.0, 1.0, 0.0]);
        // Rest, says the wearer: it does.
        let mut r = hard(&names);
        r.use_it(15);
        r.e.on_param("Resting", Value::Bool(true));
        r.use_it(15);
        assert_eq!([r.is("Erect"), r.is("Resting")], [0.0, 1.0]);
        // A demon or dragon has a slider for it, for when there is nothing else.
        assert_eq!(of(&[("DemonAngle", Float), ("DemonThrob", Bool)]).erect.unwrap().name, "DemonAngle");
        assert_eq!(of(&[("DragonAngle", Float), ("DragonThrob", Bool), ("Erect", Bool)]).erect.unwrap().name, "Erect");
        assert_eq!(of(&[("DragonAngle", Float)]).erect, None);
    }

    #[test]
    fn what_a_pack_switches_on_along_with_it_goes_back_too() {
        for (up, other) in [("zquine_erect", "zquine_flaccid"), ("penis.out", "penis.hard")] {
            for own in [0.0, 1.0] {
                let mut r = hard(&[(PLUG, Float), (up, Bool), (other, Bool)]);
                r.e.on_param(other, Value::Bool(own > 0.5));
                r.use_it(15);
                assert_eq!([r.is(up), r.is(other)], [1.0; 2]);
                r.e.on_param(PLUG, Value::Float(0.0));
                r.run(120);
                assert_eq!([r.is(up), r.is(other)], [0.0, own]);
            }
        }
    }

    #[test]
    fn a_switch_against_throbbing_goes_off_and_on_again() {
        let mut r = Rig::new(&[(PLUG, Float), ("ThrobOff", Bool)]);
        assert!(r.use_it(400).is_empty(), "it throbs by itself");
        let mut r = Rig::new(&[(PLUG, Float), ("ThrobOff", Bool)]);
        r.e.on_param("ThrobOff", Value::Bool(true));
        assert_eq!(only(&r.use_it(400), "ThrobOff"), [0.0]);
        r.e.set_safe_mode(true);
        assert_eq!(only(&r.run(1), "ThrobOff"), [1.0]);
        r.e.set_safe_mode(false);
        r.use_it(2);
        // They want it still.
        r.e.on_param("ThrobOff", Value::Bool(true));
        assert!(only(&r.use_it(60), "ThrobOff").is_empty());
        assert_eq!(of(&[("ThrobOff", Bool), ("Throb", Bool)]).throb.as_deref(), Some("Throb"));
    }

    #[test]
    fn one_that_only_comes_out_gets_hard_by_the_framework_as_well() {
        let names = [(PLUG, Float), ("GetHard", Bool), ("Cumming", Bool), ("ZArousal", Float), ("ZisStimulated", Bool)];
        for works in [true, false] {
            let mut r = hard(&names);
            let mut s = r.e.integrations().clone();
            s.adult.arousal.enabled = works;
            r.e.set_integrations(s);
            r.e.on_param("GetHard", Value::Bool(true));
            let out = r.use_it(15);
            assert_eq!((only(&out, "GetHard"), only(&out, "ZisStimulated")), (vec![0.0], vec![1.0]));
        }
        // A style of its own is no switch: the framework does it.
        let mut r = hard(&[(PLUG, Float), ("Erect1", Bool), ("ZArousal", Float), ("ZisStimulated", Bool)]);
        let out = r.use_it(15);
        assert_eq!((only(&out, "Erect1"), only(&out, "ZisStimulated")), (vec![], vec![1.0]));
        // It sinks a little by itself: not told again at once.
        r.e.on_param("ZArousal", Value::Float(0.91));
        assert_eq!(only(&r.use_it(1), "ZisStimulated"), [0.0]);
        r.e.on_param("ZArousal", Value::Float(0.87));
        assert!(only(&r.use_it(2), "ZisStimulated").is_empty());
        r.e.on_param("ZArousal", Value::Float(0.84));
        assert_eq!(only(&r.use_it(1), "ZisStimulated"), [1.0]);
    }

    /// Cinnamon Knot: it grows while the button is held, and is done when that is let go.
    #[test]
    fn a_button_that_grows_it_is_held_and_let_go() {
        const K: &[(&str, ParamKind)] = &[(PLUG, Float), ("Knot_Erect", Bool), ("Knot_Shrunk", Bool), ("Knot_SPS", Bool)];
        let start = || {
            let mut r = hard(K);
            r.e.on_param("Knot_Shrunk", Value::Bool(true));
            r
        };
        let mut r = start();
        assert_eq!(only(&r.use_it(30), "Knot_Erect"), [1.0]);
        assert_eq!(only(&r.use_it(20), "Knot_Erect"), [0.0, 1.0], "still soft: once more");
        r.e.on_param("Knot_Shrunk", Value::Bool(false));
        assert_eq!(only(&r.use_it(60), "Knot_Erect"), [0.0], "done");
        r.e.on_param(PLUG, Value::Float(0.0));
        assert_eq!(only(&r.run(120), "Knot_Shrunk"), [1.0]);
        // Safety mode and closing let go of it.
        let mut r = start();
        r.use_it(20);
        r.e.set_safe_mode(true);
        r.run(3);
        assert_eq!([r.is("Knot_Erect"), r.is("Knot_Shrunk")], [0.0, 1.0]);
        let mut r = start();
        r.use_it(20);
        r.e.react_end(&mut Vec::new());
        assert_eq!([r.is("Knot_Erect"), r.is("Knot_Shrunk")], [0.0, 1.0]);
    }

    #[test]
    fn a_condom_with_a_button_fills_in_steps() {
        const C: &[(&str, ParamKind)] = &[(PLUG, Float), ("Condom_Toggle", Bool), ("Condom_Fill", Bool), ("Condom_Fill_Empty", Bool), ("Knot_SPS", Bool), ("Knot_Throb", Bool)];
        let worn = || {
            let mut r = Rig::new(C);
            r.e.on_param("Condom_Toggle", Value::Bool(true));
            r
        };
        let mut r = worn();
        assert_eq!(only(&r.came(125.0), "Condom_Fill"), [1.0, 0.0, 1.0, 0.0], "a third");
        assert_eq!(only(&r.came(9_000.0), "Condom_Fill"), [1.0, 0.0].repeat(4), "never more than full");
        r.e.on_param("Condom_Toggle", Value::Bool(false));
        assert_eq!(only(&r.run(2), "Condom_Fill_Empty"), [1.0, 0.0]);
        // The plug empties it: only without.
        let mut r = worn();
        r.e.on_param("Knot_SPS", Value::Bool(true));
        assert!(only(&r.came(125.0), "Condom_Fill").is_empty());
        r.e.on_param("Knot_SPS", Value::Bool(false));
        assert_eq!(only(&r.run(5), "Condom_Fill"), [1.0, 0.0, 1.0, 0.0]);
        // Never left down.
        let mut r = worn();
        r.e.react_came(125.0);
        while r.is("Condom_Fill") < 0.5 {
            r.now += 50;
            r.e.sps_tick(r.now);
        }
        r.e.react_end(&mut Vec::new());
        assert_eq!(r.is("Condom_Fill"), 0.0);
    }

    #[test]
    fn a_condom_more_than_half_full_has_a_second_switch() {
        let m = "VF1_NSFW/Customization/Condom/";
        let names: Vec<String> = ["Condom On", "Condom Fill 1", "Condom Fill MORE"].iter().map(|n| format!("{m}{n}")).collect();
        let mut all = vec![(PLUG, Float), ("Throb", Bool)];
        all.extend(names.iter().map(|n| (n.as_str(), Bool)));
        let mut r = Rig::new(&all);
        r.e.on_param(&names[0], Value::Bool(true));
        r.came(125.0);
        assert_eq!([r.is(&names[1]), r.is(&names[2])], [1.0, 0.0]);
        r.came(250.0);
        assert_eq!([r.is(&names[1]), r.is(&names[2])], [1.0, 1.0]);
        r.e.on_param(&names[0], Value::Bool(false));
        r.run(1);
        assert_eq!([r.is(&names[1]), r.is(&names[2])], [0.0, 0.0]);
    }

    #[test]
    fn a_condom_goes_by_the_usual_amount() {
        let mut r = Rig::new(PACK);
        r.e.try_tuning(Some(nyamote_protocol::tuning::Tuning { ml: 250.0, ..Default::default() }));
        r.e.on_param("Condom_Toggle", Value::Bool(true));
        r.came(250.0);
        assert!((r.is("Condom_Fill") - 1.0 / 3.0).abs() < 0.01);
    }

    #[test]
    fn a_buzz_of_our_own_gets_nobody_hard() {
        use crate::integrations::{Event, ToySource};
        let names = [(PLUG, Float), ("ShaftErection", Float)];
        let mut r = hard(&names);
        let mut s = r.e.integrations().clone();
        (s.adult.toys.enabled, s.adult.kink.enabled) = (true, true);
        r.e.set_integrations(s);
        r.e.on_integration(Event::Toys { source: ToySource::Intiface, toys: vec![super::super::integ::vibe("bp:0")] }, std::time::Instant::now());
        r.run(1);
        let mut out = Vec::new();
        r.e.kink_buzz(&mut out, 100, 20);
        assert!(!r.e.integ.toy_levels.is_empty() && r.e.viewer_toys() == 0.0, "it runs");
        assert!(only(&r.run(15), "ShaftErection").is_empty());
        // A viewer took it over.
        r.e.integ.toy_levels.values_mut().for_each(|l| *l = 0.123);
        assert!(r.e.viewer_toys() > 0.0 && !only(&r.run(5), "ShaftErection").is_empty());
    }

    #[test]
    fn what_kinks_hold_is_left_to_them() {
        let names = [(PLUG, Float), ("ShaftErection", Float)];
        let mut r = hard(&names);
        let mut s = r.e.integrations().clone();
        let k = &mut s.adult.kink;
        (k.enabled, k.milk.on, k.milk.leak) = (true, true, true);
        r.e.set_integrations(s);
        r.use_it(15);
        assert_eq!(r.is("ShaftErection"), 1.0);
        r.e.kink_hold_it("ShaftErection", 0.2, 10);
        assert_eq!(only(&r.use_it(8), "ShaftErection"), [0.2], "set once, not back and forth");
        r.use_it(5);
        assert_eq!(r.is("ShaftErection"), 1.0);
        let mut out = Vec::new();
        r.e.react_end(&mut out);
        assert_eq!(only(&sent(out), "ShaftErection"), [0.0], "the wearer's own");
    }

    #[test]
    fn packs_with_steps_go_from_soft_to_hard_and_a_hidden_one_stays_hidden() {
        let names = [(PLUG, Float), ("zw_ris_pState", Float), ("zw_ris_spsToggle", Bool)];
        let mut r = hard(&names);
        r.e.on_param("zw_ris_pState", Value::Float(-1.0));
        assert!(only(&r.use_it(15), "zw_ris_pState").is_empty());
        let mut r = hard(&names);
        r.e.on_param("zw_ris_pState", Value::Float(-0.7));
        assert_eq!(only(&r.use_it(15), "zw_ris_pState"), [-0.6], "all the way out");
        r.e.on_param(PLUG, Value::Float(0.0));
        assert_eq!(only(&r.run(120), "zw_ris_pState"), [-0.7]);
        // An angle they picked stays, and from zero it is a slider.
        let mut r = hard(&names);
        r.e.on_param("zw_ris_pState", Value::Float(-0.45));
        assert!(only(&r.use_it(15), "zw_ris_pState").is_empty());
        let mut r = hard(&names);
        r.e.on_param("zw_ris_pState", Value::Float(0.2));
        let up = only(&r.use_it(15), "zw_ris_pState");
        assert!(up.len() > 10 && up.windows(2).all(|w| w[0] < w[1]) && *up.last().unwrap() == 1.0, "{up:?}");
        let mut r = hard(&[(PLUG, Float), ("zquine_erect", Bool)]);
        assert_eq!(only(&r.use_it(15), "zquine_erect"), [1.0]);
        let mut r = Rig::new(&[(PLUG, Float), ("THROB", Float)]);
        let v = only(&r.use_it(400), "THROB");
        assert!(v.windows(2).all(|w| w[0] < w[1]) && *v.last().unwrap() > 0.8, "{v:?}");
    }
}
