//! "Teach it": a lesson for one phrase. The wearer says it a few times, and the spellings it can use are kept. Nothing
//! they say in the meantime does anything else, and the microphone closes by itself.

use serde::{Deserialize, Serialize};

use super::{Action, Engine};
use crate::kink::WordDoes;
use crate::speech::size::{spoken, Way};
use crate::speech::teach::{Book, Learned, Outcome, Target, Used, What, TIMES};
use crate::speech::{phrases, Kind, Pack, SpeechEvent, SpeechSettings, State};

/// A lesson is over after this, whatever its listener does, in ms.
const MOST: i64 = 60_000;
/// The other listeners may be behind: they still hear what was said for the lesson.
const TAIL: i64 = 2_000;

/// What the wearer can do from the window.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum TeachCmd {
    Start { target: Target },
    Stop,
    Forget { learned: Learned },
    ForgetAll,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct TeachLive {
    /// The lesson now.
    pub on: Option<Target>,
    pub state: State,
    /// The lesson now or before: which phrase, and what it heard each time.
    pub about: Option<Target>,
    pub heard: Vec<(String, Outcome)>,
    /// How often to say it.
    pub times: usize,
    pub learned: Vec<Learned>,
}

#[derive(Debug, Default)]
pub(super) struct Teach {
    book: Book,
    /// The phrase, and when the lesson began.
    on: Option<(Target, i64)>,
    /// Counts lessons, so a listener that ends late doesn't end the next one.
    id: u32,
    over_at: Option<i64>,
    about: Option<Target>,
    heard: Vec<(String, Outcome)>,
    state: State,
    now: i64,
}

impl Engine {
    pub fn set_voice_book(&mut self, book: Book) {
        self.teach.book = book;
    }

    /// Every phrase that means something now, in the first language.
    fn teach_used(&self) -> Vec<Used> {
        let s = &self.integ.settings;
        let cum = SpeechSettings { lang: s.speech.lang, ..s.speech.cum.clone() };
        let mut out = Vec::new();
        for kind in [Kind::Count, Kind::Close] {
            out.extend(phrases::chosen(&cum, kind).into_iter().map(|p| Used { target: Target { what: kind.into(), phrase: p.clone() }, text: p }));
        }
        for (way, p) in spoken(s.speech.lang) {
            out.push(Used { target: Target { what: (*way).into(), phrase: String::new() }, text: (*p).to_owned() });
        }
        let words = s.adult.kink.words.phrases().into_iter().filter(|p| !p.is_empty());
        out.extend(words.map(|p| Used { target: Target { what: What::Word, phrase: p.clone() }, text: p }));
        out
    }

    /// For the listener of cumming phrases.
    pub(super) fn taught_phrases(&self, s: &SpeechSettings) -> Vec<(Kind, String, String)> {
        let of = |kind: Kind| {
            phrases::chosen(s, kind).into_iter().flat_map(move |p| {
                let target = Target { what: kind.into(), phrase: p.clone() };
                self.teach.book.of(s.lang, &target).map(|said| (kind, p.clone(), said.to_owned())).collect::<Vec<_>>()
            })
        };
        of(Kind::Count).chain(of(Kind::Close)).collect()
    }

    /// For Bigger and Smaller.
    pub(super) fn taught_ways(&self) -> Vec<(Way, String)> {
        let lang = self.integ.settings.speech.lang;
        let of = |way: Way| self.teach.book.of(lang, &Target { what: way.into(), phrase: String::new() }).map(move |s| (way, s.to_owned())).collect::<Vec<_>>();
        of(Way::Bigger).into_iter().chain(of(Way::Smaller)).collect()
    }

    /// For trigger words, by their place in the list.
    pub(super) fn taught_words(&self, words: &[String]) -> Vec<(usize, String)> {
        let lang = self.integ.settings.speech.lang;
        let all = words.iter().enumerate().filter(|(_, w)| !w.is_empty());
        all.flat_map(|(n, w)| self.teach.book.of(lang, &Target { what: What::Word, phrase: w.clone() }).map(move |s| (n, s.to_owned())).collect::<Vec<_>>()).collect()
    }

    pub fn teach_command(&mut self, cmd: TeachCmd) -> Vec<Action> {
        let mut out = Vec::new();
        match cmd {
            TeachCmd::Start { target } => self.teach_start(target, &mut out),
            TeachCmd::Stop => self.teach_end(&mut out),
            TeachCmd::Forget { learned } => {
                if self.teach.book.forget(&learned) {
                    out.push(Action::SaveVoice(Box::new(self.teach.book.clone())));
                }
            }
            TeachCmd::ForgetAll => {
                self.teach.book.list.clear();
                self.teach.heard.clear();
                self.teach.about = None;
                out.push(Action::SaveVoice(Box::new(self.teach.book.clone())));
            }
        }
        out
    }

    fn teach_start(&mut self, mut target: Target, out: &mut Vec<Action>) {
        if matches!(target.what, What::Bigger | What::Smaller) {
            target.phrase.clear();
        } else if target.what == What::Word {
            target.phrase = crate::kink::said(&target.phrase);
        }
        let s = &self.integ.settings.speech;
        let ready = s.enabled && self.status.integrations.speech.pack == Pack::Ready;
        // Only a phrase that there is.
        if self.teach.on.is_some() || !ready || !self.teach_used().iter().any(|u| u.target == target) {
            return;
        }
        let lang = s.lang;
        let t = &mut self.teach;
        t.id = t.id.wrapping_add(1);
        t.on = Some((target.clone(), t.now));
        (t.about, t.state) = (Some(target), State::Loading);
        t.heard.clear();
        out.push(Action::Teach(Some((lang, t.id))));
    }

    /// The microphone closes. What it learned stays.
    fn teach_end(&mut self, out: &mut Vec<Action>) {
        let t = &mut self.teach;
        if t.on.take().is_some() {
            (t.over_at, t.state) = (Some(t.now), State::Off);
            out.push(Action::Teach(None));
        }
    }

    pub(super) fn teach_tick(&mut self, out: &mut Vec<Action>, now: i64) {
        self.teach.now = now;
        let late = self.teach.on.as_ref().is_some_and(|(_, since)| !(0..MOST).contains(&(now - since)));
        if late || !self.integ.settings.speech.enabled {
            self.teach_end(out);
        }
    }

    pub(super) fn on_teach_state(&mut self, id: u32, state: State, out: &mut Vec<Action>) {
        if id != self.teach.id || self.teach.on.is_none() {
            return;
        }
        if matches!(state, State::Off | State::Failed(_) | State::Unsupported) {
            self.teach_end(out);
        }
        self.teach.state = state;
    }

    pub(super) fn on_taught(&mut self, id: u32, text: &str, out: &mut Vec<Action>) {
        let Some((target, _)) = self.teach.on.clone().filter(|_| id == self.teach.id) else { return };
        let (lang, used) = (self.integ.settings.speech.lang, self.teach_used());
        let t = &mut self.teach;
        let got = t.book.hear(lang, &target, text, &used);
        if got == Outcome::Learned {
            out.push(Action::SaveVoice(Box::new(t.book.clone())));
        }
        t.heard.push((crate::kink::said(text), got));
        if t.heard.len() >= TIMES {
            self.teach_end(out);
        }
    }

    /// What the wearer says to teach it does nothing else, and neither does anyone else, until a moment after it.
    /// Only a safeword always works, unless it is the phrase being taught.
    pub(super) fn teach_deaf(&self, ev: &SpeechEvent) -> bool {
        if !matches!(ev, SpeechEvent::Heard { .. } | SpeechEvent::Size { .. } | SpeechEvent::Word(_) | SpeechEvent::Caption { .. }) {
            return false;
        }
        let t = &self.teach;
        if t.on.is_none() && !t.over_at.is_some_and(|at| (0..TAIL).contains(&(t.now - at))) {
            return false;
        }
        let SpeechEvent::Word(n) = ev else { return true };
        let words = &self.integ.settings.adult.kink.words;
        let taught = t.about.as_ref().filter(|a| a.what == What::Word).map(|a| a.phrase.as_str());
        !words.list.get(*n).is_some_and(|w| w.does == WordDoes::Stop && Some(crate::kink::said(&w.phrase).as_str()) != taught)
    }

    #[cfg(test)]
    pub(super) fn teach_id(&self) -> u32 {
        self.teach.id
    }

    pub(super) fn teach_view(&self) -> TeachLive {
        let t = &self.teach;
        TeachLive { on: t.on.as_ref().map(|o| o.0.clone()), state: t.state.clone(), about: t.about.clone(), heard: t.heard.clone(), times: TIMES, learned: t.book.list.clone() }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::super::tests::ready;
    use super::super::OscOut;
    use super::*;
    use crate::integrations::Event;
    use crate::kink::Word;
    use crate::speech::Lang;
    use nyamote_protocol::rules::HEIGHT_PARAM;
    use nyamote_protocol::Value;

    const T0: i64 = 1_800_000_000_000;

    fn rig() -> Engine {
        let mut e = ready();
        let mut s = e.integrations().clone();
        s.speech.enabled = true;
        (s.height.enabled, s.height.voice) = (true, true);
        s.adult.kink.enabled = true;
        s.adult.kink.words.on = true;
        s.adult.kink.words.list = [("Red", WordDoes::Stop), ("good girl", WordDoes::Free)].map(|(p, does)| Word { phrase: p.into(), does, ..Default::default() }).to_vec();
        e.set_integrations(s);
        e.on_param(HEIGHT_PARAM, Value::Float(1.0));
        ev(&mut e, SpeechEvent::Pack(Lang::En, Pack::Ready, 0));
        e.sps_tick(T0);
        e
    }

    fn ev(e: &mut Engine, ev: SpeechEvent) -> Vec<Action> {
        e.on_integration(Event::Speech(ev), Instant::now())
    }

    fn start(e: &mut Engine, what: What, phrase: &str) -> Vec<Action> {
        e.teach_command(TeachCmd::Start { target: Target { what, phrase: phrase.into() } })
    }

    fn mic(out: &[Action]) -> Vec<bool> {
        out.iter().filter_map(|a| if let Action::Teach(t) = a { Some(t.is_some()) } else { None }).collect()
    }

    fn wants(e: &mut Engine, now: i64) -> crate::speech::size::Want {
        e.sps_tick(now).0.into_iter().find_map(|a| if let Action::SizeVoice(w) = a { w } else { None }).expect("the listener hears of it")
    }

    #[test]
    fn a_lesson_ends_by_itself_and_is_used() {
        let mut e = rig();
        assert_eq!(mic(&start(&mut e, What::Bigger, "ignored")), [true]);
        assert_eq!(e.teach_view().on, Some(Target { what: What::Bigger, phrase: String::new() }));
        assert!(start(&mut e, What::Smaller, "").is_empty(), "one at a time");
        let id = e.teach.id;
        assert!(ev(&mut e, SpeechEvent::Taught(id + 1, "beggar".into())).iter().all(|a| !matches!(a, Action::SaveVoice(_))), "of another lesson");
        assert!(ev(&mut e, SpeechEvent::Taught(id, "beggar".into())).iter().any(|a| matches!(a, Action::SaveVoice(_))));
        ev(&mut e, SpeechEvent::Taught(id, "the".into()));
        assert_eq!(mic(&ev(&mut e, SpeechEvent::Taught(id, "bigger".into()))), [false], "three times is enough");
        let v = e.teach_view();
        assert_eq!(v.heard.iter().map(|h| h.1.clone()).collect::<Vec<_>>(), [Outcome::Learned, Outcome::Common, Outcome::Known]);
        assert_eq!((v.on, v.learned.len()), (None, 1));
        assert_eq!(wants(&mut e, T0 + 50).ways_too, [(Way::Bigger, "beggar".to_owned())]);
        let one = v.learned[0].clone();
        e.teach_command(TeachCmd::Forget { learned: one });
        assert!(wants(&mut e, T0 + 100).ways_too.is_empty() && e.teach_view().learned.is_empty());
    }

    #[test]
    fn it_never_stays_open() {
        let mut e = rig();
        start(&mut e, What::Bigger, "");
        assert!(mic(&e.sps_tick(T0 + 50_000).0).is_empty());
        assert_eq!(mic(&e.sps_tick(T0 + 61_000).0), [false], "whatever the listener does");
        start(&mut e, What::Bigger, "");
        assert_eq!(mic(&e.teach_command(TeachCmd::Stop)), [false]);
        start(&mut e, What::Bigger, "");
        let old = e.teach.id;
        ev(&mut e, SpeechEvent::TeachState(old - 1, State::Off));
        assert!(e.teach.on.is_some(), "the one before ended late");
        ev(&mut e, SpeechEvent::TeachState(old, State::Failed("No microphone.".into())));
        assert_eq!((e.teach.on.is_none(), e.teach_view().state), (true, State::Failed("No microphone.".into())));
        start(&mut e, What::Bigger, "");
        let mut s = e.integrations().clone();
        s.speech.enabled = false;
        e.set_integrations(s);
        assert_eq!(mic(&e.sps_tick(T0 + 61_050).0), [false]);
        assert!(start(&mut e, What::Bigger, "").is_empty(), "not while speech recognition is off");
    }

    #[test]
    fn only_a_phrase_that_there_is() {
        let mut e = rig();
        for (what, p) in [(What::Count, "hello"), (What::Word, "nope"), (What::Word, "")] {
            assert!(start(&mut e, what, p).is_empty(), "{p}");
        }
        assert_eq!(mic(&start(&mut e, What::Count, "I came")), [true]);
        e.teach_command(TeachCmd::Stop);
        assert_eq!(mic(&start(&mut e, What::Word, "Good  girl!")), [true], "as it was typed");
        let id = e.teach.id;
        ev(&mut e, SpeechEvent::Taught(id, "could curl".into()));
        assert_eq!(wants(&mut e, T0 + 50).words_too, [(1, "could curl".to_owned())]);
        let mut e = rig();
        ev(&mut e, SpeechEvent::Pack(Lang::En, Pack::Missing, 40));
        assert!(start(&mut e, What::Bigger, "").is_empty(), "needs the language pack");
    }

    #[test]
    fn nothing_else_happens_in_a_lesson() {
        let mut e = rig();
        let loud = |e: &mut Engine| {
            let mut out = Vec::new();
            out.extend(ev(e, SpeechEvent::Size { way: Way::Bigger, mine: true, loud: 90 }));
            out.extend(ev(e, SpeechEvent::Heard { kind: Kind::Count, phrase: "I came".into(), mic: true }));
            out.extend(ev(e, SpeechEvent::Caption { text: "bigger".into(), end: true }));
            out
        };
        start(&mut e, What::Word, "red");
        assert!(loud(&mut e).is_empty() && ev(&mut e, SpeechEvent::Word(0)).is_empty() && !e.safe_mode);
        assert!(e.caption_line().is_none());
        e.teach_command(TeachCmd::Stop);
        // The other listeners tell it a moment later.
        assert!(loud(&mut e).is_empty() && ev(&mut e, SpeechEvent::Word(0)).is_empty() && !e.safe_mode);
        e.sps_tick(T0 + 2_100);
        assert!(loud(&mut e).iter().any(|a| matches!(a, Action::Osc(OscOut::Height(_)))));

        // A safeword that isn't being taught works in the middle of it, and just after.
        for stop in [false, true] {
            e.set_safe_mode(false);
            start(&mut e, What::Bigger, "");
            if stop {
                e.teach_command(TeachCmd::Stop);
            }
            assert!(ev(&mut e, SpeechEvent::Word(1)).is_empty());
            ev(&mut e, SpeechEvent::Word(0));
            assert!(e.safe_mode, "{stop}");
        }
    }

    #[test]
    fn it_forgets_everything() {
        let mut e = rig();
        start(&mut e, What::Smaller, "");
        let id = e.teach.id;
        ev(&mut e, SpeechEvent::Taught(id, "smother".into()));
        let out = e.teach_command(TeachCmd::ForgetAll);
        assert!(matches!(&out[..], [Action::SaveVoice(b)] if b.list.is_empty()));
    }
}
