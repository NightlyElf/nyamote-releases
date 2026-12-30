//! Asking before finishing, toys that ease off with the pulse, and aftercare: parts of the Kinks integration. All of it only ever
//! makes toys weaker or keeps things from starting. The one exception is the collar's punishment for finishing without a yes,
//! which the wearer turns on, and which goes through the same limits as the holder's button.

use std::time::Instant;

use nyamote_protocol::bridge::NoticeLevel;
use nyamote_protocol::kink::{Answer, Ask, AskNow};
use serde::Serialize;

use super::{Action, Engine};
use crate::integrations::xsoverlay::Topic;

/// A question waits this long for an answer, and a yes holds this long.
const ASK_FOR: i64 = 300_000;
const YES_FOR: i64 = 600_000;
/// One finish is often noticed in more than one way.
const CAME_GAP: i64 = 60_000;
/// How long the toys take to fade out, in ms.
const FADE: i64 = 20_000;
/// By itself aftercare begins this long after a finish.
const AFTER: i64 = 3_000;
/// Toys hear of a new share this often at most.
const EVERY: i64 = 200;
/// Seconds from nothing back to all of it.
const RISE: f32 = 30.0;

/// For the window.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct CalmLive {
    /// They asked and wait for an answer, until then in Unix ms.
    pub asked: Option<i64>,
    pub said: Option<(Answer, i64)>,
    pub care: Option<i64>,
    /// What is left of the toys, in percent.
    pub toys: u8,
}

#[derive(Debug)]
pub(super) struct Calm {
    asked: Option<i64>,
    said: Option<(Answer, i64)>,
    /// Aftercare: since when, and until when.
    care: Option<(i64, i64)>,
    /// The toys have faded out, and everything was stopped.
    still: bool,
    /// Aftercare begins by itself then.
    due: Option<i64>,
    came: Option<i64>,
    pace: f32,
    over: bool,
    /// What is left of every toy, 0 to 1.
    share: f32,
    shared_at: i64,
    now: i64,
}

impl Default for Calm {
    fn default() -> Self {
        Self { asked: None, said: None, care: None, still: false, due: None, came: None, pace: 1.0, over: false, share: 1.0, shared_at: 0, now: 0 }
    }
}

impl Engine {
    /// The last step before a toy: what is left of its level. [`Action::Toy`] still says what was wanted.
    pub fn toy_out(&self, level: f32) -> f32 {
        level * self.calm.share
    }

    /// Aftercare: nothing may start.
    pub(super) fn caring(&self) -> bool {
        self.calm.care.is_some()
    }

    /// Toys that run may still get weaker.
    pub(super) fn fading(&self) -> bool {
        self.caring() && !self.calm.still
    }

    /// Whoever holds the collar said no.
    pub(super) fn calm_denied(&self) -> bool {
        matches!(self.calm.said, Some((Answer::Denied, _)))
    }

    /// They asked, so their finish matters.
    pub(super) fn calm_waits(&self) -> bool {
        self.calm.asked.is_some() || self.calm.said.is_some()
    }

    pub(super) fn calm_status(&self) -> (Option<Ask>, Option<i64>) {
        let (c, k) = (&self.calm, &self.integ.settings.adult.kink);
        let secs = |ms: i64| ms.div_euclid(1000);
        let now = c.asked.map(|t| AskNow { said: None, until: secs(t) }).or(c.said.map(|(a, t)| AskNow { said: Some(a), until: secs(t) }));
        (k.ask.on.then_some(Ask { who: k.ask.who, now }), c.care.map(|t| secs(t.1)))
    }

    pub(super) fn calm_live(&self) -> CalmLive {
        let c = &self.calm;
        CalmLive { asked: c.asked, said: c.said, care: c.care.map(|t| t.1), toys: (c.share * 100.0).round() as u8 }
    }

    /// The wearer asks.
    pub(super) fn calm_ask(&mut self, out: &mut Vec<Action>) {
        if !self.integ.settings.adult.kink.is(|k| k.ask.on) || matches!(self.calm.said, Some((Answer::Yes, _))) {
            return;
        }
        if !self.devices_allowed() {
            return self.notice(out, NoticeLevel::Warn, "Nobody heard you".into(), if self.sharing { "Not right now." } else { "Start sharing first." }.into());
        }
        self.calm.asked = Some(self.calm.now + ASK_FOR);
        self.kink_soon();
    }

    pub(super) fn calm_answer(&mut self, out: &mut Vec<Action>, say: Answer) {
        let k = &self.integ.settings.adult.kink.ask;
        let min = |m: u8| i64::from(m.clamp(1, 60)) * 60_000;
        let long = match say {
            Answer::Yes => YES_FOR,
            Answer::NotYet => min(k.slow_min),
            Answer::Denied => min(k.deny_min),
        };
        self.calm.asked = None;
        self.calm.said = Some((say, self.calm.now + long));
        if say == Answer::Denied {
            self.kink_still(out);
            self.stream_still(out);
        }
    }

    /// Who answered is gone: what they said no longer holds the toys back.
    pub(super) fn calm_left(&mut self) {
        self.calm.said = self.calm.said.filter(|s| s.0 == Answer::Yes);
    }

    /// Nobody can answer now.
    pub(super) fn calm_quiet(&mut self) {
        (self.calm.asked, self.calm.due) = (None, None);
        self.calm_left();
    }

    /// The wearer finished, whatever showed it.
    pub(super) fn calm_came(&mut self, out: &mut Vec<Action>) {
        let k = self.integ.settings.adult.kink.clone();
        let now = self.calm.now;
        if !k.enabled || self.caring() || self.calm.came.is_some_and(|t| (0..CAME_GAP).contains(&(now - t))) {
            return;
        }
        self.calm.came = Some(now);
        let yes = matches!(self.calm.said, Some((Answer::Yes, _)));
        self.calm.asked = None;
        self.calm_left();
        if k.ask.on && k.ask.punish && !yes && self.devices_allowed() {
            self.kink_deal(out, &k.collar.punish, true, Instant::now());
            self.vr(out, Topic::Kinks, 0, "Punished", "You came without a yes.");
        }
        if k.care.on && k.care.after {
            self.calm.due = Some(now + AFTER);
        }
        self.kink_soon();
    }

    /// The toys start to fade. Everything else ends now, and nothing new starts.
    pub(super) fn care_start(&mut self, out: &mut Vec<Action>) {
        let care = &self.integ.settings.adult.kink.care;
        if !self.integ.settings.adult.kink.is(|k| k.care.on) || self.caring() {
            return;
        }
        let (now, min) = (self.calm.now, care.minutes.clamp(1, 60));
        let until = now + FADE + care.ms();
        self.kink_quiet(out);
        if self.integ.estim_active {
            out.extend(self.on_estim_stop(None));
        }
        self.vest_quiet(out);
        (self.calm.care, self.calm.still) = (Some((now, until)), false);
        self.vr(out, Topic::Kinks, 0, "Aftercare", format!("Nothing starts for {min} minutes."));
        self.kink_soon();
    }

    /// Over, or the wearer ends it.
    pub(super) fn care_end(&mut self) {
        (self.calm.care, self.calm.still) = (None, false);
        self.calm.share = self.calm.pace;
        self.kink_soon();
    }

    /// Called every ~50 ms, before the kinks.
    pub(super) fn calm_tick(&mut self, out: &mut Vec<Action>, now: i64) {
        let k = self.integ.settings.adult.kink.clone();
        let past = (now - self.calm.now).clamp(0, 1_000) as f32 / 1000.0;
        self.calm.now = now;
        // Also when the clock was set back.
        let over = |until: i64, most: i64| now >= until || until - now > most;
        let hour = 3_600_000;
        if !k.is(|k| k.ask.on) {
            (self.calm.asked, self.calm.said) = (None, None);
        }
        if self.calm.asked.is_some_and(|t| over(t, ASK_FOR)) {
            self.calm.asked = None;
            self.kink_soon();
        }
        if self.calm.said.is_some_and(|s| over(s.1, hour)) {
            self.calm.said = None;
            self.kink_soon();
        }
        // A punishment plays to its end first.
        if self.calm.due.is_some_and(|t| over(t, AFTER)) && !self.kink_deals() {
            self.calm.due = None;
            self.care_start(out);
        }
        if let Some((from, until)) = self.calm.care {
            if !k.is(|k| k.care.on) || over(until, FADE + hour) {
                self.care_end();
            } else if !self.calm.still && now - from >= FADE {
                self.calm.still = true;
                self.stream_rest(out, false);
            }
        }
        let bpm = self.status.integrations.heart_rate.filter(|_| k.enabled);
        self.calm.pace = k.pace.step(self.calm.pace, &mut self.calm.over, bpm, past);
        let slow = if matches!(self.calm.said, Some((Answer::NotYet, _))) { f32::from(k.ask.slow.min(100)) / 100.0 } else { 1.0 };
        let fade = self.calm.care.map_or(1.0, |(from, _)| 1.0 - ((now - from) as f32 / FADE as f32).clamp(0.0, 1.0));
        let to = self.calm.pace.min(slow).min(fade);
        let runs = !self.integ.toy_levels.is_empty() || self.preg.felt > 0.0;
        if !runs {
            self.calm.share = to;
        } else if to != self.calm.share && !(0..EVERY).contains(&(now - self.calm.shared_at)) {
            let secs = ((now - self.calm.shared_at).clamp(0, 1_000)) as f32 / 1000.0;
            self.calm.share = to.min(self.calm.share + secs / RISE);
            self.calm.shared_at = now;
            self.preg_toys(out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::kink::tests::{Rig, TOY};
    use super::*;
    use crate::engine::kink::KinkCmd;
    use crate::integrations::Event;
    use crate::kink::{Deal, KinkSettings, Word, WordDoes};
    use crate::speech::{Kind, SpeechEvent};
    use nyamote_protocol::bridge::{BridgeMsg, ServerMsg, ShockAction, StopReason};
    use nyamote_protocol::kink::{KinkAct, KinkWho};
    use nyamote_protocol::Value;

    fn say(s: Answer) -> KinkAct {
        KinkAct::Answer { say: s }
    }

    fn rig(change: impl Fn(&mut KinkSettings)) -> Rig {
        Rig::new(|k| {
            (k.ask.on, k.collar.on) = (true, true);
            k.collar.punish = Deal { shocker: "sh1".into(), act: ShockAction::Vibrate, power: 20, ..Deal::default() };
            change(k);
        })
    }

    /// A viewer moves the toy.
    fn toy(r: &mut Rig, level: f32) -> Vec<Action> {
        r.e.on_server(ServerMsg::ToyLevel { toy: TOY.into(), function: 0, level }, Instant::now())
    }

    /// What the toy really gets, last.
    fn felt(r: &Rig) -> f32 {
        r.e.toy_out(r.e.integ.toy_levels.values().copied().fold(0.0, f32::max))
    }

    fn shocks(out: &[Action]) -> usize {
        out.iter().filter(|a| matches!(a, Action::Shock { .. })).count()
    }

    fn came(r: &mut Rig) -> Vec<Action> {
        let mut out = r.e.kink_command(KinkCmd::Came);
        out.extend(r.run(1));
        out
    }

    #[test]
    fn only_the_holder_answers_and_only_when_asked() {
        let mut r = rig(|_| ());
        r.act(say(Answer::Denied), true);
        assert!(!r.e.denied(), "nobody asked");
        r.e.kink_command(KinkCmd::Ask);
        r.act(say(Answer::Denied), false);
        assert!(!r.e.denied(), "not the holder");
        toy(&mut r, 1.0);
        assert_eq!(felt(&r), 0.5);
        let out = r.act(say(Answer::Denied), true);
        assert!(r.e.denied() && out.iter().any(|a| matches!(a, Action::Toy { level: 0.0, .. })));
        assert!(toy(&mut r, 1.0).is_empty() && felt(&r) == 0.0);
        r.skip(301);
        assert!(!r.e.denied(), "it ends by itself");
        toy(&mut r, 1.0);
        assert_eq!(felt(&r), 0.5);
        // Off, it is gone at once.
        r.e.kink_command(KinkCmd::Ask);
        r.change(|k| k.ask.on = false);
        r.run(1);
        r.act(say(Answer::Denied), true);
        assert!(!r.e.denied());
    }

    #[test]
    fn not_yet_slows_the_toys_and_yes_gives_them_back() {
        let mut r = rig(|_| ());
        toy(&mut r, 1.0);
        r.e.kink_command(KinkCmd::Ask);
        r.act(say(Answer::NotYet), true);
        let out = r.run(1);
        assert!(out.iter().any(|a| matches!(a, Action::Toy { .. })), "it hears of it");
        assert!((felt(&r) - 0.15).abs() < 1e-6, "{}", felt(&r));
        toy(&mut r, 0.5);
        assert!((felt(&r) - 0.075).abs() < 1e-6, "a new level too");
        r.act(say(Answer::Yes), true);
        r.run(2);
        assert!(felt(&r) < 0.12, "not with a jump: {}", felt(&r));
        r.run(30);
        assert_eq!(felt(&r), 0.25);
        // Who said it left.
        let mut r = rig(|_| ());
        toy(&mut r, 1.0);
        r.e.kink_command(KinkCmd::Ask);
        r.act(say(Answer::Denied), true);
        r.act(KinkAct::Left, false);
        assert!(!r.e.denied());
    }

    #[test]
    fn asked_by_voice_after_the_trigger_words() {
        let mut r = rig(|k| (k.words.on, k.words.list) = (true, vec![Word { phrase: "red".into(), ..Default::default() }]));
        assert_eq!((r.e.kink_phrases().first().unwrap().as_str(), r.e.kink_phrases().last().unwrap().as_str()), ("red", "can i cum"));
        let at = r.e.kink_phrases().len() - 1;
        r.say(at);
        assert!(r.e.calm.asked.is_some() && !r.e.safe_mode);
        r.change(|k| k.words.on = false);
        assert_eq!(r.e.kink_phrases().len() - 1, at, "a word on its way never becomes another one");
        r.change(|k| k.ask.on = false);
        assert!(r.e.kink_phrases().is_empty());
    }

    #[test]
    fn without_a_yes_there_is_the_punishment() {
        let mut r = rig(|_| ());
        assert_eq!(shocks(&came(&mut r)), 0, "off until they want it");
        r.skip(61);
        r.change(|k| k.ask.punish = true);
        assert_eq!(shocks(&came(&mut r)), 1);
        assert_eq!(shocks(&came(&mut r)), 0, "the same finish, noticed twice");
        r.skip(61);
        r.e.kink_command(KinkCmd::Ask);
        r.act(say(Answer::Yes), true);
        assert_eq!(shocks(&came(&mut r)), 0);
        r.skip(61);
        assert_eq!(shocks(&came(&mut r)), 0, "a yes holds a while");
        r.skip(601);
        r.e.set_safe_mode(true);
        assert_eq!(shocks(&came(&mut r)), 0, "never in Safety mode");
    }

    #[test]
    fn their_own_voice_is_heard_while_they_wait_for_an_answer() {
        let mut r = rig(|k| k.ask.punish = true);
        r.settings(|s| (s.speech.cum.enabled, s.speech.cum.mic) = (true, true));
        let near = |out: &[Action]| out.iter().rev().find_map(|a| if let Action::Speech { settings, near } = a { Some(settings.is_some() && *near) } else { None });
        r.run(1);
        assert!(!r.e.voice_on());
        r.e.kink_command(KinkCmd::Ask);
        assert_eq!(near(&r.run(1)), Some(true));
        let hear = |r: &mut Rig, mic| r.e.on_integration(Event::Speech(SpeechEvent::Heard { kind: Kind::Count, phrase: "I'm cumming".into(), mic }), Instant::now());
        assert_eq!(shocks(&hear(&mut r, false)), 0, "someone else said it");
        assert_eq!(shocks(&hear(&mut r, true)), 1);
        assert_eq!(near(&r.run(1)), Some(false), "then the microphone is closed");
    }

    #[test]
    fn a_fast_heart_eases_the_toys_off() {
        let mut r = Rig::new(|k| k.pace.on = true);
        toy(&mut r, 1.0);
        r.e.status.integrations.heart_rate = Some(150);
        r.run(1);
        let some = felt(&r);
        assert!(some < 0.45 && some > 0.3, "{some}");
        r.run(5);
        assert!((felt(&r) - 0.05).abs() < 1e-6);
        r.e.status.integrations.heart_rate = Some(100);
        r.run(10);
        assert!(felt(&r) > 0.15 && felt(&r) < 0.3, "slowly: {}", felt(&r));
        r.run(30);
        assert_eq!(felt(&r), 0.5);
        r.change(|k| k.enabled = false);
        r.e.status.integrations.heart_rate = Some(190);
        r.run(5);
        assert_eq!(felt(&r), 0.5);
    }

    #[test]
    fn aftercare_fades_out_and_keeps_everything_still() {
        let mut r = rig(|k| {
            (k.care.on, k.bonds.on) = (true, true);
            (k.words.on, k.words.list) = (true, vec![Word { phrase: "enough".into(), does: WordDoes::Care, ..Default::default() }]);
        });
        r.act(KinkAct::Bond { id: 3, mins: 5 }, true);
        toy(&mut r, 1.0);
        r.say(0);
        assert_eq!(r.val("Cuffs"), 0.0, "bonds come off");
        assert!(r.act(KinkAct::Punish, true).is_empty());
        assert!(toy(&mut r, 1.0).is_empty(), "no stronger");
        r.run(10);
        assert!((0.2..0.3).contains(&felt(&r)), "{}", felt(&r));
        assert!(!toy(&mut r, 0.5).is_empty(), "but weaker");
        let out = r.run(11);
        assert!(r.e.integ.toy_levels.is_empty() && out.iter().any(|a| matches!(a, Action::Toy { level: 0.0, .. })));
        assert!(toy(&mut r, 0.1).is_empty() && r.e.body_quiet() && !r.e.devices_allowed());
        let told = out.iter().any(|a| matches!(a, Action::Server(BridgeMsg::Kinks { status: Some(s) }) if s.care.is_some()));
        assert!(told || r.e.calm_status().1.is_some());
        r.skip(595);
        assert!(r.e.caring());
        r.skip(10);
        assert!(!r.e.caring() && !toy(&mut r, 0.1).is_empty());
        // The wearer ends it early.
        r.e.kink_command(KinkCmd::Care { on: true });
        assert!(r.e.caring());
        r.e.kink_command(KinkCmd::Care { on: false });
        assert!(r.e.devices_allowed());
    }

    #[test]
    fn aftercare_by_itself_comes_after_the_punishment() {
        let mut r = rig(|k| {
            (k.care.on, k.care.after, k.ask.punish) = (true, true, true);
            k.collar.punish = Deal { buzz: 50, buzz_s: 8, ..Deal::default() };
        });
        came(&mut r);
        r.run(5);
        assert!(!r.e.caring() && felt(&r) > 0.0);
        r.run(4);
        assert!(r.e.caring());
        r.e.set_sharing(false, StopReason::Wearer);
        r.e.set_sharing(true, StopReason::Wearer);
        assert!(!r.e.devices_allowed(), "sharing again doesn't end it");
        assert!(r.e.on_server(ServerMsg::Set { name: "Kneel".into(), value: Value::Bool(true) }, Instant::now()).iter().any(|a| matches!(a, Action::Osc(_))), "the avatar itself goes on");
        assert_eq!(r.e.calm_status().0.unwrap().who, KinkWho::Collar);
    }
}
