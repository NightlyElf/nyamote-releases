//! Live captions: what the wearer says into their microphone as text, for the chatbox. Every word the
//! language knows, none left out. The sound is never kept or sent; the text goes to VRChat and nowhere else.

use std::path::PathBuf;
use std::sync::mpsc as std_mpsc;

use tokio::sync::mpsc;

use super::{Lang, SpeechEvent};

/// Runs until dropped. The microphone is open only while told so.
pub struct CaptionListener {
    open: std_mpsc::Sender<bool>,
}

impl CaptionListener {
    /// `mic`: the one the wearer picked, or empty. `better`: with the better recogniser, if it is there.
    pub fn start(lang: Lang, mic: String, better: bool, root: PathBuf, events: mpsc::UnboundedSender<SpeechEvent>) -> Self {
        let (open, rx) = std_mpsc::channel();
        #[cfg(any(windows, target_os = "linux"))]
        std::thread::Builder::new()
            .name("captions".into())
            .spawn(move || ear::run(lang, &mic, better, &root, &rx, &events))
            .map_or_else(|e| tracing::warn!("captions: {e}"), drop);
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            let _ = (lang, mic, better, root, rx);
            let _ = events.send(SpeechEvent::CaptionState(super::State::Unsupported));
        }
        Self { open }
    }

    pub fn open(&self, open: bool) {
        let _ = self.open.send(open);
    }
}

/// The small packs hear a short word in a breath or a click.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
pub(super) fn noise(text: &str) -> bool {
    matches!(text.trim(), "" | "the" | "huh" | "[unk]")
}

/// Cuts what the microphone hears into things said, for the better recogniser.
#[derive(Default)]
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
struct Cut {
    /// The moment before someone speaks, so the first word is whole.
    before: Vec<i16>,
    now: Vec<i16>,
    /// How much of it was read already, as a part.
    read: usize,
}

#[derive(Debug, PartialEq, Eq)]
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
enum Say {
    /// So far.
    Part(Vec<i16>),
    Whole(Vec<i16>),
}

#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
impl Cut {
    const BEFORE: usize = super::listen::RATE * 4 / 10;
    /// A part is read again after this much more.
    const MORE: usize = super::listen::RATE * 3 / 2;
    /// Who never stops to breathe is cut here at the latest.
    const MOST: usize = super::listen::RATE * 14;

    /// More sound, and whether someone speaks in it.
    fn push(&mut self, pcm: &[i16], speaks: bool) -> Option<Say> {
        if !speaks {
            self.before.extend(pcm);
            let old = self.before.len().saturating_sub(Self::BEFORE);
            self.before.drain(..old);
            return self.end();
        }
        if self.now.is_empty() {
            self.now = std::mem::take(&mut self.before);
        }
        self.now.extend(pcm);
        if self.now.len() >= Self::MOST {
            let rest = self.now.split_off(self.quietest());
            let whole = std::mem::replace(&mut self.now, rest);
            self.read = 0;
            return Some(Say::Whole(whole));
        }
        if self.now.len() - self.read >= Self::MORE {
            self.read = self.now.len();
            return Some(Say::Part(self.now.clone()));
        }
        None
    }

    /// Nothing more comes, or they stopped.
    fn end(&mut self) -> Option<Say> {
        self.read = 0;
        (!self.now.is_empty()).then(|| Say::Whole(std::mem::take(&mut self.now)))
    }

    /// The best place to cut in the last three seconds: between two words, if there is one.
    fn quietest(&self) -> usize {
        const PIECE: usize = super::listen::RATE / 20;
        let from = self.now.len().saturating_sub(super::listen::RATE * 3);
        let loud = |i: usize| self.now[i..i + PIECE].iter().map(|s| u64::from(s.unsigned_abs())).sum::<u64>();
        (from..self.now.len() - PIECE).step_by(PIECE).min_by_key(|i| loud(*i)).map_or(self.now.len(), |i| i + PIECE / 2)
    }
}

#[cfg(any(windows, target_os = "linux"))]
mod ear {
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{mpsc as std_mpsc, Arc};
    use std::time::Duration;

    use anyhow::{Context, Result};
    use tokio::sync::mpsc;

    use super::super::parakeet::{Scribe, Voice};
    use super::super::sound::{Sound, Source};
    use super::super::vosk::{Model, Recognizer};
    use super::super::{pack, Lang, MicOpen, MicUse, SpeechEvent, State};
    use super::{noise, Cut, Say};

    /// What stays in memory.
    enum Ears {
        Small(Model),
        Better(Scribe, Voice),
    }

    fn load(lang: Lang, better: bool, root: &Path) -> Result<Ears> {
        if let Some(at) = pack::better(root).filter(|_| better) {
            match Scribe::start(&at).and_then(|s| Ok(Ears::Better(s, Voice::load(&at)?))) {
                Ok(e) => return Ok(e),
                // The small one may still be there.
                Err(e) => tracing::warn!("better speech: {e:#}"),
            }
        }
        let (dll, dir) = pack::installed(root, lang).context("Download the language pack first.")?;
        Ok(Ears::Small(Model::load(&dll, &dir)?))
    }

    /// Sends what was said to the better recogniser, and its text to the engine.
    pub(super) struct Writer<'a> {
        pub scribe: &'a Scribe,
        pub events: mpsc::UnboundedSender<SpeechEvent>,
        /// It still reads a part: the next one can wait for it.
        pub busy: Arc<AtomicBool>,
    }

    impl Writer<'_> {
        pub fn write(&self, say: Say) {
            let (pcm, end) = match say {
                Say::Part(_) if self.busy.load(Ordering::Relaxed) => return,
                Say::Part(pcm) => (pcm, false),
                Say::Whole(pcm) => (pcm, true),
            };
            self.busy.store(true, Ordering::Relaxed);
            let (events, busy) = (self.events.clone(), self.busy.clone());
            self.scribe.ask(pcm, move |text| {
                busy.store(false, Ordering::Relaxed);
                // An empty end takes back what was only a guess.
                if end || !text.is_empty() {
                    let _ = events.send(SpeechEvent::Caption { text, end });
                }
            });
        }
    }

    /// The language stays in memory this long while the microphone is closed: people mute all the time.
    const KEEP: Duration = Duration::from_secs(300);
    const RETRY: Duration = Duration::from_secs(3);

    pub fn run(lang: Lang, mic: &str, better: bool, root: &Path, open: &std_mpsc::Receiver<bool>, events: &mpsc::UnboundedSender<SpeechEvent>) {
        super::super::sound::init();
        let mut now = State::Off;
        let mut tell = |state: State| {
            if now != state {
                now = state.clone();
                let _ = events.send(SpeechEvent::CaptionState(state));
            }
        };
        let mut model: Option<Ears> = None;
        let mut on = false;
        tell(State::Waiting);
        loop {
            if !on {
                let next = if model.is_some() { open.recv_timeout(KEEP) } else { open.recv().map_err(|_| std_mpsc::RecvTimeoutError::Disconnected) };
                match next {
                    Ok(o) => on = o,
                    Err(std_mpsc::RecvTimeoutError::Timeout) => model = None,
                    Err(std_mpsc::RecvTimeoutError::Disconnected) => return,
                }
                continue;
            }
            match session(lang, mic, better, root, &mut model, open, events, &mut tell) {
                Ok(true) => {
                    on = false;
                    tell(State::Waiting);
                }
                Ok(false) => return,
                Err(e) => {
                    tell(State::Failed(format!("{e:#}")));
                    // The microphone may come back.
                    match open.recv_timeout(RETRY) {
                        Ok(o) => on = o,
                        Err(std_mpsc::RecvTimeoutError::Timeout) => {}
                        Err(std_mpsc::RecvTimeoutError::Disconnected) => return,
                    }
                }
            }
        }
    }

    /// Listens until told to close (true) or dropped (false).
    fn session(
        lang: Lang,
        mic: &str,
        better: bool,
        root: &Path,
        model: &mut Option<Ears>,
        open: &std_mpsc::Receiver<bool>,
        events: &mpsc::UnboundedSender<SpeechEvent>,
        tell: &mut impl FnMut(State),
    ) -> Result<bool> {
        if model.is_none() {
            tell(State::Loading);
            *model = Some(load(lang, better, root)?);
        }
        let small = match model.as_mut().context("no language")? {
            Ears::Small(m) => m,
            Ears::Better(scribe, voice) => {
                let to = Writer { scribe, events: events.clone(), busy: Arc::default() };
                return better_session(mic, &to, voice, open, tell);
            }
        };
        let mut reader = Reader { rec: small.dictation()?, last: String::new() };
        let mut sound = Sound::open(Source::Mic(mic))?;
        let open_now = MicOpen::new(MicUse::Captions, events);
        tell(State::Listening);
        loop {
            sound.wait();
            if let Some((text, end)) = reader.read(&sound.pull()?) {
                let _ = events.send(SpeechEvent::Caption { text, end });
            }
            match open.try_recv() {
                Ok(true) | Err(std_mpsc::TryRecvError::Empty) => {}
                Ok(false) => {
                    drop((sound, open_now));
                    let text = reader.rec.finish();
                    if !noise(&text) {
                        let _ = events.send(SpeechEvent::Caption { text, end: true });
                    }
                    return Ok(true);
                }
                Err(std_mpsc::TryRecvError::Disconnected) => return Ok(false),
            }
        }
    }

    /// The same with the better one, which reads a whole thing at a time.
    fn better_session(mic: &str, to: &Writer<'_>, voice: &mut Voice, open: &std_mpsc::Receiver<bool>, tell: &mut impl FnMut(State)) -> Result<bool> {
        let mut sound = Sound::open(Source::Mic(mic))?;
        let _open = MicOpen::new(MicUse::Captions, &to.events);
        let mut cut = Cut::default();
        tell(State::Listening);
        loop {
            sound.wait();
            let pcm = match sound.pull() {
                Ok(pcm) => pcm,
                Err(e) => {
                    cut.end().into_iter().for_each(|s| to.write(s));
                    return Err(e);
                }
            };
            if !pcm.is_empty() {
                let speaks = voice.speaks(&pcm);
                cut.push(&pcm, speaks).into_iter().for_each(|s| to.write(s));
            }
            match open.try_recv() {
                Ok(true) | Err(std_mpsc::TryRecvError::Empty) => {}
                Ok(false) => {
                    cut.end().into_iter().for_each(|s| to.write(s));
                    return Ok(true);
                }
                Err(std_mpsc::TryRecvError::Disconnected) => return Ok(false),
            }
        }
    }

    /// Sound in, text out: the sentence so far, and once more when it is over.
    pub(super) struct Reader {
        pub rec: Recognizer,
        pub last: String,
    }

    impl Reader {
        pub fn read(&mut self, pcm: &[i16]) -> Option<(String, bool)> {
            if pcm.is_empty() {
                return None;
            }
            let end = self.rec.accept(pcm);
            let text = if end { self.rec.result() } else { self.rec.partial() };
            if end {
                // An empty end takes back what was only a guess.
                let had = !std::mem::take(&mut self.last).is_empty();
                return (had || !noise(&text)).then_some((text, true));
            }
            if noise(&text) || text == self.last {
                return None;
            }
            self.last = text.clone();
            Some((text, false))
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::speech::listen::RATE;

        /// Lines with pauses between them, as a microphone would bring them: each comes out once, in order.
        #[test]
        #[ignore = "needs the better pack"]
        fn better_captions_line_by_line() {
            let dir = std::path::PathBuf::from(std::env::var("NYAMOTE_SPEECH_DIR").unwrap());
            let at = pack::better(&dir.join("packs")).unwrap();
            let (scribe, mut voice, mut cut) = (Scribe::start(&at).unwrap(), Voice::load(&at).unwrap(), Cut::default());
            let (events, mut rx) = mpsc::unbounded_channel();
            let to = Writer { scribe: &scribe, events, busy: Arc::default() };
            let all = std::fs::read_to_string(dir.join("talk.txt")).unwrap();
            let lines: Vec<(&str, &str)> = all.lines().take(6).map(|l| l.split_once('|').unwrap()).collect();
            let mut pcm = vec![0i16; RATE];
            for (name, _) in &lines {
                let wav = std::fs::read(dir.join(format!("talk/{name}.wav"))).unwrap();
                let at = wav.windows(4).position(|w| w == b"data").unwrap() + 8;
                pcm.extend(wav[at..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])));
                pcm.extend([0; RATE]);
            }
            for c in pcm.chunks(RATE / 10) {
                let speaks = voice.speaks(c);
                cut.push(c, speaks).into_iter().for_each(|s| to.write(s));
            }
            drop(to);
            drop(scribe);
            let (mut parts, mut whole) = (0, Vec::new());
            while let Some(e) = rx.blocking_recv() {
                match e {
                    SpeechEvent::Caption { text, end: true } => whole.push(text),
                    SpeechEvent::Caption { .. } => parts += 1,
                    _ => {}
                }
            }
            whole.iter().for_each(|w| println!("  {w}"));
            println!("{parts} parts");
            let plain = |s: &str| s.split_whitespace().map(crate::kink::said).collect::<Vec<_>>().join(" ");
            let (got, want) = (plain(&whole.join(" ")), plain(&lines.iter().map(|l| l.1).collect::<Vec<_>>().join(" ")));
            let (got, want): (Vec<_>, Vec<_>) = (got.split(' ').collect(), want.split(' ').collect());
            assert!(got.len().abs_diff(want.len()) <= 4 && whole.len() >= lines.len() && parts > 0, "{got:?}");
            assert!(got.first() == want.first() && got.last() == want.last());
        }

        /// Reads `NYAMOTE_CAPTION_WAV` (16 kHz, one channel) with the packs in `NYAMOTE_SPEECH_DIR/packs`.
        #[test]
        #[ignore = "needs a language pack"]
        fn reads_a_file() {
            let packs = std::path::PathBuf::from(std::env::var("NYAMOTE_SPEECH_DIR").unwrap()).join("packs");
            let (dll, dir) = pack::installed(&packs, Lang::En).unwrap();
            let model = Model::load(&dll, &dir).unwrap();
            for w in ["fuck", "fucking", "shit", "bitch", "ass", "asshole", "bastard", "pussy", "cock", "dick", "cum", "cunt", "whore", "slut", "damn", "sex"] {
                println!("{w}: {}", model.knows(w));
            }
            let wav = std::fs::read(std::env::var("NYAMOTE_CAPTION_WAV").unwrap()).unwrap();
            let at = wav.windows(4).position(|w| w == b"data").unwrap() + 8;
            let mut pcm: Vec<i16> = wav[at..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
            pcm.extend([0; RATE]);
            let mut r = Reader { rec: model.dictation().unwrap(), last: String::new() };
            let t = std::time::Instant::now();
            for c in pcm.chunks(RATE / 10) {
                if let Some(x) = r.read(c) {
                    println!("{x:?}");
                }
            }
            println!("{} s of sound in {:?}", pcm.len() / RATE, t.elapsed());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::listen::RATE;
    use super::*;

    #[test]
    fn talk_is_cut_where_they_stop() {
        let (mut c, tenth) = (Cut::default(), vec![100i16; RATE / 10]);
        for _ in 0..20 {
            assert!(c.push(&tenth, false).is_none(), "nobody speaks");
        }
        let mut parts = Vec::new();
        for _ in 0..40 {
            parts.extend(c.push(&tenth, true));
        }
        let n = |s: &Say| if let Say::Part(p) = s { p.len() } else { panic!("not over yet") };
        assert_eq!(parts.iter().map(n).collect::<Vec<_>>(), [RATE * 3 / 2, RATE * 3], "with the moment before it");
        assert_eq!(c.push(&tenth, false), Some(Say::Whole(vec![100; RATE * 44 / 10])));
        assert!(c.push(&tenth, false).is_none() && c.end().is_none(), "once");

        // Who talks on and on: cut in the pause, and nothing is lost.
        let (mut whole, mut all) = (Vec::new(), 0);
        for i in 0..300 {
            let pcm = vec![if i % 20 == 7 { 0 } else { 900 }; RATE / 10];
            all += pcm.len();
            if let Some(Say::Whole(w)) = c.push(&pcm, true) {
                assert!(w.len() <= Cut::MOST && w[w.len() - 10..] == [0; 10], "in the pause");
                whole.extend(w);
            }
        }
        if let Some(Say::Whole(w)) = c.end() {
            whole.extend(w);
        }
        assert!(whole.len() >= all && whole.len() <= all + Cut::BEFORE);
    }

    #[test]
    fn a_breath_is_no_caption_and_no_word_is_left_out() {
        assert!(noise("") && noise(" the ") && noise("huh"));
        assert!(!noise("the cat") && !noise("fuck") && !noise("no"));
    }
}
