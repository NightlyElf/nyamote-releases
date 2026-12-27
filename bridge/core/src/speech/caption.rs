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
    pub fn start(lang: Lang, root: PathBuf, events: mpsc::UnboundedSender<SpeechEvent>) -> Self {
        let (open, rx) = std_mpsc::channel();
        #[cfg(any(windows, target_os = "linux"))]
        std::thread::Builder::new()
            .name("captions".into())
            .spawn(move || ear::run(lang, &root, &rx, &events))
            .map_or_else(|e| tracing::warn!("captions: {e}"), drop);
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            let _ = (lang, root, rx);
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

#[cfg(any(windows, target_os = "linux"))]
mod ear {
    use std::path::Path;
    use std::sync::mpsc as std_mpsc;
    use std::time::Duration;

    use anyhow::{Context, Result};
    use tokio::sync::mpsc;

    use super::super::sound::{Sound, Source};
    use super::super::vosk::{Model, Recognizer};
    use super::super::{pack, Lang, MicOpen, MicUse, SpeechEvent, State};
    use super::noise;

    /// The language stays in memory this long while the microphone is closed: people mute all the time.
    const KEEP: Duration = Duration::from_secs(300);
    const RETRY: Duration = Duration::from_secs(3);

    pub fn run(lang: Lang, root: &Path, open: &std_mpsc::Receiver<bool>, events: &mpsc::UnboundedSender<SpeechEvent>) {
        super::super::sound::init();
        let mut now = State::Off;
        let mut tell = |state: State| {
            if now != state {
                now = state.clone();
                let _ = events.send(SpeechEvent::CaptionState(state));
            }
        };
        let mut model: Option<Model> = None;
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
            match session(lang, root, &mut model, open, events, &mut tell) {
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
        root: &Path,
        model: &mut Option<Model>,
        open: &std_mpsc::Receiver<bool>,
        events: &mpsc::UnboundedSender<SpeechEvent>,
        tell: &mut impl FnMut(State),
    ) -> Result<bool> {
        if model.is_none() {
            tell(State::Loading);
            let (dll, dir) = pack::installed(root, lang).context("Download the language pack first.")?;
            *model = Some(Model::load(&dll, &dir)?);
        }
        let mut reader = Reader { rec: model.as_ref().context("no language")?.dictation()?, last: String::new() };
        let mut sound = Sound::open(Source::Mic)?;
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
    use super::noise;

    #[test]
    fn a_breath_is_no_caption_and_no_word_is_left_out() {
        assert!(noise("") && noise(" the ") && noise("huh"));
        assert!(!noise("the cat") && !noise("fuck") && !noise("no"));
    }
}
