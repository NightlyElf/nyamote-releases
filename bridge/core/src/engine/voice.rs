//! Saying "I'm cumming": the listener runs only while someone is in the wearer or the wearer in someone, and only when
//! something uses it. Pregnancy, SPS stats and the cum effect each have their own switch for that. Only the wearer's
//! own microphone ever counts; everyone else is listed and nothing more. Everything the listeners tell comes in here.

use std::collections::BTreeMap;

use nyamote_protocol::rules::PREG_DEPTH;

use super::{Action, Engine};
use crate::depth::{Zone, ZoneKind};
use crate::integrations::xsoverlay::Topic;
use crate::speech::{phrases, Heard, Kind, Lang, MicUse, Outcome, Pack, Quiet, SpeechEvent, SpeechLive, SpeechSettings};

/// Deeper than this is contact.
const IN: f32 = 0.05;
/// It listens this long after the last contact, in ms.
const LISTEN_FOR: i64 = 15_000;
/// Two phrases that count are at least this far apart.
const SAID_AGAIN: i64 = 60_000;
/// The recogniser may need this long to tell what was said.
const SAY_LATE: i64 = 5_000;
/// Phrases the window lists.
const HEARD_KEPT: usize = 20;

#[derive(Debug, Default)]
pub(super) struct Voice {
    /// What the listener was last told.
    told: (Option<SpeechSettings>, bool),
    /// When a phrase last would have counted, for someone in the wearer and for the wearer in someone.
    said_in: Option<i64>,
    said_out: Option<i64>,
    /// The last contact in a socket that counts, and of the wearer's plug.
    in_at: Option<i64>,
    out_at: Option<i64>,
    now: i64,
    /// How many listeners have the microphone open for each use.
    mics: BTreeMap<MicUse, u32>,
}

/// What uses it, now that it is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Uses {
    pregnancy: bool,
    stats: bool,
    effect: bool,
    /// The wearer asked for permission, or a stream counts the minutes: their own finish matters without anyone in them.
    waits: bool,
}

impl Uses {
    fn any(self) -> bool {
        self.pregnancy || self.stats || self.effect || self.waits
    }
}

impl Engine {
    fn voice_uses(&self) -> Uses {
        let a = &self.integ.settings.adult;
        Uses { pregnancy: a.pregnancy.enabled && a.pregnancy.voice, stats: a.sps.enabled && a.sps.voice, effect: a.sps.enabled && a.sps.effect.on && a.sps.effect.voice, waits: self.integ.settings.speech.cum.mic && (self.calm_waits() || self.stream_waits()) }
    }

    /// Switched on, and something uses it. The avatar's zones are read for it then.
    pub(super) fn voice_on(&self) -> bool {
        let s = &self.integ.settings.speech;
        s.enabled && s.cum.enabled && self.voice_uses().any()
    }

    /// Tell the listener when it is wanted, and when someone is in, or the wearer in someone.
    pub(super) fn voice_watch(&mut self, out: &mut Vec<Action>, zones: &[Zone], depths: &[[f32; 2]], now: i64) {
        let v = &self.integ.settings.speech;
        let (cfg, on, uses) = (v.cum.clone(), self.voice_on(), self.voice_uses());
        let (lang, second) = (v.lang, v.second());
        let own = self.avatar_value(PREG_DEPTH).map(|v| v.as_f32()).is_some_and(|d| d > IN);
        let touch = |want: &dyn Fn(&Zone) -> bool| zones.iter().zip(depths).any(|(z, d)| d[1] > IN && want(z));
        // Someone finishing in the wearer matters to the pregnancy only.
        let into = uses.pregnancy && (own || touch(&|z| self.counts(z)));
        let plug = touch(&|z| z.kind == ZoneKind::Plug);
        let has = (uses.pregnancy && (self.avatar_has(PREG_DEPTH) || zones.iter().any(|z| self.counts(z)))) || (cfg.plug && zones.iter().any(|z| z.kind == ZoneKind::Plug));
        let away = self.preg.loading || self.avatar.is_none();
        let quiet = if away {
            Quiet::NoAvatar
        } else if plug && !cfg.plug {
            Quiet::PlugOff
        } else if touch(&|_| true) {
            Quiet::OtherSocket
        } else if !has {
            Quiet::NoZones
        } else {
            Quiet::NoContact
        };
        let v = &mut self.voice;
        v.now = now;
        if away || !on {
            (v.in_at, v.out_at) = (None, None);
        } else {
            v.in_at = if into { Some(now) } else { v.in_at };
            v.out_at = if plug && cfg.plug { Some(now) } else { v.out_at };
        }
        let near = uses.waits && on || [v.in_at, v.out_at].into_iter().flatten().any(|t| now - t <= LISTEN_FOR);
        // What the listener has no use for would only start it again.
        let settings = on.then(|| {
            let s = SpeechSettings { lang, second, plug: false, counts: false, ..cfg };
            SpeechSettings { learned: self.taught_phrases(&s), ..s }
        });
        if self.voice.told != (settings.clone(), near) {
            self.voice.told = (settings.clone(), near);
            if settings.is_none() {
                // The language pack is not only for this.
                let was = std::mem::take(&mut self.status.integrations.speech);
                self.status.integrations.speech = SpeechLive { pack: was.pack, mb: was.mb, pack2: was.pack2, mb2: was.mb2, ..SpeechLive::default() };
            }
            out.push(Action::Speech { settings, near });
        }
        if on && self.status.integrations.speech.quiet != quiet {
            self.status.integrations.speech.quiet = quiet;
            self.push_apps(out);
        }
    }

    /// What comes of a phrase that counts.
    fn voice_said(&mut self, mic: bool, out: &mut Vec<Action>) -> Outcome {
        let (now, uses) = (self.voice.now, self.voice_uses());
        let since = |t: Option<i64>| t.is_some_and(|t| now - t <= LISTEN_FOR + SAY_LATE);
        let again = |t: Option<i64>| t.is_some_and(|t| now - t < SAID_AGAIN);
        // The wearer's own voice, while they are in someone: that is them finishing.
        if mic && since(self.voice.out_at) {
            let (sires, stats, effect) = (uses.pregnancy && self.sires(), uses.stats && self.sps_cock(), uses.effect && self.sps_cock());
            if !sires && !stats && !effect {
                return Outcome::No;
            }
            if self.integ.settings.speech.cum.mine_counts() {
                let more = self.vore_boost() > 1.0;
                let counted = stats && self.sps_said(out, now, None);
                let sired = sires && self.sire_said(out, now, None);
                let shown = effect && self.cum_start(out, true, more, None);
                if counted || sired || shown {
                    self.close_came(out);
                }
                return match counted || sired || shown {
                    true => Outcome::Counted,
                    false if sires || stats => Outcome::Already,
                    false => Outcome::No,
                };
            }
            if again(self.voice.said_out) {
                return Outcome::No;
            }
            self.voice.said_out = Some(now);
            return Outcome::Would;
        }
        // With someone in them there is nothing to count but this.
        if mic && since(self.voice.in_at) {
            self.close_came(out);
        }
        // Nobody else's voice ever counts.
        if !uses.pregnancy || !since(self.voice.in_at) || !self.preg_could() || again(self.voice.said_in) {
            return Outcome::No;
        }
        self.voice.said_in = Some(now);
        Outcome::Would
    }

    /// For the window, with the usual phrases of the picked language.
    pub(super) fn speech_view(&self) -> SpeechLive {
        let lang = self.integ.settings.speech.lang;
        SpeechLive {
            count: phrases::usual(lang, Kind::Count).to_vec(),
            close: phrases::usual(lang, Kind::Close).to_vec(),
            ..self.status.integrations.speech.clone()
        }
    }

    /// What has the microphone open now.
    pub(super) fn mics(&self) -> Vec<MicUse> {
        self.voice.mics.iter().filter(|(_, n)| **n > 0).map(|(u, _)| *u).collect()
    }

    /// The listener has nothing to work with yet, or gave up.
    pub fn speech_waits_for_pack(&self, lang: Lang) -> bool {
        let live = &self.status.integrations.speech;
        self.voice.told.0.as_ref().is_some_and(|s| (s.lang == lang && live.pack != Pack::Ready) || (s.second == Some(lang) && live.pack2 != Pack::Ready))
    }

    pub(super) fn on_speech(&mut self, ev: SpeechEvent, out: &mut Vec<Action>) {
        // What the wearer says to teach it does nothing else.
        if self.teach_deaf(&ev) {
            return;
        }
        match ev {
            SpeechEvent::State(s) => self.status.integrations.speech.state = s,
            SpeechEvent::Pack(lang, p, mb) => {
                let (v, live) = (&self.integ.settings.speech, &mut self.status.integrations.speech);
                if v.lang == lang {
                    (live.pack, live.mb) = (p, mb);
                } else if v.second() == Some(lang) {
                    (live.pack2, live.mb2) = (p, mb);
                }
            }
            SpeechEvent::Better(p, mb) => {
                let live = &mut self.status.integrations.speech;
                (live.better, live.better_mb) = (p, mb);
            }
            SpeechEvent::SizeState(s) => {
                self.kink_ear(s.clone());
                self.status.integrations.height.state = s;
            }
            SpeechEvent::Word(n) => self.on_kink_word(n, out),
            SpeechEvent::WordsUnknown(list) => self.kink_unknown(list),
            SpeechEvent::Size { way, mine, loud } => self.on_size_said(way, mine, loud, out),
            SpeechEvent::CaptionState(s) => self.status.integrations.caption.state = s,
            SpeechEvent::Caption { text, end } => self.on_caption(&text, end),
            SpeechEvent::Unknown(list) => self.status.integrations.speech.unknown = list,
            SpeechEvent::Mic(what, open) => {
                let n = self.voice.mics.entry(what).or_default();
                *n = if open { n.saturating_add(1) } else { n.saturating_sub(1) };
            }
            SpeechEvent::TeachState(id, s) => self.on_teach_state(id, s, out),
            SpeechEvent::Taught(id, text) => self.on_taught(id, &text, out),
            SpeechEvent::Heard { kind, phrase, mic } => {
                // It may have been turned off while the words were on their way.
                if !self.voice_on() || (mic && !self.integ.settings.speech.cum.mic) {
                    return;
                }
                let since = |t: Option<i64>| t.is_some_and(|t| self.voice.now - t <= LISTEN_FOR + SAY_LATE);
                let waits = self.voice_uses().waits;
                // It listens only for the wearer then, so nobody else's words are looked at.
                if waits && !mic && !since(self.voice.in_at) && !since(self.voice.out_at) {
                    return;
                }
                let outcome = if kind == Kind::Count { self.voice_said(mic, out) } else { Outcome::No };
                if waits && mic && kind == Kind::Count {
                    self.close_came(out);
                }
                let list = &mut self.status.integrations.speech.heard;
                list.insert(0, Heard { at: self.voice.now, kind, phrase: phrase.clone(), mic, outcome });
                list.truncate(HEARD_KEPT);
                match outcome {
                    Outcome::Counted => self.vr(out, Topic::Speech, 0, "Counted", format!("Heard \"{phrase}\".")),
                    Outcome::Would => self.vr(out, Topic::Speech, 0, "Not counted", format!("Heard \"{phrase}\". Only your own voice can count.")),
                    Outcome::Already | Outcome::No => {}
                }
            }
        }
        self.push_apps(out);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::super::tests::{desc_with, male, ready};
    use super::super::Vrc;
    use super::*;
    use crate::finish::Came;
    use crate::integrations::{Event, IntegrationSettings};
    use nyamote_protocol::tuning::Tuning;
    use nyamote_protocol::ParamKind::{self, Bool, Float};
    use nyamote_protocol::Value;

    const T0: i64 = 1_800_000_000_000;
    const PLUG: &str = "OGB/Pen/Pop/PenOthers";
    const HAND: &str = "OGB/Orf/Hand/PenOthers";
    const PUSSY: &str = "OGB/Orf/Pussy/PenOthers";

    struct Rig {
        e: Engine,
        now: i64,
    }

    impl Rig {
        /// Everything that uses it is on, and so is the wearer's own voice.
        fn new(params: &[(&str, ParamKind)], change: impl Fn(&mut IntegrationSettings)) -> Self {
            let mut e = ready();
            e.set_vrchat(Vrc::Files);
            let mut s = IntegrationSettings::default();
            male(&mut s);
            s.speech.enabled = true;
            s.speech.cum = SpeechSettings { enabled: true, mic: true, plug: true, counts: true, ..Default::default() };
            s.adult.sps.enabled = true;
            s.adult.sps.voice = true;
            s.adult.pregnancy.enabled = true;
            s.adult.pregnancy.voice = true;
            s.adult.pregnancy.plan.run = true;
            s.adult.pregnancy.plan.sire = true;
            change(&mut s);
            e.set_integrations(s);
            e.try_tuning(Some(Tuning { sire: 100, ..Tuning::default() }));
            e.preg_tick(T0);
            e.on_avatar(desc_with(params));
            let mut r = Self { e, now: T0 };
            r.run(11);
            r
        }

        fn run(&mut self, secs: i64) -> Vec<Action> {
            (0..secs * 20)
                .flat_map(|i| {
                    self.now += 50;
                    let mut out = self.e.sps_tick(self.now).0;
                    if i % 10 == 9 {
                        out.extend(self.e.preg_tick(self.now));
                    }
                    out
                })
                .collect()
        }

        fn set(&mut self, name: &str, v: f32) {
            self.e.on_param(name, Value::Float(v));
        }

        fn heard(&mut self, mic: bool) -> Outcome {
            let ev = SpeechEvent::Heard { kind: Kind::Count, phrase: "I'm cumming".into(), mic };
            self.e.on_integration(Event::Speech(ev), Instant::now());
            self.e.status.integrations.speech.heard.first().map_or(Outcome::No, |h| h.outcome)
        }

        fn came(&self) -> u64 {
            u64::from(self.e.sps_view(self.now).total.came)
        }

        fn sired(&self) -> usize {
            self.e.preg_book().others.len()
        }

        fn change(&mut self, f: impl FnOnce(&mut IntegrationSettings)) {
            let mut s = self.e.integrations().clone();
            f(&mut s);
            self.e.set_integrations(s);
        }
    }

    /// An avatar with a plug and no pregnancy system, in someone.
    fn in_someone(change: impl Fn(&mut IntegrationSettings)) -> Rig {
        let mut r = Rig::new(&[(PLUG, Float), (HAND, Float)], change);
        r.set(PLUG, 0.6);
        r.run(2);
        r
    }

    fn told(out: &[Action]) -> Vec<(bool, bool)> {
        out.iter().filter_map(|a| if let Action::Speech { settings, near } = a { Some((settings.is_some(), *near)) } else { None }).collect()
    }

    #[test]
    fn it_listens_only_while_someone_is_in() {
        let mut r = Rig::new(&[("Pregnancy/Stage", Float), (PUSSY, Float)], |_| ());
        assert!(!r.e.voice.told.1);
        r.set(PUSSY, 0.5);
        assert_eq!(told(&r.run(5)), [(true, true)]);
        let ev = SpeechEvent::Heard { kind: Kind::Close, phrase: "so close".into(), mic: false };
        r.e.on_integration(Event::Speech(ev), Instant::now());
        assert_eq!(r.e.status.integrations.speech.heard[0].outcome, Outcome::No);
        assert_eq!(r.heard(false), Outcome::Would);
        assert_eq!(r.heard(false), Outcome::No, "the same one");
        assert!(!r.e.preg_view().asking && r.e.preg_book().others.is_empty() && r.came() == 0, "someone else's voice only shows");
        r.set(PUSSY, 0.0);
        assert!(told(&r.run(10)).is_empty());
        assert_eq!(told(&r.run(10)), [(true, false)]);
        r.change(|s| s.speech.cum.enabled = false);
        assert_eq!(told(&r.run(1)), [(false, false)]);
    }

    #[test]
    fn nothing_listens_when_nothing_uses_it() {
        let mut r = in_someone(|s| (s.adult.sps.voice, s.adult.pregnancy.voice) = (false, false));
        assert_eq!(r.e.voice.told, (None, false));
        assert_eq!((r.heard(true), r.came(), r.sired()), (Outcome::No, 0, 0));
        assert!(r.e.status.integrations.speech.heard.is_empty(), "it isn't even listed");
        r.change(|s| s.adult.sps.voice = true);
        r.run(1);
        assert!(r.e.voice.told.1);
        r.change(|s| s.speech.enabled = false);
        r.run(1);
        assert_eq!(r.e.voice.told, (None, false));
        // Someone in a socket is no matter to the stats and the effect.
        let mut r = Rig::new(&[(PUSSY, Float), (PLUG, Float)], |s| s.adult.pregnancy.voice = false);
        r.set(PUSSY, 0.6);
        r.run(2);
        assert_eq!((r.e.voice.told.1, r.e.status.integrations.speech.quiet), (false, Quiet::OtherSocket));
    }

    #[test]
    fn it_works_without_pregnancy() {
        let mut r = Rig::new(&[("OGB_ENABLED", Bool), (PLUG, Float)], |s| s.adult.pregnancy = Default::default());
        assert_eq!(r.e.avatar_value("OGB_ENABLED"), Some(Value::Bool(true)), "the contacts are woken for it");
        r.set(PLUG, 0.6);
        assert_eq!(told(&r.run(1)), [(true, true)]);
        assert_eq!(r.heard(false), Outcome::No);
        assert_eq!((r.heard(true), r.came()), (Outcome::Counted, 1));

        // Only for the effect: nothing else keeps the avatar's contacts awake then.
        let mut r = Rig::new(&[("OGB_ENABLED", Bool), (PLUG, Float), ("Cock_Shoot", Bool)], |s| {
            s.adult.pregnancy = Default::default();
            (s.adult.sps.voice, s.adult.sps.effect.on, s.adult.sps.effect.voice) = (false, true, true);
        });
        r.set(PLUG, 0.6);
        r.run(1);
        assert_eq!((r.heard(true), r.came()), (Outcome::Counted, 0), "the effect, and no number");
        assert_eq!(r.e.avatar_value("Cock_Shoot"), Some(Value::Bool(true)));
    }

    #[test]
    fn each_use_has_its_own_switch() {
        for (sps, preg) in [(true, false), (false, true), (true, true)] {
            let mut r = in_someone(|s| (s.adult.sps.voice, s.adult.pregnancy.voice) = (sps, preg));
            assert_eq!(r.heard(true), Outcome::Counted);
            assert_eq!((r.came(), r.sired()), (sps.into(), preg.into()));
        }
    }

    #[test]
    fn the_wearers_own_voice_counts_while_they_are_in_someone() {
        let mut r = in_someone(|_| {});
        assert!(r.e.voice.told.1, "it listens without a pregnancy system");
        assert_eq!(r.heard(false), Outcome::No, "someone else saying it is only listed");
        assert_eq!((r.came(), r.sired()), (0, 0));
        assert_eq!(r.heard(true), Outcome::Counted);
        assert_eq!((r.came(), r.sired()), (1, 1));
        assert_eq!(r.heard(true), Outcome::Already);
        r.run(61);
        assert_eq!(r.heard(true), Outcome::Counted);
        assert_eq!(r.came(), 2);

        r.set(PLUG, 0.0);
        r.run(14);
        assert!(r.e.voice.told.1);
        r.run(80);
        assert!(!r.e.voice.told.1);
        assert_eq!(r.heard(true), Outcome::No, "long out");
        assert_eq!(r.e.status.integrations.speech.quiet, Quiet::NoContact);
    }

    #[test]
    fn only_the_wearers_own_voice_starts_the_effect() {
        let on = |r: &Rig| r.e.avatar_value("Cock_Shoot").is_some_and(|v| v.as_f32() > 0.5);
        for (counts, voice) in [(true, true), (false, true), (true, false)] {
            let mut r = Rig::new(&[(PLUG, Float), ("Cock_Shoot", Bool)], |s| (s.adult.sps.effect.on, s.adult.sps.effect.voice, s.speech.cum.counts) = (true, voice, counts));
            r.set(PLUG, 0.6);
            r.run(1);
            r.heard(false);
            assert!(!on(&r), "someone else said it");
            r.heard(true);
            assert_eq!(on(&r), counts && voice, "only with My voice counts, and its own switch");
            r.run(6);
            assert!(!on(&r));
        }
    }

    #[test]
    fn a_guess_and_the_voice_are_one_time() {
        // The guess first, then the voice, and the other way around.
        for voice_first in [false, true] {
            let mut r = in_someone(|_| {});
            for d in [0.9, 0.3].repeat(16).into_iter().chain([0.9]) {
                r.set(PLUG, d);
                r.now += 200;
                r.e.sps_tick(r.now);
            }
            if voice_first {
                assert_eq!(r.heard(true), Outcome::Counted);
            }
            r.run(4);
            r.set(PLUG, 0.0);
            r.run(3);
            assert_eq!((r.came(), r.sired()), (1, 1), "{voice_first}");
            assert_eq!(r.heard(true), Outcome::Already);
        }
    }

    #[test]
    fn the_voice_only_counts_when_that_is_switched_on() {
        let mut r = in_someone(|s| s.speech.cum.counts = false);
        assert_eq!(r.heard(true), Outcome::Would);
        assert_eq!((r.came(), r.sired()), (0, 0));

        // Turned on before 0.14, when the question only named sockets.
        let mut r = in_someone(|s| s.speech.cum.plug = false);
        assert!(!r.e.voice.told.1);
        assert_eq!(r.e.status.integrations.speech.quiet, Quiet::PlugOff);
        assert_eq!(r.heard(true), Outcome::No);
        r.set(PLUG, 0.0);
        r.set(HAND, 0.6);
        r.run(1);
        assert_eq!((r.e.voice.told.1, r.e.status.integrations.speech.quiet), (false, Quiet::OtherSocket));

        // Without the microphone there is no own voice.
        let mut r = in_someone(|s| s.speech.cum.mic = false);
        assert_eq!((r.heard(true), r.came()), (Outcome::No, 0));
    }

    #[test]
    fn saying_it_answers_the_question() {
        let mut r = in_someone(|s| s.adult.pregnancy.plan.came = Came::Ask);
        r.e.sps.cocks[0].sire.said(r.now);
        r.e.preg.more.asked = Some(r.now);
        assert_eq!(r.heard(true), Outcome::Counted);
        assert!(r.e.preg.more.asked.is_none());
        assert_eq!(r.sired(), 1);
    }

    #[test]
    fn it_shows_what_has_the_microphone() {
        let mut e = ready();
        let mut mic = |what, open| {
            e.on_integration(Event::Speech(SpeechEvent::Mic(what, open)), Instant::now());
            e.mics()
        };
        assert_eq!(mic(MicUse::Captions, true), [MicUse::Captions]);
        assert_eq!(mic(MicUse::Height, true), [MicUse::Height, MicUse::Captions]);
        // A new listener opens before the old one is gone.
        mic(MicUse::Height, true);
        assert_eq!(mic(MicUse::Height, false), [MicUse::Height, MicUse::Captions]);
        mic(MicUse::Height, false);
        assert_eq!(mic(MicUse::Height, false), [MicUse::Captions], "never below none");
    }
}
