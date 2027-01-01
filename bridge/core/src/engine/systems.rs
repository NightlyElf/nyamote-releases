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

    /// Every guess by name: what is found by itself, another one of the wearer's, and none.
    #[test]
    fn every_guess_can_be_changed_or_switched_off() {
        use super::super::tests::{male, ready, AV};
        use crate::integrations::IntegrationSettings;
        use crate::picks::NOTHING;
        use crate::shape::Part;
        // What for, what is found by itself, and where the window shows it.
        let all: &[(&str, &str, ParamKind, &str)] = &[
            ("headpat", "HeadPat", Bool, "counters/0/source"),
            ("boop", "Boop", Bool, "counters/1/source"),
            ("thrust", "ThrustCount", Int, "counters/2/source"),
            ("leash", "Leash_IsGrabbed", Bool, "leash"),
            ("sweat", "Cooki/SweatAmount", Float, "sweat/param"),
            ("light", "Emission", Float, "robot/light"),
            ("color", "Hue", Float, "robot/color"),
            ("cum", "ThiccWater/Shoot", Bool, "sps/effect"),
            ("hard", "Cock/Erect", Float, "sps/erect"),
            ("throb", "Cock_Throb", Bool, "sps/throb"),
            ("condom", "Condom_Fill", Float, "sps/condom"),
            ("arousal", "ZArousal", Float, "arousal/param"),
            ("eaten", "GetVored", Bool, "vore/me_sensor"),
            ("milk_leak", "Breasts/WhiteDrip", Bool, "kink/leak_milk"),
            ("heat_leak", "Pussy/Drip", Bool, "kink/leak_heat"),
            ("marks", "Tally", Int, "kink/marks_on/0"),
            ("milked", "NipSuckL", Bool, "kink/milked"),
            ("slap", "assSlap/clapL", Bool, "kink/more/slaps"),
            ("musk.groin", "Musk/Groin", Bool, "musk/spots/3/found/0"),
            ("look.trance", "Hypno", Bool, "kink/more/found/trance/0"),
            ("look.red", "Handprint", Bool, "kink/more/found/red/0"),
            ("look.lips", "Kissmarks", Bool, "kink/more/found/lips/0"),
            ("look.hickey", "Hickey", Bool, "kink/more/found/hickey/0"),
            ("look.bite", "Bitemark", Bool, "kink/more/found/bite/0"),
            ("look.blush", "Blush", Bool, "kink/more/found/blush/0"),
            ("look.drool", "Drool", Bool, "kink/more/found/drool/0"),
            ("look.hearts", "Hearteyes", Bool, "kink/more/found/hearts/0"),
            ("look.slime", "Slime", Bool, "kink/more/found/slime/0"),
            ("look.wax", "Wax", Bool, "kink/more/found/wax/0"),
            ("look.stream", "Piss", Bool, "kink/more/found/stream/0"),
            ("sensor.oral", "Nyamote/Vore/Oral/In", Bool, "vore/ways/0/sensor"),
            ("tell.oral", "Nyamote/Vore/Oral/Count", Int, "vore/ways/0/tell"),
        ];
        let mine = |what: &str| format!("VF5_Mine{}{}", all.iter().position(|x| x.0 == what).unwrap(), if what == "leash" { "_IsGrabbed" } else { "" });
        let mut names: Vec<(String, ParamKind)> = all.iter().flat_map(|(what, name, k, _)| [((*name).to_owned(), *k), (mine(what), *k)]).collect();
        names.extend([("OGB/Pen/P/PenOthers", Float), ("ThiccWater/Stream", Bool), ("Breasts/Drip", Bool), ("Pussy/WhiteDrip", Bool), ("BellySize", Float), ("Other", Float)].map(|(n, k)| (n.to_owned(), k)));
        let names: Vec<(&str, ParamKind)> = names.iter().map(|(n, k)| (n.as_str(), *k)).collect();

        let mut s = IntegrationSettings::default();
        male(&mut s);
        s.adult.bodies.get_mut(AV).unwrap().species = Some(nyamote_protocol::species::Species::Robot);
        for on in [&mut s.counters.headpat.enabled, &mut s.counters.boop.enabled, &mut s.adult.thrust.enabled, &mut s.leash.enabled, &mut s.sweat.enabled, &mut s.robot.enabled] {
            *on = true;
        }
        let a = &mut s.adult;
        (a.sps.enabled, a.sps.effect.on, a.sps.reacts.hard, a.sps.reacts.throb, a.sps.reacts.condom) = (true, true, true, true, true);
        (a.arousal.enabled, a.musk.enabled, a.vore.enabled, a.vore.eaten.on, a.vore.oral.on) = (true, true, true, true, true);
        let k = &mut a.kink;
        (k.enabled, k.milk.on, k.milk.leak, k.heat.on, k.heat.leak, k.uses.on) = (true, true, true, true, true, true);
        let m = &mut k.more;
        (m.trance.on, m.spank.on, m.marks.on, m.drunk.on, m.slime.on, m.wax.on, m.bladder.on) = (true, true, true, true, true, true, true);

        let mut e = ready();
        let mut now = 1_790_000_000_000;
        let mut look = |s: &IntegrationSettings| {
            e.set_integrations(s.clone());
            e.on_avatar(desc_with(&names));
            for _ in 0..60 {
                now += 50;
                e.sps_tick(now);
            }
            serde_json::to_value(&e.status().integrations).unwrap()
        };
        let at = |v: &serde_json::Value, path: &str| v.pointer(&format!("/{path}")).and_then(|v| v.as_str()).map(|n| plain(n).to_owned());
        // With Z Arousal on, nothing else gets it hard by itself.
        let found = look(&s);
        for (what, name, _, path) in all.iter().filter(|x| x.0 != "hard") {
            assert_eq!(at(&found, path).as_deref(), Some(*name), "{what} by itself");
        }
        let with = |pick: &dyn Fn(&str) -> String| {
            let mut s = s.clone();
            s.picks.insert(AV.into(), all.iter().map(|x| (x.0.to_owned(), pick(x.0))).collect());
            s
        };
        let own = look(&with(&|what| mine(what).replace("VF5_", "VF1_")));
        let none = look(&with(&|_| NOTHING.to_owned()));
        for (what, _, _, path) in all {
            assert_eq!(at(&own, path).as_deref(), Some(plain(&mine(what))), "{what} picked");
            assert_eq!(at(&none, path), None, "{what} switched off");
        }
        // The size sliders keep theirs with the body.
        let size = |v: &serde_json::Value| v["body"]["shape"].as_array().unwrap().iter().find(|p| p["part"] == "belly").map(|p| p["slider"].as_str().unwrap().to_owned());
        assert_eq!(size(&found).as_deref(), Some("BellySize"));
        for (pick, want) in [("Other", Some("Other")), (NOTHING, None)] {
            s.adult.bodies.get_mut(AV).unwrap().sliders.insert(Part::Belly, pick.into());
            let v = look(&s);
            assert_eq!(size(&v).as_deref(), want);
            assert_eq!(at(&v, "vore/ways/0/slider").as_deref(), want, "vore grows no other one");
        }
    }
}
