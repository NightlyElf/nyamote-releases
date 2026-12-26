//! The Height integration: the avatar goes a step bigger or smaller when the wearer says so or presses a
//! button, and when someone close to them says so if they allowed that.

use std::time::{Duration, Instant};

use nyamote_protocol::rules::{JACKAL_HEIGHTS, JACKAL_SCALE};
use nyamote_protocol::{ParamInfo, Value};
use serde::Serialize;

use super::{Action, Engine, OscOut};
use crate::integrations::HeightSettings;
use crate::speech::size::{Want, Way};
use crate::speech::State;

/// VRChat takes a moment to tell the new height; until then the next step starts from what was sent.
const SETTLE: Duration = Duration::from_secs(2);
/// Heights VRChat takes, in metres.
const VRCHAT: (f32, f32) = (0.1, 100.0);

/// What came of a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Did {
    Moved,
    /// Already as big or small as the wearer allows.
    Limit,
    /// VRChat hasn't told the height yet.
    NoHeight,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Said {
    /// Unix seconds.
    pub at: i64,
    pub way: Way,
    /// The wearer said it; else someone near them.
    pub mine: bool,
    pub loud: u8,
    pub did: Did,
}

/// Why nobody else is listened to although the wearer turned it on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Paused {
    Safety,
    PanelLock,
}

/// The Height integration as the window shows it.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct HeightLive {
    pub meters: Option<f32>,
    /// The avatar has the Jackal Scaling System, so that one is used.
    pub jackal: bool,
    pub paused: Option<Paused>,
    pub state: State,
    pub last: Option<Said>,
}

#[derive(Debug, Default)]
pub(super) struct Size {
    /// The eye height VRChat told last.
    meters: Option<f32>,
    sent: Option<(f32, Instant)>,
    /// Whom the listener was told to listen to.
    want: Option<Want>,
}

impl Size {
    pub fn reported(&mut self, meters: f32) {
        if meters.is_finite() && meters > 0.0 {
            self.meters = Some(meters);
        }
    }

    /// Another avatar has its own height.
    pub fn forget(&mut self) {
        (self.meters, self.sent) = (None, None);
    }

    fn now(&self, now: Instant) -> Option<f32> {
        self.sent.filter(|(_, t)| now.duration_since(*t) < SETTLE).map(|s| s.0).or(self.meters)
    }
}

/// The next height, if there is one inside the wearer's limits. It never jumps back into them the wrong way.
fn next(cur: f32, way: Way, s: &HeightSettings) -> Option<f32> {
    let by = 1.0 + f32::from(s.step.clamp(1, 100)) / 100.0;
    let to = match way {
        Way::Bigger => (cur * by).min(s.max).min(VRCHAT.1),
        Way::Smaller => (cur / by).max(s.min).max(VRCHAT.0),
    };
    let moves = match way {
        Way::Bigger => to > cur * 1.001,
        Way::Smaller => to < cur * 0.999,
    };
    (to.is_finite() && moves).then_some(to)
}

/// Jackal's next size preset that way.
fn next_jackal(cur: f32, way: Way, s: &HeightSettings) -> Option<u8> {
    let ok = |h: f32| h >= s.min - 1e-4 && h <= s.max + 1e-4;
    let i = match way {
        Way::Bigger => JACKAL_HEIGHTS.iter().position(|h| *h > cur * 1.01 && ok(*h)),
        Way::Smaller => JACKAL_HEIGHTS.iter().rposition(|h| *h < cur * 0.99 && ok(*h)),
    }?;
    Some(i as u8 + 1)
}

impl Engine {
    /// How tall the avatar is now, in metres, whatever scaled it. None: VRChat hasn't told yet.
    pub(super) fn tall(&self) -> Option<f32> {
        let jackal = self.avatar.as_ref().and_then(|a| {
            let preset = a.values.get(JACKAL_SCALE)?.as_f32() as usize;
            JACKAL_HEIGHTS.get(preset.checked_sub(1)?).copied()
        });
        jackal.or_else(|| self.size.now(Instant::now()))
    }

    /// Why others are not listened to now.
    fn size_paused(&self) -> Option<Paused> {
        if self.safe_mode || self.preg.more.vrc_safe {
            Some(Paused::Safety)
        } else if self.panel_lock {
            Some(Paused::PanelLock)
        } else {
            None
        }
    }

    /// The height listens at all: speech recognition is on, and used for it.
    fn size_voice(&self) -> bool {
        let s = &self.integ.settings;
        s.speech.enabled && s.height.enabled && s.height.voice
    }

    fn others_heard(&self) -> bool {
        self.integ.settings.height.others && self.size_voice() && self.status.experiment && self.size_paused().is_none()
    }

    /// Tell the listener whom to listen to. A pause closes VRChat's sound.
    pub(super) fn size_watch(&mut self, out: &mut Vec<Action>) {
        let s = &self.integ.settings;
        let (mine, others) = (self.size_voice() && s.height.mic, self.others_heard());
        let words = self.kink_phrases();
        let some = mine || others || words.iter().any(|w| !w.is_empty());
        let want = some.then(|| Want { lang: s.speech.lang, second: s.speech.second(), mine, others, loud: s.height.loud.min(100), words });
        if self.size.want != want {
            self.size.want = want.clone();
            out.push(Action::SizeVoice(want));
        }
    }

    pub(super) fn on_size_said(&mut self, way: Way, mine: bool, loud: u8, out: &mut Vec<Action>) {
        // It may have been turned off while the word was on its way.
        if !(if mine { self.size_voice() && self.integ.settings.height.mic } else { self.others_heard() }) {
            return;
        }
        let did = self.resize(way, out);
        let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        self.status.integrations.height.last = Some(Said { at, way, mine, loud, did });
    }

    /// The window's Bigger and Smaller buttons.
    pub fn size_pressed(&mut self, way: Way) -> Vec<Action> {
        let mut out = Vec::new();
        if self.integ.settings.height.enabled {
            self.resize(way, &mut out);
        }
        out
    }

    /// The Jackal Scaling System on this avatar, if there is one. Its OSC program does the scaling.
    fn jackal(&self) -> Option<&ParamInfo> {
        self.avatar.as_ref()?.params.get(JACKAL_SCALE).filter(|p| p.access.writable())
    }

    fn resize(&mut self, way: Way, out: &mut Vec<Action>) -> Did {
        let s = self.integ.settings.height.clone();
        let now = Instant::now();
        let cur = self.size.now(now);
        match self.jackal().map(|p| p.kind) {
            None => {
                let Some(cur) = cur else { return Did::NoHeight };
                let Some(to) = next(cur, way, &s) else { return Did::Limit };
                self.size.sent = Some((to, now));
                out.push(Action::Osc(OscOut::Height(to)));
            }
            Some(kind) => {
                let Some(a) = self.avatar.as_mut() else { return Did::NoHeight };
                // 0 is the avatar's own size, which only VRChat knows.
                let preset = a.values.get(JACKAL_SCALE).map_or(0, |v| v.as_f32() as usize);
                let cur = preset.checked_sub(1).and_then(|i| JACKAL_HEIGHTS.get(i)).copied().or(cur);
                let Some(cur) = cur else { return Did::NoHeight };
                let Some(i) = next_jackal(cur, way, &s) else { return Did::Limit };
                let value = Value::Int(i32::from(i)).coerce(kind);
                // VRChat's echo is then not a change.
                a.values.insert(JACKAL_SCALE.to_owned(), value);
                out.push(Action::Osc(OscOut::Param { name: JACKAL_SCALE.to_owned(), value }));
            }
        }
        Did::Moved
    }

    pub(super) fn height_view(&self) -> HeightLive {
        if !self.integ.settings.height.enabled {
            return HeightLive::default();
        }
        HeightLive {
            // Rounded, so the window isn't redrawn for a hair.
            meters: self.size.meters.map(|m| (m * 100.0).round() / 100.0),
            jackal: self.jackal().is_some(),
            paused: self.size_paused().filter(|_| self.integ.settings.height.others),
            ..self.status.integrations.height.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{desc_with, ready};
    use super::*;
    use crate::integrations::Event;
    use crate::speech::SpeechEvent;
    use nyamote_protocol::bridge::ServerMsg;
    use nyamote_protocol::rules::{jackal_index, HEIGHT_PARAM};
    use nyamote_protocol::ParamKind;

    fn rig(f: impl FnOnce(&mut HeightSettings)) -> Engine {
        let mut e = ready();
        let mut s = e.integrations().clone();
        s.height.enabled = true;
        s.height.voice = true;
        s.speech.enabled = true;
        f(&mut s.height);
        e.set_integrations(s);
        e
    }

    fn say(e: &mut Engine, way: Way, mine: bool) -> Vec<OscOut> {
        let out = e.on_integration(Event::Speech(SpeechEvent::Size { way, mine, loud: 60 }), Instant::now());
        out.into_iter().filter_map(|a| if let Action::Osc(o) = a { Some(o) } else { None }).collect()
    }

    fn watch(e: &mut Engine) -> Vec<Option<(bool, bool)>> {
        e.sps_tick(1_790_000_000_000).0.into_iter().filter_map(|a| if let Action::SizeVoice(w) = a { Some(w.map(|w| (w.mine, w.others))) } else { None }).collect()
    }

    #[test]
    fn steps_add_up_and_stop_at_the_limits() {
        let mut e = rig(|h| (h.step, h.max) = (50, 4.0));
        assert!(say(&mut e, Way::Bigger, true).is_empty());
        assert_eq!(e.height_view().last.unwrap().did, Did::NoHeight);
        e.on_param(HEIGHT_PARAM, Value::Float(2.0));
        assert_eq!(say(&mut e, Way::Bigger, true), [OscOut::Height(3.0)]);
        // VRChat has not answered yet: the next one goes on from there.
        assert_eq!(say(&mut e, Way::Bigger, true), [OscOut::Height(4.0)]);
        assert!(say(&mut e, Way::Bigger, true).is_empty());
        assert_eq!(e.height_view().last.unwrap().did, Did::Limit);
        assert_eq!(e.size_pressed(Way::Smaller), [Action::Osc(OscOut::Height(4.0 / 1.5))]);
    }

    #[test]
    fn past_a_limit_it_only_goes_back() {
        let s = HeightSettings { min: 1.0, max: 2.0, ..Default::default() };
        assert_eq!(next(5.0, Way::Bigger, &s), None);
        assert!(next(5.0, Way::Smaller, &s).is_some_and(|h| h < 5.0 && h > 2.0));
        assert_eq!(next(0.5, Way::Smaller, &s), None);
        assert_eq!(next_jackal(5.0, Way::Bigger, &s), None);
        assert_eq!(next(f32::NAN, Way::Bigger, &s), None);
    }

    #[test]
    fn jackal_goes_to_its_next_size() {
        let mut e = rig(|_| ());
        assert!(!e.height_view().jackal);
        // Found by itself on the avatar.
        e.on_avatar(desc_with(&[(JACKAL_SCALE, ParamKind::Int), (HEIGHT_PARAM, ParamKind::Float)]));
        e.on_param(HEIGHT_PARAM, Value::Float(1.5));
        let set = |i| [OscOut::Param { name: JACKAL_SCALE.into(), value: Value::Int(i) }];
        assert_eq!(say(&mut e, Way::Bigger, true), set(9), "2 m");
        assert_eq!(say(&mut e, Way::Bigger, true), set(10));
        assert_eq!(say(&mut e, Way::Smaller, true), set(9));
        assert_eq!(say(&mut e, Way::Smaller, true), set(8), "0.8 m");
        assert_eq!(e.tall(), Some(0.8), "Jackal's size, not the eye height VRChat tells");
        assert_eq!(jackal_index(0.8, 0.2, 5.0), Some(8));
    }

    #[test]
    fn others_only_when_allowed() {
        let mut e = rig(|h| h.others = true);
        e.on_param(HEIGHT_PARAM, Value::Float(1.0));
        assert_eq!(watch(&mut e), [Some((true, false))]);
        assert!(say(&mut e, Way::Bigger, false).is_empty(), "their group may not");
        e.on_server(ServerMsg::Features { experiment: true }, Instant::now());
        assert_eq!(watch(&mut e), [Some((true, true))]);
        assert_eq!(say(&mut e, Way::Bigger, false).len(), 1);

        e.set_safe_mode(true);
        assert_eq!(watch(&mut e), [Some((true, false))], "a pause closes VRChat's sound");
        assert_eq!(e.height_view().paused, Some(Paused::Safety));
        assert!(say(&mut e, Way::Bigger, false).is_empty());
        assert_eq!(say(&mut e, Way::Bigger, true).len(), 1, "the wearer still can");
        e.set_safe_mode(false);
        assert_eq!(watch(&mut e), [Some((true, true))]);

        let mut s = e.integrations().clone();
        s.speech.enabled = false;
        e.set_integrations(s);
        assert_eq!(watch(&mut e), [None]);
        assert!(say(&mut e, Way::Bigger, true).is_empty());
    }
}
