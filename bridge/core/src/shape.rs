//! The size sliders of an avatar's body, found by name, so the Body page can show how big each part is.

use nyamote_protocol::bridge::VoreKind;
use nyamote_protocol::ParamKind;
use serde::{Deserialize, Serialize};

use crate::vore::{breasts, by_words, loosely};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    Breasts,
    Belly,
    Butt,
    Thighs,
    Cock,
    Balls,
}

impl Part {
    /// The part that grows with someone inside.
    pub fn of(kind: VoreKind) -> Self {
        match kind {
            VoreKind::Oral | VoreKind::Anal => Self::Belly,
            VoreKind::Cock => Self::Balls,
            VoreKind::Breast => Self::Breasts,
        }
    }
}

/// Sizes in packs of cocks whose names don't say of what.
const COCKS: &[&str] = &["MEAT_SCALE", "DnB_DSize", "EM Size", "FutaScale", "DemonDscale", "DragonDscale", "Nchin_ModelR_size", "Cock_Shaft", "sao scale"];
const BALLS: &[&str] = &["DnB_BSize", "DemonBscale", "DragonBscale", "HeftyBits/JunkBallSize", "Cock_Balls", "tama scale"];

fn known(names: &[&str], params: &[(&str, ParamKind)]) -> Option<String> {
    params.iter().find(|(n, k)| *k == ParamKind::Float && names.contains(&crate::engine::plain(n))).map(|(n, _)| (*n).to_owned())
}

/// The slider for the balls: by its words, or of a pack.
pub fn balls<'a>(params: impl Iterator<Item = (&'a str, ParamKind)>) -> Option<String> {
    let all: Vec<_> = params.collect();
    crate::species::balls_slider(all.iter().copied()).or_else(|| known(BALLS, &all))
}

impl Part {
    pub const ALL: [Part; 6] = [Part::Breasts, Part::Belly, Part::Butt, Part::Thighs, Part::Cock, Part::Balls];

    /// Its slider among these.
    pub fn slider<'a>(self, params: impl Iterator<Item = (&'a str, ParamKind)>) -> Option<String> {
        let all: Vec<_> = params.collect();
        let params = all.iter().copied();
        match self {
            Part::Breasts => breasts(params),
            Part::Belly => by_words(&["belly", "stomach", "tummy"], &[], false, params),
            Part::Butt => by_words(&["butt", "ass", "booty", "hip", "hips", "glutes"], &[], false, params),
            Part::Thighs => by_words(&["thigh", "thighs"], &[], false, params).or_else(|| loosely(&["leg", "legs"], &all)),
            // Much on it is no size, such as how hard it is.
            Part::Cock => by_words(&["cock", "penis", "dick"], &["ball", "balls", "testicles", "knot"], true, params).or_else(|| loosely(&["shaft"], &all)).or_else(|| known(COCKS, &all)),
            Part::Balls => balls(params),
        }
    }
}

/// The figure's build. It changes nothing but the picture.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Build {
    #[default]
    Neutral,
    Male,
    Female,
}

/// One part as the window shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PartSize {
    pub part: Part,
    pub slider: String,
    /// Where it is, in percent.
    pub pct: u8,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_each_part_by_name() {
        let all = ["Body/BreastSize", "Belly_Size", "ButtScale", "Thigh Size", "Cock/BallSize", "CockSize", "Cock/Hard", "Butt/Jiggle", "Thigh_Angle"];
        let find = |p: Part, l: &[&'static str]| p.slider(l.iter().map(|n| (*n, ParamKind::Float)));
        let got: Vec<_> = Part::ALL.iter().map(|p| find(*p, &all).unwrap()).collect();
        assert_eq!(got, ["Body/BreastSize", "Belly_Size", "ButtScale", "Thigh Size", "CockSize", "Cock/BallSize"]);
        assert_eq!(find(Part::Cock, &["Cock/Hard", "Cock/BallSize"]), None);
        assert_eq!(find(Part::Butt, &["Glasses/Size", "Button/Size", "Butt/Jiggle"]), None);
        // As real avatars call them.
        for (part, name) in [
            (Part::Breasts, "boob_size"), (Part::Breasts, "Booba"), (Part::Breasts, "Boobie Size"), (Part::Breasts, "Oppai"), (Part::Breasts, "PB/MegaChassis/S_ChestSize"),
            (Part::Butt, "ass_big"), (Part::Butt, "butt"), (Part::Thighs, "legs_thickness"), (Part::Thighs, "Bod_Legs"), (Part::Belly, "belly_inflat"),
            (Part::Cock, "Kara Cock Size"), (Part::Cock, "ShaftSize"), (Part::Cock, "WH Lollipop/Shaft Size"),
        ] {
            assert_eq!(find(part, &["Hat", name]).as_deref(), Some(name));
        }
        for (part, name) in [
            (Part::Cock, "MEAT_SCALE"), (Part::Balls, "BALLS_SCALE"), (Part::Cock, "zquine_cock_scale"), (Part::Balls, "zquine_balls_scale"), (Part::Cock, "zhomo_cock_scale"),
            (Part::Cock, "DnB_DSize"), (Part::Balls, "DnB_BSize"), (Part::Cock, "HeftyBits/JunkCockSize"), (Part::Balls, "HeftyBits/JunkBallSize"), (Part::Cock, "penis.size"),
            (Part::Cock, "DICK SIZE"), (Part::Balls, "BALL SIZE"), (Part::Cock, "EM Size"), (Part::Cock, "VF9_Cock_Shaft"), (Part::Balls, "Cock_Balls"), (Part::Breasts, "TIT_SCALE"),
        ] {
            assert_eq!(find(part, &["KnotSize", "FLARE", name]).as_deref(), Some(name));
        }
        for (part, name) in [
            (Part::Breasts, "TinyBoob"), (Part::Breasts, "raruh_less_boobs"), (Part::Breasts, "Breast_Shrink"), (Part::Breasts, "BreastGap"), (Part::Breasts, "boobs_up"),
            (Part::Breasts, "Chest"), (Part::Breasts, "T_ChestType"), (Part::Breasts, "Chest Harness"), (Part::Butt, "AssBlush"), (Part::Butt, "FingerAss"),
            (Part::Butt, "hip_small"), (Part::Butt, "Slimmer Hips"), (Part::Butt, "Save/1/ButtSize"), (Part::Thighs, "Legs"), (Part::Thighs, "AvatarLimbScaling_Legs"),
            (Part::Thighs, "LEGS SAT"), (Part::Thighs, "Leg Strap"), (Part::Belly, "belly_flat"), (Part::Cock, "Shaft"),
        ] {
            assert_eq!(find(part, &[name]), None, "{name}");
        }
        assert_eq!(find(Part::Breasts, &["ChestSize", "Boobs"]).as_deref(), Some("Boobs"), "the usual words first");
        let old: crate::species::Body = serde_json::from_str(r#"{"name":"Fox","species":"canine"}"#).unwrap();
        assert_eq!((old.build, old.hyper), (Build::Neutral, false), "saved before there was a choice");
        assert_eq!(Part::Butt.slider([("ButtSize", ParamKind::Bool)].into_iter()), None, "a toggle has no size");
    }
}
