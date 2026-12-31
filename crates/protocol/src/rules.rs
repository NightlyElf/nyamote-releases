//! Rules shared by the server and the bridge: reserved parameters, the blocklist, radial mapping.

/// While on, every panel of this wearer rejects every change.
pub const PANEL_LOCK: &str = "Nyamote/PanelLock";
/// Safety triggers are `Nyamote/Safety/1` … `Nyamote/Safety/N`.
pub const SAFETY_PREFIX: &str = "Nyamote/Safety/";
/// The wearer's own switch for a break in their stream. Viewers never see it.
pub const BREAK: &str = "Nyamote/Break";
/// Highest safety trigger number a wearer can use.
pub const MAX_SAFETY_TRIGGERS: u8 = 32;
/// VRChat's built-in that reports the eye height in metres. Read-only: the Height control reads it and
/// writes [`EYE_HEIGHT_ADDRESS`]. Never a normal control.
pub const HEIGHT_PARAM: &str = "EyeHeightAsMeters";
/// VRChat's OSC address that sets the eye height in metres (OSC avatar scaling).
pub const EYE_HEIGHT_ADDRESS: &str = "/avatar/eyeheight";

/// Parameters of the Jackal Scaling System (an avatar scaler with its own OSC program). They change the
/// wearer's size, so they are never part of a look or a random roll.
pub const JACKAL_PREFIX: &str = "JackalOSC";
/// Jackal's size preset: 0 is the avatar's normal size, 1–38 are the heights in [`JACKAL_HEIGHTS`].
pub const JACKAL_SCALE: &str = "JackalOSCScale";
/// Eye heights in metres of Jackal's presets 1–38.
pub const JACKAL_HEIGHTS: [f32; 38] = [
    0.01, 0.02, 0.05, 0.1, 0.2, 0.4, 0.6, 0.8, 2.0, 2.5, 3.0, 4.0, 5.0, 7.5, 10.0, 12.5, 15.0, 20.0, 25.0, 30.0, 50.0,
    75.0, 100.0, 150.0, 200.0, 300.0, 400.0, 500.0, 750.0, 1000.0, 1500.0, 2000.0, 3000.0, 4000.0, 5000.0, 6000.0,
    8000.0, 10000.0,
];

/// The Jackal preset (1–38) nearest to `meters` among those inside `lo..=hi`, or none if no preset fits.
/// Nearness is by ratio, since the presets grow by factors.
pub fn jackal_index(meters: f32, lo: f32, hi: f32) -> Option<u8> {
    if !meters.is_finite() || meters <= 0.0 {
        return None;
    }
    JACKAL_HEIGHTS
        .iter()
        .enumerate()
        .filter(|(_, &h)| h >= lo - 1e-4 && h <= hi + 1e-4)
        .min_by(|(_, &a), (_, &b)| (a / meters).ln().abs().total_cmp(&(b / meters).ln().abs()))
        .map(|(i, _)| i as u8 + 1)
}

/// Parameters that are never shown, never sent from a viewer and never stored in a look.
/// A trailing or inner `*` matches any run of characters.
pub const DEFAULT_BLOCKLIST: &[&str] = &[
    // Face and eye tracking (VRCFaceTracking v1, v2 and old prefixes).
    "FT/*",
    "v2/*",
    "/tracking/*",
    // OSCmooth proxies, which mostly carry face tracking.
    "OSCm/*",
    // GoGo Loco.
    "Go/*",
    // VRCFury Parameter Compressor internals.
    "VF*_Sync*",
    // What avatars close together tell each other: it stays between them.
    "Nyamote/Near/*",
    // Whose feet are where: private, and it changes all the time.
    "Nyamote/Feet/*",
    // Marks, slaps, slime: panels hear of them only through Kinks, where the wearer says what they show.
    "Nyamote/Kink/*",
    BREAK,
    // SPS (VRCFury) and legacy TPS contacts: sensors, and private. Nyamote's thrust counter reads them on
    // the bridge; they never go to the server.
    "OGB/*",
    "VFH/Zone/*",
    "TPS_Internal/*",
    // A pregnancy app's sign of life: flips every second and means nothing to viewers.
    PREG_HEARTBEAT,
    "Pregnancy/Heartbeat",
    "PregnancyOSC/Heartbeat",
    // VRChat built-ins (read-only, or only meaningful to VRChat).
    "IsLocal",
    "Viseme",
    "Voice",
    "GestureLeft",
    "GestureRight",
    "GestureLeftWeight",
    "GestureRightWeight",
    "AngularY",
    "VelocityX",
    "VelocityY",
    "VelocityZ",
    "VelocityMagnitude",
    "Upright",
    "Grounded",
    "Seated",
    "AFK",
    "TrackingType",
    "VRMode",
    "MuteSelf",
    "InStation",
    "Earmuffs",
    "IsOnFriendsList",
    "AvatarVersion",
    "IsAnimatorEnabled",
    "ScaleModified",
    "ScaleFactor",
    "ScaleFactorInverse",
    "EyeHeightAsMeters",
    "EyeHeightAsPercent",
    "PreviewMode",
];

/// Parameters owned by integrations. Visible to the wearer, but never part of a look or a random roll.
/// `_ShockButton_` belongs to the VRC Shock Button app.
pub const INTEGRATION_PREFIXES: &[&str] = &["Nyamote/", "ShockOsc/", "OpenShock/", "VRCOSC/", "_ShockButton_"];

/// Heart rate parameters in common use, written by the bridge's heart rate integration.
pub const INTEGRATION_PARAMS: &[&str] = &[
    "HR",
    "onesHR",
    "tensHR",
    "hundredsHR",
    "isHRConnected",
    "isHRActive",
    "isHRBeat",
    "HRPercent",
    "FullHRPercent",
    "HeartRateInt",
    "HeartRate3",
    "HeartRateFloat",
    "HeartBeatToggle",
    "Heartrate3",
    "Heartrate",
    "HeartRateFloat01",
    "HeartRate2",
    "Heartrate2",
    "HeartRate",
    "heartRate",
    "floatHR",
    "RRInterval",
    "hr_connected",
    "hr_percent",
];

/// Parameters of the Pregnancy-OSC app and of the VRChat Pregnancy System on the avatar that belong to
/// whatever runs the pregnancy. Viewers never set them. The wearer's own switches (hide the belly, belly
/// sounds, who sees it) are not here.
pub const PREGNANCY_PARAMS: &[&str] = &[
    "IsPregnant",
    "ChildCount",
    "Gestation",
    "GestationTime",
    "PregnancySave",
    "PregnancySaveCurrent",
    VPS_STAGE,
    "PregSys_Pregnancy_Stage",
    VPS_FERTILE,
    PREG_EXTRA,
    PREG_ACTIVE,
    "Pregnancy/Active",
    "PregnancyOSC/Active",
    PREG_HEARTBEAT,
    "Pregnancy/Heartbeat",
    "PregnancyOSC/Heartbeat",
    PREG_MOVEMENT,
    PREG_LABOR,
    PREG_BABIES,
    "PregnancyOSC/BabyCount",
    PREG_FERTILE_LEVEL,
    "PregnancyOSC/FertileLevel",
    PREG_WAITING,
    PREG_SPECIES,
    "PregnancyOSC/Waiting",
    PREG_START,
    PREG_PAUSE,
    PREG_STOP,
];

/// Size beyond full term, 0..1.
pub const PREG_EXTRA: &str = "Pregnancy/BellyExtra";
/// On while an app runs the pregnancy; the avatar's own counter and kicks then rest.
pub const PREG_ACTIVE: &str = "Pregnancy/AppActive";
/// Flips every second while that app runs.
pub const PREG_HEARTBEAT: &str = "Pregnancy/AppHeartbeat";
/// 0 none, 1 little, 2 strong, 3 big, 4 contraction.
pub const PREG_MOVEMENT: &str = "Pregnancy/FetalMovement";
/// 0 none, 1 early, 2 water broke, 3 pushing, 4 born.
pub const PREG_LABOR: &str = "Pregnancy/Labor";
pub const PREG_BABIES: &str = "Pregnancy/BabyCount";
/// 0 low … 3 peak.
pub const PREG_FERTILE_LEVEL: &str = "Pregnancy/FertileLevel";
pub const PREG_WAITING: &str = "Pregnancy/Waiting";
/// What the first baby is, for the see-through belly of Nyamote's own installer: the species' number from 1, and 16 more
/// in an egg.
pub const PREG_SPECIES: &str = "Nyamote/Womb/Species";
/// How deep someone is, 0..1: an animation on the avatar sets it, no app does.
pub const PREG_DEPTH: &str = "Pregnancy/PenetrationDepth";
/// Menu buttons the app listens to.
pub const PREG_START: &str = "Pregnancy/Control/Start";
pub const PREG_PAUSE: &str = "Pregnancy/Control/Pause";
pub const PREG_STOP: &str = "Pregnancy/Control/Stop";
/// The wearer's own switches, which follow them from avatar to avatar.
pub const PREG_HIDE: &str = "Pregnancy/HideBelly";
pub const PREG_SOUNDS: &str = "Pregnancy/FetalSounds";
/// Who sees the belly: 0 everyone, 1 friends, 2 only the wearer.
pub const PREG_VISIBILITY: &str = "Pregnancy/Visibility";

/// The VPS pregnancy system: how far along, 0..1 (under 0.01 is not pregnant).
pub const VPS_STAGE: &str = "Pregnancy/Stage";
/// The VPS pregnancy system: a pregnancy can only begin while this is on.
pub const VPS_FERTILE: &str = "Pregnancy/Fertile";

/// The VRC Shock Button app's press parameter.
pub const SHOCK_BUTTON_PRESS: &str = "_ShockButton_Pressed";

/// Whether an integration owns this parameter.
pub fn is_integration_param(name: &str) -> bool {
    INTEGRATION_PREFIXES.iter().any(|p| name.starts_with(p))
        || INTEGRATION_PARAMS.contains(&name)
        || PREGNANCY_PARAMS.contains(&name)
}

/// Parameters no control, look or viewer may set: those an integration or Nyamote owns, and the
/// height built-in (only the Height control writes it, within the panel's range).
pub fn is_reserved(name: &str) -> bool {
    is_integration_param(name) || name == HEIGHT_PARAM
}

/// Glob match where `*` stands for any run of characters (including none).
pub fn glob_match(pattern: &str, name: &str) -> bool {
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or("");
    let Some(mut rest) = name.strip_prefix(first) else { return false };
    let parts: Vec<&str> = parts.collect();
    if parts.is_empty() {
        return rest.is_empty();
    }
    let (last, middle) = parts.split_last().expect("not empty");
    for part in middle {
        match rest.find(part) {
            Some(i) => rest = &rest[i + part.len()..],
            None => return false,
        }
    }
    rest.len() >= last.len() && rest.ends_with(last)
}

/// Whether `name` is blocked by the default list or by one of the wearer's own patterns.
pub fn is_blocked<S: AsRef<str>>(name: &str, extra: &[S]) -> bool {
    DEFAULT_BLOCKLIST.iter().any(|p| glob_match(p, name))
        || extra.iter().any(|p| glob_match(p.as_ref(), name))
}

/// `Nyamote/Safety/3` → `Some(3)`.
pub fn safety_index(name: &str) -> Option<u8> {
    let n: u8 = name.strip_prefix(SAFETY_PREFIX)?.parse().ok()?;
    (1..=MAX_SAFETY_TRIGGERS).contains(&n).then_some(n)
}

pub fn safety_param(n: u8) -> String {
    format!("{SAFETY_PREFIX}{n}")
}

/// Whether a look or a random roll may touch this parameter.
pub fn allowed_in_looks<S: AsRef<str>>(name: &str, extra_blocked: &[S]) -> bool {
    !is_blocked(name, extra_blocked) && !is_reserved(name) && !name.starts_with(JACKAL_PREFIX)
}

/// Radial UI value 0–100 → VRChat float 0.0–1.0, clamped to the control's own range.
pub fn percent_to_float(percent: f32, min: u8, max: u8) -> f32 {
    let (lo, hi) = (min.min(max) as f32, max.max(min).min(100) as f32);
    let p = if percent.is_finite() { percent } else { lo };
    p.clamp(lo, hi) / 100.0
}

/// VRChat float → the whole percent shown on the radial.
pub fn float_to_percent(value: f32) -> u8 {
    if !value.is_finite() {
        return 0;
    }
    (value.clamp(0.0, 1.0) * 100.0).round() as u8
}

/// A pad position (x right, y up, each -100..100) → VRChat axis values, with each axis held within
/// `reach` percent. Two axes: [x, y] in -1..1. Four axes: [up, right, down, left] in 0..1.
pub fn pad_to_axes(four: bool, x: f32, y: f32, reach: u8) -> Vec<f32> {
    let r = reach.min(100) as f32 / 100.0;
    let fit = |v: f32| if v.is_finite() { (v / 100.0).clamp(-r, r) } else { 0.0 };
    let (x, y) = (fit(x), fit(y));
    if four {
        vec![y.max(0.0), x.max(0.0), (-y).max(0.0), (-x).max(0.0)]
    } else {
        vec![x, y]
    }
}

/// VRChat axis values → the pad position shown, x and y in -100..100, whole numbers.
pub fn axes_to_pad(four: bool, axes: &[f32]) -> [f32; 2] {
    let a = |i: usize| axes.get(i).copied().filter(|v| v.is_finite()).unwrap_or(0.0);
    let u = |i: usize| a(i).clamp(0.0, 1.0);
    let (x, y) = if four { (u(1) - u(3), u(0) - u(2)) } else { (a(0), a(1)) };
    [(x.clamp(-1.0, 1.0) * 100.0).round(), (y.clamp(-1.0, 1.0) * 100.0).round()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globs() {
        assert!(glob_match("FT/*", "FT/v2/JawOpen"));
        assert!(glob_match("Hat", "Hat"));
        assert!(!glob_match("Hat", "Hats"));
        assert!(glob_match("VF*_Sync*", "VF12_SyncIndex0"));
        assert!(!glob_match("VF*_Sync*", "VF12_Ears"));
        assert!(glob_match("*", "anything"));
        assert!(glob_match("a*a", "aa"));
        assert!(!glob_match("a*a", "a"));
    }

    #[test]
    fn blocklist() {
        let none: [&str; 0] = [];
        for n in ["FT/v2/JawOpen", "v2/EyeLidLeft", "OSCm/Proxy/FT/v2/JawOpen", "Go/LocomotionLeft", "VF12_SyncIndex0", "Viseme", "AFK"] {
            assert!(is_blocked(n, &none), "{n}");
        }
        for n in ["Hat_On", "Skirt", "Ears", "Nyamote/PanelLock"] {
            assert!(!is_blocked(n, &none), "{n}");
        }
        assert!(is_blocked("Secret/Thing", &["Secret/*"]));
    }

    #[test]
    fn looks_skip_integrations() {
        let none: [&str; 0] = [];
        assert!(allowed_in_looks("Hat_On", &none));
        assert!(!allowed_in_looks("ShockOsc/Leg", &none));
        assert!(!allowed_in_looks("Nyamote/Safety/1", &none));
        assert!(!allowed_in_looks("FT/v2/JawOpen", &none));
        assert!(!allowed_in_looks("HR", &none));
        assert!(!allowed_in_looks("isHRBeat", &none));
        assert!(!allowed_in_looks("VRCOSC/Heartrate/Value", &none));
        assert!(allowed_in_looks("HRT_Toggle", &none), "only exact heart rate names");
        assert!(is_integration_param("HeartBeatToggle"));
        assert!(!allowed_in_looks(HEIGHT_PARAM, &none));
        assert!(!allowed_in_looks(JACKAL_SCALE, &none) && !allowed_in_looks("JackalOSCFineTune", &none));
        assert!(is_reserved(PANEL_LOCK) && is_reserved("OpenShock/Arm") && is_reserved(HEIGHT_PARAM));
        assert!(!is_reserved("Hat_On"));
        assert!(is_reserved(SHOCK_BUTTON_PRESS) && is_reserved("_ShockButton_Max_Value"));
        assert!(!allowed_in_looks("IsPregnant", &none) && !allowed_in_looks("Gestation", &none));
        assert!(allowed_in_looks("GestationOutfit", &none), "only exact pregnancy names");
    }

    #[test]
    fn safety() {
        assert_eq!(safety_index("Nyamote/Safety/3"), Some(3));
        assert_eq!(safety_index("Nyamote/Safety/0"), None);
        assert_eq!(safety_index("Nyamote/Safety/33"), None);
        assert_eq!(safety_index("Nyamote/Safety/x"), None);
        assert_eq!(safety_param(7), "Nyamote/Safety/7");
    }

    #[test]
    fn radial() {
        assert_eq!(percent_to_float(35.0, 0, 100), 0.35);
        assert_eq!(percent_to_float(150.0, 0, 100), 1.0);
        assert_eq!(percent_to_float(-5.0, 0, 100), 0.0);
        assert_eq!(percent_to_float(10.0, 20, 80), 0.2);
        assert_eq!(percent_to_float(f32::NAN, 20, 80), 0.2);
        assert_eq!(float_to_percent(0.35), 35);
        assert_eq!(float_to_percent(2.0), 100);
        assert_eq!(float_to_percent(f32::NAN), 0);
    }

    #[test]
    fn pads() {
        assert_eq!(pad_to_axes(false, 50.0, -100.0, 100), vec![0.5, -1.0]);
        assert_eq!(pad_to_axes(false, 500.0, f32::NAN, 100), vec![1.0, 0.0]);
        assert_eq!(pad_to_axes(false, -90.0, 90.0, 60), vec![-0.6, 0.6]);
        assert_eq!(pad_to_axes(true, 25.0, 100.0, 100), vec![1.0, 0.25, 0.0, 0.0]);
        assert_eq!(pad_to_axes(true, -40.0, -20.0, 100), vec![0.0, 0.0, 0.2, 0.4]);
        assert_eq!(axes_to_pad(false, &[0.5, -1.0]), [50.0, -100.0]);
        assert_eq!(axes_to_pad(true, &[0.0, 0.0, 0.2, 0.4]), [-40.0, -20.0]);
        assert_eq!(axes_to_pad(true, &[1.0]), [0.0, 100.0]);
        assert_eq!(axes_to_pad(false, &[f32::NAN, 9.0]), [0.0, 100.0]);
    }

    #[test]
    fn jackal_presets_inside_the_range() {
        assert_eq!(jackal_index(2.0, 0.1, 100.0), Some(9));
        assert_eq!(JACKAL_HEIGHTS[8], 2.0);
        // 1.4 m is nearer 2.0 than 0.8 by ratio.
        assert_eq!(jackal_index(1.4, 0.1, 100.0), Some(9));
        // Out of range presets are never picked: the nearest one inside wins.
        assert_eq!(jackal_index(10000.0, 0.1, 100.0), Some(23));
        assert_eq!(jackal_index(0.01, 0.5, 5.0), Some(7));
        assert_eq!(jackal_index(1.0, 1.0, 1.5), None, "no preset between 1 and 1.5 m");
        assert_eq!(jackal_index(f32::NAN, 0.1, 100.0), None);
    }
}
