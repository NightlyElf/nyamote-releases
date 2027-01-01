//! What the wearer picked where a name on an avatar was guessed wrong, for each avatar apart: another parameter, or
//! nothing at all. Settings from before had one pick for all avatars; it stays for those without one of their own.

use std::collections::BTreeMap;

use crate::integrations::IntegrationSettings;
use crate::kinky::Look;
use crate::engine::Spot;

/// The pick for "none of these". No avatar has a parameter with this name, so nothing is found.
pub const NOTHING: &str = "-";

/// By avatar, then by what it is for (see [`slot`]). An empty one is found by name again.
pub type Picks = BTreeMap<String, BTreeMap<String, String>>;

fn named<T: serde::de::DeserializeOwned>(name: &str) -> Option<T> {
    serde_json::from_value(name.into()).ok()
}

/// Where the settings keep it. The window uses the same words.
fn slot<'a>(s: &'a mut IntegrationSettings, what: &str) -> Option<&'a mut String> {
    let (c, a) = (&mut s.counters, &mut s.adult);
    Some(match what {
        "headpat" => &mut c.headpat.param,
        "boop" => &mut c.boop.param,
        "thrust" => &mut a.thrust.param,
        "leash" => &mut s.leash.param,
        "sweat" => &mut s.sweat.param,
        "light" => &mut s.robot.light_param,
        "color" => &mut s.robot.color_param,
        "cum" => &mut a.sps.effect.param,
        "hard" => &mut a.sps.reacts.hard_param,
        "throb" => &mut a.sps.reacts.throb_param,
        "condom" => &mut a.sps.reacts.condom_param,
        "arousal" => &mut a.arousal.param,
        "eaten" => &mut a.vore.eaten.sensor,
        "milk_leak" => &mut a.kink.milk.leak_param,
        "milked" => &mut a.kink.milk.sensor,
        "heat_leak" => &mut a.kink.heat.leak_param,
        "marks" => &mut a.kink.uses.param,
        "slap" => &mut a.kink.more.spank.sensor,
        _ => {
            let (group, name) = what.split_once('.')?;
            match group {
                "musk" => a.musk.picks.entry(named::<Spot>(name)?).or_default(),
                "look" => a.kink.more.picks.entry(named::<Look>(name)?).or_default(),
                "sensor" | "tell" => {
                    let way = match name {
                        "oral" => &mut a.vore.oral,
                        "cock" => &mut a.vore.cock,
                        "breast" => &mut a.vore.breast,
                        "anal" => &mut a.vore.anal,
                        _ => return None,
                    };
                    if group == "sensor" { &mut way.sensor } else { &mut way.tell }
                }
                _ => return None,
            }
        }
    })
}

/// The settings as they are on this avatar.
pub fn worn(saved: &IntegrationSettings, avatar: Option<&str>) -> IntegrationSettings {
    let mut s = saved.clone();
    for (what, pick) in avatar.and_then(|id| saved.picks.get(id)).into_iter().flatten() {
        if let Some(to) = slot(&mut s, what) {
            pick.trim().clone_into(to);
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_avatar_has_its_own_and_the_old_one_is_for_the_rest() {
        let mut s = IntegrationSettings::default();
        s.adult.sps.reacts.hard_param = "Old".into();
        s.picks.insert("a".into(), [("hard".to_owned(), " Cock/Hard ".to_owned()), ("musk.groin".into(), NOTHING.into()), ("sensor.oral".into(), "In".into()), ("look.blush".into(), "Red".into())].into());
        s.picks.insert("b".into(), [("hard".to_owned(), String::new()), ("nonsense".into(), "x".into()), ("look.nonsense".into(), "x".into()), ("tell.nonsense".into(), "x".into())].into());
        let a = worn(&s, Some("a"));
        assert_eq!((a.adult.sps.reacts.hard_param.as_str(), a.adult.vore.oral.sensor.as_str()), ("Cock/Hard", "In"));
        assert_eq!((a.adult.musk.picks[&Spot::Groin].as_str(), a.adult.kink.more.picks[&Look::Blush].as_str()), (NOTHING, "Red"));
        let b = worn(&s, Some("b"));
        assert_eq!(b.adult.sps.reacts.hard_param, "", "found by name again, only here");
        assert!(b.adult.kink.more.picks.is_empty() && b.adult.vore == s.adult.vore, "what nobody knows changes nothing");
        assert_eq!(worn(&s, Some("c")), s);
        assert_eq!(worn(&s, None).adult.sps.reacts.hard_param, "Old");
    }

    #[test]
    fn the_window_and_the_bridge_use_the_same_words() {
        // Every `foundRow('…', 'word', …` of the window.
        let all = [include_str!("../../ui/app.js"), include_str!("../../ui/vore.js"), include_str!("../../ui/kink.js"), include_str!("../../ui/kinkmore.js"), include_str!("../../ui/musk.js"), include_str!("../../ui/stages.js")].concat();
        let mut seen = 0;
        for word in all.split("foundRow(").skip(1).filter_map(|t| t.split("key: '").nth(1)).filter_map(|t| t.split('\'').next()) {
            assert!(slot(&mut IntegrationSettings::default(), word).is_some(), "{word}");
            seen += 1;
        }
        assert!(seen >= 12, "{seen}");
    }
}
