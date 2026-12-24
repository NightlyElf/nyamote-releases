//! "Does everything work?" for the Pregnancy page: each part the pregnancy needs, how it is, and what to do
//! about it in plain words. Nothing here changes anything; the belly test is [`super::PregCmd::Trial`].

use nyamote_protocol::rules::*;
use serde::Serialize;

use super::{Engine, Vrc};
use crate::pregnancy::Chance;
use crate::vrclog::Instance;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Ok,
    /// Works, but not all of it.
    Warn,
    Bad,
    /// Switched off by the wearer, or nothing to say yet.
    Off,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Check {
    pub id: &'static str,
    pub state: State,
    pub title: &'static str,
    pub text: String,
}

/// How long the belly test takes.
pub(super) const TRIAL_MS: i64 = 8000;

/// The belly's size and the movement this long into the test: it grows, kicks at its biggest and goes down.
pub(super) fn trial(ms: i64) -> (f64, u8) {
    let t = ms as f64 / TRIAL_MS as f64;
    let size = (t / 0.4).min((1.0 - t) / 0.3).clamp(0.0, 1.0);
    (size * size * (3.0 - 2.0 * size), if (0.45..0.65).contains(&t) { 2 } else { 0 })
}

impl Engine {
    /// The belly test can run: Nyamote has this avatar, and there is no real pregnancy to get in the way of.
    pub(super) fn can_try(&self) -> bool {
        self.running() && !self.preg.loading && self.preg.moves.birth.is_none() && self.slot().is_none_or(|s| s.now.is_none())
    }

    pub fn preg_check(&self) -> Vec<Check> {
        use State::*;
        let mut out: Vec<Check> = Vec::new();
        let mut add = |id, state, title, text: &str| out.push(Check { id, state, title, text: text.to_owned() });
        let plan = self.plan();
        if self.status.vrchat == Vrc::NotFound {
            add("vrchat", Bad, "VRChat", "Not found. Start VRChat and turn on OSC in the Action Menu: Options, OSC, Enabled.");
            return out;
        }
        add("vrchat", Ok, "VRChat", "Connected.");
        let Some(avatar) = &self.avatar else {
            add("avatar", Bad, "Avatar", "VRChat hasn't said which avatar you wear. Switch to another avatar and back.");
            return out;
        };
        if avatar.params.is_empty() {
            add("avatar", Bad, "Avatar", "It has no parameters that OSC can reach. In the Action Menu, choose Options, OSC, Reset Config.");
            return out;
        }
        let Some(stage) = self.stage_param() else {
            add("belly", Bad, "Belly", "This avatar has no pregnancy system. Put one on in Unity. If you just did, choose Options, OSC, Reset Config in the Action Menu.");
            return out;
        };
        if avatar.params.get(stage).is_some_and(|p| p.access.writable()) {
            add("belly", Ok, "Belly", "The avatar has a pregnancy system.");
        } else {
            add("belly", Bad, "Belly", "The avatar has a pregnancy system, but VRChat doesn't let apps change it. Upload it again.");
        }

        if self.companion() {
            add("runs", Ok, "Run by", "Another pregnancy app runs it. Nyamote only shows it on your panels.");
        } else if plan.run {
            add("runs", Ok, "Run by", "Nyamote runs it.");
        } else {
            add("runs", Bad, "Run by", "Nothing runs it. Turn on \"Run it from Nyamote\" in the settings.");
        }

        let has = |n: &str| self.avatar_has(n);
        let missing: Vec<&str> =
            [(PREG_MOVEMENT, "kicks"), (PREG_LABOR, "labor"), (PREG_EXTRA, "an extra big belly"), (PREG_HIDE, "hiding the belly")].iter().filter(|(n, _)| !has(n)).map(|(_, t)| *t).collect();
        if missing.is_empty() {
            add("parts", Ok, "Kicks and labor", "The avatar can show all of it.");
        } else {
            add("parts", Warn, "Kicks and labor", &format!("This avatar can't show {}. The rest works.", missing.join(", ")));
        }

        let hidden = self.avatar_value(PREG_HIDE).is_some_and(|v| v.as_f32() != 0.0);
        if self.hide_here() && self.running() {
            add("shown", Warn, "Belly in sight", "Hidden, because this is a public instance. You can show it here on the Pregnancy page.");
        } else if hidden {
            add("shown", Warn, "Belly in sight", "Hide Belly is on in your avatar's menu, so nobody sees it.");
        } else {
            add("shown", Ok, "Belly in sight", "Nothing hides it.");
        }

        let depth = has(PREG_DEPTH);
        let sockets = self.holes();
        let counts = sockets.iter().filter(|h| h.counts).count();
        if !plan.run {
        } else if !plan.sps {
            add("sockets", Off, "Sockets", "Someone finishing inside doesn't count. You turned that off.");
        } else if counts == 0 && !depth {
            let text = if sockets.is_empty() {
                "The avatar has no SPS sockets, so nobody can finish inside. You can still start a pregnancy yourself."
            } else {
                "None of the avatar's sockets count. Pick which ones do in the settings."
            };
            add("sockets", Warn, "Sockets", text);
        } else {
            let n = counts.max(1);
            add("sockets", Ok, "Sockets", &format!("{n} {} on this avatar.", if n == 1 { "socket counts" } else { "sockets count" }));
            match self.preg.touched {
                Some(t) => add("contact", Ok, "Contact", &format!("Someone was in {}.", ago(self.preg.now - t))),
                None => add("contact", Off, "Contact", "Nobody has been in since Nyamote started, so this isn't tested yet. They need contacts allowed, and you too."),
            }
            if plan.chance == Chance::Never {
                add("chance", Warn, "Chance", "It is set to never, so finishing inside does nothing.");
            }
        }
        if plan.sire {
            let plugs = self.sps.zones.iter().filter(|z| z.kind == crate::depth::ZoneKind::Plug).count();
            if plugs == 0 {
                add("plug", Warn, "Your plug", "You want to get others pregnant, but this avatar has no SPS plug.");
            } else {
                add("plug", Ok, "Your plug", "It can get others pregnant.");
            }
        }

        if plan.hide_public && plan.run {
            match self.preg.instance {
                Some(Instance::Public) => add("instance", Ok, "Instance", "This one is public."),
                Some(Instance::Private) => add("instance", Ok, "Instance", "This one is not public."),
                None => add("instance", Warn, "Instance", "Nyamote can't tell if this one is public until you join another, so the belly isn't hidden for it. VRChat's logging must be on."),
            }
        }
        if self.safe_mode {
            add("safe", Warn, "Safe Mode", "On: kicks don't reach your toys and shockers, and viewers can't join in.");
        }
        if !self.connected || !self.sharing {
            add("panel", Off, "Panels", "You aren't sharing now, so viewers don't see it. Everything else works.");
        } else {
            add("panel", Ok, "Panels", "Panels with the Womb card show it.");
        }
        out
    }
}

fn ago(ms: i64) -> String {
    match (ms / 1000).max(0) {
        0..=9 => "just now".into(),
        s @ 10..=119 => format!("{s} seconds ago"),
        s => format!("{} minutes ago", s / 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_belly_test_ends_where_it_began() {
        assert_eq!(trial(0), (0.0, 0));
        assert_eq!(trial(TRIAL_MS), (0.0, 0));
        assert_eq!(trial(TRIAL_MS / 2), (1.0, 2));
        assert!(trial(-50).0 == 0.0 && trial(TRIAL_MS * 3).0 == 0.0);
    }
}
