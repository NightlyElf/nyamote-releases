//! Which systems made by others are on the avatar worn now, by the names of its parameters: for the Avatar card
//! on Home, and for each kind on the Vore page. It doesn't matter here which integrations are on.

use nyamote_protocol::bridge::VoreKind;
use nyamote_protocol::prefabs;
use nyamote_protocol::value::{ParamInfo, ParamKind};

use super::{cum, plain, react, robot, vore::known};
use crate::vore::{own, own_eaten};

/// The vore systems for each kind, in the order of [`VoreKind::ALL`], and the one that notices being eaten.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
pub struct VoreFound {
    pub kinds: [Vec<&'static str>; 4],
    pub eaten: Vec<&'static str>,
}

pub(super) fn vores<'a>(params: impl Iterator<Item = &'a ParamInfo>) -> VoreFound {
    let all: Vec<(&str, ParamKind)> = params.map(|p| (p.name.as_str(), p.kind)).collect();
    let toggle = |n: &str| all.iter().any(|(p, k)| plain(p) == n && *k == ParamKind::Bool);
    let mut kinds = VoreKind::ALL.map(|kind| {
        let mut out = known::names(kind, all.iter().copied());
        if kind == VoreKind::Oral && toggle("Carrier") && toggle("Prey") && (toggle("Squirm") || toggle("Churn")) {
            out.push("Killer Kobold's Vore System");
        }
        out
    });
    for (i, kind) in VoreKind::ALL.into_iter().enumerate() {
        let start = own(kind, "");
        if all.iter().any(|(p, _)| plain(p).starts_with(&start)) {
            kinds[i].push("Nyamote");
        }
    }
    let eaten = [(toggle("GetVored"), "PreyThing"), (toggle(&own_eaten()), "Nyamote")];
    VoreFound { kinds, eaten: eaten.into_iter().filter(|e| e.0).map(|e| e.1).collect() }
}

/// Everything found, once each: the common ones first.
pub(super) fn found<'a>(params: impl Iterator<Item = &'a ParamInfo> + Clone) -> Vec<&'static str> {
    // As it is and without VRCFury's number: some systems are only known by that number.
    let mut out: Vec<&'static str> = Vec::new();
    let add = |out: &mut Vec<&'static str>, name: &'static str| {
        if !out.contains(&name) {
            out.push(name);
        }
    };
    let names = params.clone().flat_map(|p| [p.name.as_str(), plain(&p.name)]);
    for s in prefabs::detect(names) {
        add(&mut out, s.name);
    }
    let has = |n: &str| params.clone().any(|p| plain(&p.name).eq_ignore_ascii_case(n));
    if has("ZArousal") {
        out.retain(|s| *s != "Arousal system");
        add(&mut out, "Z Arousal");
    }
    if has("Pregnancy/Stage") || has("PregSys_Pregnancy_Stage") {
        out.retain(|s| *s != "Pregnancy");
        add(&mut out, "VRChat Pregnancy System");
    }
    let v = vores(params.clone());
    for name in v.kinds.iter().flatten().chain(&v.eaten) {
        add(&mut out, name);
    }
    let toggles = || params.clone().filter(|p| p.kind == ParamKind::Bool).map(|p| p.name.as_str());
    if let Some(name) = cum::system(toggles()) {
        add(&mut out, name);
    }
    if let Some(name) = react::pack(params.clone()) {
        add(&mut out, name);
    }
    if let Some(name) = robot::known(params.clone().map(|p| p.name.as_str())) {
        add(&mut out, name);
    }
    for name in crate::kink::systems(params.clone().map(|p| (p.name.as_str(), p.kind))) {
        add(&mut out, name);
    }
    if !crate::kink::bondage(toggles().filter(|n| !n.starts_with("Nyamote/"))).is_empty() {
        add(&mut out, "Bondage");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::tests::desc_with;
    use super::*;
    use ParamKind::{Bool, Float, Int};

    fn on(names: &[(&str, ParamKind)]) -> Vec<&'static str> {
        found(desc_with(names).params.iter())
    }

    #[test]
    fn names_what_is_on_the_avatar_with_every_integration_off() {
        for (names, want) in [
            (&[("VF12_Go/Locomotion", Bool), ("VF3_JackalOSCScale", Int)][..], &["GoGo Loco", "Jackal scaling"][..]),
            (&[("ZArousal", Float), ("ZLockArousal", Bool)], &["Z Arousal"]),
            (&[("VF90_Carrier", Bool), ("VF90_Prey", Bool), ("VF90_Squirm", Bool)], &["Killer Kobold's Vore System"]),
            (&[("GetVored", Bool)], &["PreyThing"]),
            (&[("Cock_Shoot", Bool), ("Cock_Drip", Bool), ("TWEmergencyStop", Bool)], &["Thicc Water"]),
            (&[("EM State", Int), ("EquineMember", Bool)], &["Equine Member"]),
            (&[("Cooki/SweatAmount", Float), ("Cooki/SweatAuto", Bool)], &["RealSweat"]),
            (&[("VF7_THE MUSK SYSTEM/LOWER/ASS", Bool)], &["THE MUSK SYSTEM"]),
            (&[("VF101_Pheromone_Breath_Toggle", Bool)], &["Pheromone Breath"]),
            (&[("superneko.realkiss.contact.mouth", Bool)], &["RealKissSystem"]),
            (&[("ban_emission", Float), ("ban_hue", Float)], &["BAN robot"]),
            (&[("emis_tune", Float)], &["Runa robot"]),
            (&[("HeadAcc/Blindfold", Bool)], &["Bondage"]),
            (&[("BindSystem_Mode", Int), ("BindSystem_Enabled", Bool), ("BindSystem_Rope", Bool)], &["BindSystem"]),
            (&[("CHIRP_collar", Bool), ("CHIRP_leash", Bool)], &["CHIRP collar"]),
            (&[("AvatarLeash/Enable", Bool), ("AvatarLeash/Scale", Float)], &["Avatar Leash System"]),
            (&[("GN_MilkL_Gauge", Float), ("GN_MilkR_Gauge", Float)], &["Milk Addict"]),
            (&[("Lactating", Bool), ("AllowLactate", Bool)], &["Preg OSC milk"]),
            (&[("MilkiesL", Float), ("MilkiesR", Float)], &["Dragon's Milk"]),
            (&[("Hat", Bool), ("Carrier", Bool), ("ban_hammer", Bool), ("Vore", Bool)], &[]),
        ] {
            assert_eq!(on(names), want, "{names:?}");
        }
    }

    #[test]
    fn each_kind_of_vore_has_its_own_system() {
        let d = desc_with(&[("BV_On", Bool), ("Vore", Bool), ("Chair2_On", Bool), ("Nyamote/Vore/Breast/Size", Float), ("Nyamote/Vore/Eaten", Bool)]);
        let v = vores(d.params.iter());
        assert_eq!(v.kinds, [vec![], vec![], vec!["Breast Vore System", "Nyamote"], vec![]]);
        assert_eq!(v.eaten, ["Nyamote"]);
    }
}
