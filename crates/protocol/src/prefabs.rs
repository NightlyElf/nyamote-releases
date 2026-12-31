//! Avatar systems Nyamote knows by their parameter names: what each one is, whether it is 18+, and
//! whether its parameters are internals (never a control) or feed one of Nyamote's counters.
//!
//! Names are matched with [`glob_match`]. The bridge uses this to label Record suggestions, to leave
//! out system internals, and to find the sensors its counters read; the window lists what it found.

use serde::{Deserialize, Serialize};

use crate::rules::glob_match;

/// What Nyamote counts on the wearer's avatar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CounterKind {
    Headpat,
    Boop,
    /// 18+: counted from SPS, or from a thrust counter prefab when the avatar has no SPS.
    Thrust,
}

impl CounterKind {
    pub const ALL: [CounterKind; 3] = [CounterKind::Headpat, CounterKind::Boop, CounterKind::Thrust];

    pub fn adult(self) -> bool {
        self == CounterKind::Thrust
    }

    /// The name on the wire and in the database.
    pub fn as_str(self) -> &'static str {
        match self {
            CounterKind::Headpat => "headpat",
            CounterKind::Boop => "boop",
            CounterKind::Thrust => "thrust",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }

    /// How close two counts may be, so one long touch or a sensor flickering counts once.
    pub fn cooldown_ms(self) -> u64 {
        match self {
            CounterKind::Headpat => 1500,
            CounterKind::Boop => 600,
            CounterKind::Thrust => 120,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// The system's own workings: never offered as a control.
    Internal,
    /// A sensor one of Nyamote's counters reads.
    Counter(CounterKind),
    /// Ordinary controls, labelled with the system's name.
    Shown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct System {
    pub name: &'static str,
    pub patterns: &'static [&'static str],
    pub adult: bool,
    pub role: Role,
}

/// SPS (VRCFury) and OscGoesBrrr contacts: `OGB/<Orf|Pen|Socket|Plug|Touch>/<id>/<contact>`, the newer
/// `VFH/Zone/<type>/<id>/<contact>`, and the old TPS ones.
pub const SPS_PATTERNS: &[&str] = &["OGB/*", "VFH/Zone/*", "TPS_Internal/*"];

/// Known systems, most specific first: the first match names a parameter.
pub const SYSTEMS: &[System] = &[
    // The touch sensors from Nyamote's own Unity package, before the names Nyamote keeps for itself.
    System { name: "Headpat sensor", patterns: &["Nyamote/Touch/HeadPat"], adult: false, role: Role::Counter(CounterKind::Headpat) },
    System { name: "Boop sensor", patterns: &["Nyamote/Touch/Boop"], adult: false, role: Role::Counter(CounterKind::Boop) },
    System { name: "Nyamote", patterns: &["Nyamote/*"], adult: false, role: Role::Internal },
    System { name: "SPS (VRCFury)", patterns: SPS_PATTERNS, adult: true, role: Role::Internal },
    System { name: "GoGo Loco", patterns: &["Go/*"], adult: false, role: Role::Internal },
    System { name: "Face tracking", patterns: &["FT/*", "v2/*", "OSCm/*"], adult: false, role: Role::Internal },
    System { name: "VRCFury parameter compressor", patterns: &["VF*_Sync*"], adult: false, role: Role::Internal },
    System { name: "ShockOSC", patterns: &["ShockOsc/*"], adult: true, role: Role::Internal },
    System { name: "OpenShock", patterns: &["OpenShock/*"], adult: true, role: Role::Internal },
    System { name: "VRC Shock Button", patterns: &["_ShockButton_*"], adult: true, role: Role::Internal },
    System { name: "VRCOSC", patterns: &["VRCOSC/*"], adult: false, role: Role::Internal },
    System { name: "Jackal scaling", patterns: &["JackalOSC*"], adult: false, role: Role::Internal },
    System {
        name: "Pregnancy",
        patterns: &["Pregnancy/*", "IsPregnant", "ChildCount", "Gestation", "GestationTime", "PregnancySave*"],
        adult: true,
        role: Role::Internal,
    },
    System {
        name: "Heart rate",
        patterns: &["HR", "onesHR", "tensHR", "hundredsHR", "isHR*", "HRPercent", "FullHRPercent", "HeartRate*", "HeartBeatToggle"],
        adult: false,
        role: Role::Internal,
    },
    System { name: "Thrust counter", patterns: &["*Thrust*", "*thrust*"], adult: true, role: Role::Counter(CounterKind::Thrust) },
    System {
        name: "Headpat sensor",
        patterns: &["*HeadPat*", "*Headpat*", "*headpat*", "*Head_Pat*", "*head_pat*", "*HEADPAT*"],
        adult: false,
        role: Role::Counter(CounterKind::Headpat),
    },
    System { name: "Boop sensor", patterns: &["*Boop*", "*boop*", "*BOOP*"], adult: false, role: Role::Counter(CounterKind::Boop) },
    System { name: "Arousal system", patterns: &["*Arousal*", "*arousal*"], adult: true, role: Role::Shown },
    System { name: "RealSweat", patterns: &["Cooki/*"], adult: false, role: Role::Shown },
    System { name: "THE MUSK SYSTEM", patterns: &["THE MUSK SYSTEM/*"], adult: true, role: Role::Shown },
    System { name: "Pheromone Breath", patterns: &["Pheromone_Breath_*"], adult: true, role: Role::Shown },
    System { name: "RealKissSystem", patterns: &["superneko.realkiss*"], adult: false, role: Role::Shown },
    System { name: "OSCLeash", patterns: &["Leash_*", "*_Leash_*"], adult: false, role: Role::Shown },
];

/// Physbone parameters, `<name>_<suffix>`: they move on their own, so they are never a sensor.
pub const PHYSBONE_SUFFIXES: &[&str] = &["_IsGrabbed", "_IsPosed", "_Angle", "_Stretch", "_Squish"];

/// The system a parameter belongs to, if Nyamote knows it.
pub fn system_of(name: &str) -> Option<&'static System> {
    SYSTEMS.iter().find(|s| s.patterns.iter().any(|p| glob_match(p, name)))
}

/// Every known system among these parameters, in [`SYSTEMS`] order.
pub fn detect<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<&'static System> {
    let mut found = [false; SYSTEMS.len()];
    for n in names {
        if let Some(i) = SYSTEMS.iter().position(|s| s.patterns.iter().any(|p| glob_match(p, n))) {
            found[i] = true;
        }
    }
    let mut out: Vec<&System> = Vec::new();
    for (s, _) in SYSTEMS.iter().zip(found).filter(|(_, f)| *f) {
        if !out.iter().any(|o| o.name == s.name) {
            out.push(s);
        }
    }
    out
}

/// Whether a parameter is a sensor for this counter: a known sensor name, not a physbone's own value.
pub fn is_sensor(kind: CounterKind, name: &str) -> bool {
    system_of(name).is_some_and(|s| s.role == Role::Counter(kind)) && !PHYSBONE_SUFFIXES.iter().any(|s| name.ends_with(s))
}

/// Whether a parameter is part of SPS or OscGoesBrrr.
pub fn is_sps(name: &str) -> bool {
    SPS_PATTERNS.iter().any(|p| glob_match(p, name))
}

/// Words that mark a parameter as 18+. A word matches when it starts with one of these.
const ADULT_STEMS: &[&str] = &[
    "nsfw", "lewd", "sps", "penis", "pussy", "vagina", "vulva", "dick", "cock", "cum", "nipple", "breast", "boob", "tit",
    "erect", "arous", "horny", "womb", "lactat", "inflat", "genital", "futa", "strapon", "dildo", "vibrator", "chastity",
    "gag", "thrust", "orgasm", "climax", "bulge", "crotch", "nude", "naked", "pubic", "clit", "anus", "butthole",
    "testic", "semen", "sperm", "condom", "ahegao", "squirt", "creampie", "buttplug", "fleshlight", "onahole",
];
/// Words that start like an 18+ stem but are not.
const NOT_ADULT: &[&str] = &["title", "titan", "tilt", "cumul", "gaga", "gagnant", "dickens", "cockpit", "cocktail", "spsx"];

/// Whether a parameter looks 18+: it belongs to an 18+ system, or a word in its name is an 18+ word.
pub fn is_adult(name: &str) -> bool {
    if system_of(name).is_some_and(|s| s.adult) {
        return true;
    }
    words(name).iter().any(|w| {
        ADULT_STEMS.iter().any(|s| w.starts_with(s) && (*s != "tit" || w.len() <= 4 || w.starts_with("titt")))
            && !NOT_ADULT.iter().any(|n| w.starts_with(n))
    })
}

/// A name split into lower-case words at `_ - / . space`, digits and lower→upper case changes.
pub fn words(name: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut prev: Option<char> = None;
    for c in name.chars() {
        if !c.is_alphanumeric() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            prev = None;
            continue;
        }
        let split = prev.is_some_and(|p| (p.is_lowercase() && c.is_uppercase()) || (p.is_alphabetic() != c.is_alphabetic()));
        if split && !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
        cur.extend(c.to_lowercase());
        prev = Some(c);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn systems_by_name() {
        assert_eq!(system_of("OGB/Orf/Mouth/PenOthers").map(|s| s.name), Some("SPS (VRCFury)"));
        assert_eq!(system_of("VFH/Zone/Socket/Hole/DepthOthers").map(|s| s.role), Some(Role::Internal));
        assert!(is_sensor(CounterKind::Headpat, "Nyamote/Touch/HeadPat") && is_sensor(CounterKind::Boop, "Nyamote/Touch/Boop"));
        assert_eq!(system_of("Nyamote/Touch/Belly").map(|s| s.role), Some(Role::Internal));
        assert_eq!(detect(["HeadPat", "Nyamote/Touch/HeadPat"]).len(), 1);
        assert_eq!(system_of("HeadPat").map(|s| s.role), Some(Role::Counter(CounterKind::Headpat)));
        assert_eq!(system_of("Contact/NoseBoop").map(|s| s.role), Some(Role::Counter(CounterKind::Boop)));
        assert_eq!(system_of("TCS/ThrustCount").map(|s| s.role), Some(Role::Counter(CounterKind::Thrust)));
        assert_eq!(system_of("Hat_On"), None);
        assert_eq!(system_of("Nyamote/PanelLock").map(|s| s.name), Some("Nyamote"));
    }

    #[test]
    fn sensors_skip_physbone_values() {
        assert!(is_sensor(CounterKind::Headpat, "Headpat_Contact"));
        assert!(!is_sensor(CounterKind::Headpat, "Headpat_Angle"));
        assert!(!is_sensor(CounterKind::Boop, "HeadPat"));
        assert!(!is_sensor(CounterKind::Boop, "Boob_Size"), "boob is not boop");
    }

    #[test]
    fn detects_each_system_once_in_order() {
        let found = detect(["Hat", "OGB/Orf/Hole/PenOthers", "HeadPat", "OGB/Pen/Plug/TouchSelf", "Go/Locomotion"]);
        let names: Vec<_> = found.iter().map(|s| s.name).collect();
        assert_eq!(names, vec!["SPS (VRCFury)", "GoGo Loco", "Headpat sensor"]);
    }

    #[test]
    fn adult_names() {
        for n in ["NSFW/Toggle", "PenisSize", "Nipple_Piercing", "SPS_Enable", "BellyInflation", "Arousal", "Cum_Drip", "Tits", "OGB/Orf/x/y", "WombGlow"] {
            assert!(is_adult(n), "{n}");
        }
        for n in ["Hat_On", "Title", "Tilt_X", "Accumulate", "Cocktail", "Boop", "Headpat", "Tail", "Cockpit_Light", "Titan"] {
            assert!(!is_adult(n), "{n}");
        }
    }
}
