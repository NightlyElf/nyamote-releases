//! Live captions: what the wearer says goes in the chatbox, word for word. While they speak it goes before
//! every other line. The text is kept only as long as it shows.

use serde::Serialize;

use super::{Action, Engine};
use crate::engine::sps::CHAT_MAX;
use crate::speech::{Lang, State};

/// It stays this long after the last word.
const STAYS: i64 = 8_000;

/// Why it doesn't listen although it is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Still {
    NoVrchat,
    Muted,
    /// VRChat hasn't said whether the wearer is muted.
    MuteUnknown,
    Safety,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct CaptionLive {
    pub state: State,
    pub still: Option<Still>,
    /// What shows now.
    pub text: String,
}

#[derive(Debug, Default)]
pub(super) struct Caption {
    want: Option<(Lang, bool)>,
    /// Sentences that are over, and the one being said.
    over: String,
    part: String,
    at: i64,
    now: i64,
}

impl Caption {
    fn clear(&mut self) {
        self.over.clear();
        self.part.clear();
    }

    /// The newest words that fit, cut between words.
    fn line(&self) -> Option<String> {
        let words: Vec<&str> = self.over.split_whitespace().chain(self.part.split_whitespace()).collect();
        let (mut from, mut len) = (words.len(), 0);
        while from > 0 {
            let n = words[from - 1].encode_utf16().count() + usize::from(from < words.len());
            // Room for the "…" of what was cut.
            if len + n > CHAT_MAX - if from > 1 { 2 } else { 0 } {
                break;
            }
            len += n;
            from -= 1;
        }
        let text = words[from..].join(" ");
        (!text.is_empty()).then(|| if from > 0 { format!("… {text}") } else { text })
    }
}

impl Engine {
    fn caption_lang(&self) -> Option<Lang> {
        let s = &self.integ.settings;
        (s.speech.enabled && s.chatbox.enabled && s.chatbox.captions).then_some(s.speech.lang)
    }

    fn caption_still(&self) -> Option<Still> {
        if self.safe_mode {
            Some(Still::Safety)
        } else if self.avatar.is_none() {
            Some(Still::NoVrchat)
        } else if self.integ.settings.chatbox.captions_muted {
            None
        } else {
            match self.avatar_value("MuteSelf") {
                Some(v) if v.as_f32() < 0.5 => None,
                Some(_) => Some(Still::Muted),
                None => Some(Still::MuteUnknown),
            }
        }
    }

    /// Opens and closes the microphone, and forgets what was shown long enough.
    pub(super) fn caption_watch(&mut self, out: &mut Vec<Action>, now: i64) {
        self.caption.now = now;
        let still = self.caption_still();
        let want = self.caption_lang().map(|l| (l, still.is_none()));
        if self.caption.want != want {
            self.caption.want = want;
            out.push(Action::Caption(want));
        }
        if want.is_none() || matches!(still, Some(Still::Safety | Still::NoVrchat)) || now - self.caption.at > STAYS {
            self.caption.clear();
        }
        let text = self.caption.line().unwrap_or_default();
        let live = &mut self.status.integrations.caption;
        live.still = still.filter(|_| want.is_some());
        if live.text != text {
            live.text = text;
        }
    }

    pub(super) fn on_caption(&mut self, text: &str, end: bool) {
        // It may have been turned off while the words were on their way. Muting lets the last ones through.
        if self.caption_lang().is_none() || self.safe_mode || self.avatar.is_none() {
            return;
        }
        let c = &mut self.caption;
        c.at = c.now;
        if end {
            c.part.clear();
            c.over = format!("{} {}", c.over, text);
            // Only what can still show.
            if let Some((i, _)) = c.over.char_indices().rev().nth(CHAT_MAX * 2) {
                c.over.drain(..i);
            }
        } else {
            text.clone_into(&mut c.part);
        }
    }

    /// What the chatbox shows of it.
    pub(super) fn caption_line(&self) -> Option<String> {
        self.caption.line()
    }
}

#[cfg(test)]
mod tests {
    use nyamote_protocol::value::ParamKind;
    use nyamote_protocol::Value;

    use super::super::tests::desc_with;
    use super::super::{Action, Engine, OscOut};
    use super::*;
    use crate::integrations::Event;
    use crate::speech::SpeechEvent;

    const T0: i64 = 1_790_000_000_000;

    struct Rig {
        e: Engine,
        now: i64,
    }

    impl Rig {
        fn new() -> Self {
            let mut e = Engine::new("t", false);
            let mut s = e.integrations().clone();
            (s.speech.enabled, s.chatbox.enabled, s.chatbox.captions) = (true, true, true);
            e.set_integrations(s);
            e.on_avatar(desc_with(&[("MuteSelf", ParamKind::Bool)]));
            Self { e, now: T0 }
        }

        fn run(&mut self, ms: i64) -> (Vec<Option<(Lang, bool)>>, Vec<String>) {
            let (mut asked, mut said) = (Vec::new(), Vec::new());
            for _ in 0..ms / 50 {
                self.now += 50;
                for a in self.e.sps_tick(self.now).0 {
                    match a {
                        Action::Caption(w) => asked.push(w),
                        Action::Osc(OscOut::Chatbox(t)) => said.push(t),
                        _ => {}
                    }
                }
            }
            (asked, said)
        }

        fn say(&mut self, text: &str, end: bool) {
            self.e.on_integration(Event::Speech(SpeechEvent::Caption { text: text.into(), end }), std::time::Instant::now());
        }

        fn mute(&mut self, on: bool) {
            self.e.on_param("MuteSelf", Value::Bool(on));
        }
    }

    #[test]
    fn the_microphone_is_open_only_while_unmuted() {
        let mut r = Rig::new();
        r.mute(true);
        assert_eq!(r.run(100).0, [Some((Lang::En, false))]);
        r.mute(false);
        assert_eq!(r.run(100).0, [Some((Lang::En, true))]);
        r.mute(true);
        assert_eq!(r.run(100).0, [Some((Lang::En, false))]);
        let mut s = r.e.integrations().clone();
        s.chatbox.captions_muted = true;
        r.e.set_integrations(s.clone());
        assert_eq!(r.run(100).0, [Some((Lang::En, true))], "they asked for it while muted too");
        r.e.set_safe_mode(true);
        assert_eq!(r.run(100).0, [Some((Lang::En, false))]);
        r.e.set_safe_mode(false);
        for off in 0..3 {
            r.run(100);
            let mut t = s.clone();
            match off {
                0 => t.chatbox.captions = false,
                1 => t.chatbox.enabled = false,
                _ => t.speech.enabled = false,
            }
            r.e.set_integrations(t);
            assert_eq!(r.run(100).0, [None], "switch {off}");
            r.say("hello", true);
            assert!(r.run(4000).1.is_empty());
            r.e.set_integrations(s.clone());
        }
    }

    #[test]
    fn every_word_shows_and_goes_away_again() {
        let mut r = Rig::new();
        r.mute(false);
        r.run(4000);
        r.say("what the", false);
        assert_eq!(r.run(100).1, ["what the"], "at once");
        r.say("what the fuck is", false);
        r.say("what the fuck is that", true);
        assert_eq!(r.run(2600).1, ["what the fuck is that"], "word for word, and not too fast for VRChat");
        r.say("a cat", false);
        assert_eq!(r.run(2600).1, ["what the fuck is that a cat"]);
        assert_eq!(r.run(12_000).1, [""], "and the box is free again");
        // The end takes back a guess.
        r.say("um", false);
        r.say("", true);
        assert!(r.run(4000).1.is_empty());
        r.say("bye", true);
        r.e.set_safe_mode(true);
        assert!(r.run(4000).1.is_empty(), "Safety mode");
    }

    #[test]
    fn long_talk_keeps_the_newest_words() {
        let mut c = Caption { over: "one ".repeat(60), part: "größer señor".into(), ..Caption::default() };
        let l = c.line().unwrap();
        assert!(l.starts_with("… one") && l.ends_with("größer señor") && l.chars().count() <= CHAT_MAX, "{l}");
        c.over = "x".repeat(300);
        assert_eq!(c.line().unwrap(), "… größer señor");
    }
}
