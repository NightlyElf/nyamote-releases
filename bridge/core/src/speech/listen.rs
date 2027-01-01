//! The listening thread. It opens VRChat's sound only while someone is in, and lets go of it right after.

use std::path::PathBuf;
use std::sync::mpsc as std_mpsc;

use tokio::sync::mpsc;

use super::{SpeechEvent, SpeechSettings};

/// What the recogniser takes: one channel at this rate, 16 bits.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
pub const RATE: usize = 16_000;

/// Runs until dropped.
pub struct Listener {
    near: std_mpsc::Sender<bool>,
}

impl Listener {
    /// `mic`: the one the wearer picked, or empty.
    pub fn start(settings: SpeechSettings, mic: String, root: PathBuf, events: mpsc::UnboundedSender<SpeechEvent>) -> Self {
        let (near, rx) = std_mpsc::channel();
        #[cfg(any(windows, target_os = "linux"))]
        std::thread::Builder::new()
            .name("speech".into())
            .spawn(move || ear::run(&settings, &mic, &root, &rx, &events))
            .map_or_else(|e| tracing::warn!("speech: {e}"), drop);
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            let _ = (settings, mic, root, rx);
            let _ = events.send(SpeechEvent::State(super::State::Unsupported));
        }
        Self { near }
    }

    /// Someone is in, or not any more.
    pub fn near(&self, near: bool) {
        let _ = self.near.send(near);
    }
}

/// Follows one stream of text: a phrase counts once per thing said.
#[derive(Default)]
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
struct Said {
    /// In the text so far, since then. Words still to come could change what it means.
    seen: Option<(super::Kind, u64)>,
    told: Option<super::Kind>,
}

/// A phrase that stands this long needs no end of the sentence: VRChat is rarely quiet.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
const STANDS_MS: u64 = 1200;

#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
impl Said {
    /// True when this is news. `now`: milliseconds of sound.
    fn step(&mut self, found: Option<super::Kind>, end: bool, now: u64) -> bool {
        if self.seen.map(|s| s.0) != found {
            self.seen = found.map(|k| (k, now));
        }
        let stands = self.seen.is_some_and(|(_, since)| end || now - since >= STANDS_MS);
        // After "close" the real thing is still news; after the real thing nothing is.
        let news = stands && self.told != found && self.told != Some(super::Kind::Count);
        if news {
            self.told = found;
        }
        if end {
            *self = Self::default();
        }
        news
    }
}

#[cfg(any(windows, target_os = "linux"))]
mod ear {
    use std::path::Path;
    use std::sync::mpsc as std_mpsc;
    use std::time::{Duration, Instant};

    use anyhow::Result;
    use tokio::sync::mpsc;

    use super::super::backup::Backup;
    use super::super::phrases::Phrases;
    use super::super::sound::{Sound, Source};
    use super::super::vosk::{Model, Recognizer};
    use super::super::{pack, Kind, Lang, MicOpen, MicUse, SpeechEvent, SpeechSettings, State};
    use super::{Said, RATE};

    /// The language stays in memory this long after the last use.
    const KEEP: Duration = Duration::from_secs(300);
    const RETRY: Duration = Duration::from_secs(3);

    /// One language.
    struct Ready {
        model: Model,
        phrases: Phrases,
        grammar: String,
    }

    fn load(s: &SpeechSettings, root: &Path) -> Result<Ready> {
        let Some((dll, dir)) = pack::installed(root, s.lang) else { anyhow::bail!("Download the language pack first.") };
        let model = Model::load(&dll, &dir)?;
        let phrases = Phrases::new(s, |w| model.knows(w));
        let grammar = phrases.grammar(|w| model.knows(w));
        Ok(Ready { model, phrases, grammar })
    }

    /// The first language, and the second when it is there.
    fn load_all(s: &SpeechSettings, root: &Path) -> Result<Vec<Ready>> {
        let there = |l: &Lang| pack::installed(root, *l).is_some();
        let second = s.second.filter(there).map(|lang| SpeechSettings { lang, ..Default::default() });
        if !there(&s.lang) {
            if let Some(b) = second {
                return Ok(vec![load(&b, root)?]);
            }
        }
        let mut out = vec![load(s, root)?];
        if let Some(b) = second {
            out.push(load(&b, root)?);
        }
        Ok(out)
    }

    pub fn run(s: &SpeechSettings, picked: &str, root: &Path, near: &std_mpsc::Receiver<bool>, events: &mpsc::UnboundedSender<SpeechEvent>) {
        super::super::sound::init();
        let mut now = State::Off;
        let mut tell = |state: State| {
            if now != state {
                now = state.clone();
                let _ = events.send(SpeechEvent::State(state));
            }
        };
        let mut ready: Option<Vec<Ready>> = None;
        tell(State::Waiting);
        loop {
            // Nobody is in: wait, and forget the language after a while.
            let wait = if ready.is_some() { near.recv_timeout(KEEP) } else { near.recv().map_err(|_| std_mpsc::RecvTimeoutError::Disconnected) };
            match wait {
                Ok(true) => {}
                Ok(false) => continue,
                Err(std_mpsc::RecvTimeoutError::Timeout) => {
                    ready = None;
                    continue;
                }
                Err(std_mpsc::RecvTimeoutError::Disconnected) => return,
            }
            if ready.is_none() {
                tell(State::Loading);
                match load_all(s, root) {
                    Ok(r) => {
                        let _ = events.send(SpeechEvent::Unknown(r[0].phrases.unknown.clone()));
                        ready = Some(r);
                    }
                    Err(e) => {
                        tell(State::Failed(format!("{e:#}")));
                        continue;
                    }
                }
            }
            let Some(r) = &ready else { continue };
            loop {
                match session(s, picked, r, near, events, &mut tell) {
                    Ok(true) => break,
                    Ok(false) => return,
                    Err(e) => tell(State::Failed(format!("{e:#}"))),
                }
                // VRChat closed, or the sound changed: try again while someone is in.
                match near.recv_timeout(RETRY) {
                    Ok(true) | Err(std_mpsc::RecvTimeoutError::Timeout) => {}
                    Ok(false) => break,
                    Err(std_mpsc::RecvTimeoutError::Disconnected) => return,
                }
            }
            tell(State::Waiting);
        }
    }

    /// Listens until nobody is in any more (true) or the listener is dropped (false).
    fn session(
        s: &SpeechSettings,
        picked: &str,
        r: &[Ready],
        near: &std_mpsc::Receiver<bool>,
        events: &mpsc::UnboundedSender<SpeechEvent>,
        tell: &mut impl FnMut(State),
    ) -> Result<bool> {
        let mut looked: Option<Instant> = None;
        let mut game: Option<(u32, Ear)> = None;
        let mut mic = if s.mic { Some(Ear::new(r, Source::Mic(picked))?) } else { None };
        let _open = mic.is_some().then(|| MicOpen::new(MicUse::Cum, events));
        loop {
            // VRChat may start, or start again.
            if looked.is_none_or(|t| t.elapsed() >= RETRY) {
                looked = Some(Instant::now());
                let pid = crate::integrations::procs::pid_of("vrchat.exe");
                if pid != game.as_ref().map(|g| g.0) {
                    game = match pid {
                        Some(pid) => Some((pid, Ear::new(r, Source::Game(pid))?)),
                        None => None,
                    };
                }
                tell(if game.is_some() || mic.is_some() { State::Listening } else { State::NoVrchat });
            }
            for ear in game.iter_mut().map(|g| &mut g.1).chain(mic.as_mut()) {
                ear.hear(r, events)?;
            }
            match game.as_ref().map(|g| &g.1).or(mic.as_ref()) {
                Some(ear) => ear.sound.wait(),
                None => std::thread::sleep(Duration::from_millis(500)),
            }
            match near.try_recv() {
                Ok(true) | Err(std_mpsc::TryRecvError::Empty) => {}
                Ok(false) => {
                    for ear in game.iter_mut().map(|g| &mut g.1).chain(mic.as_mut()) {
                        ear.rest(r, events);
                    }
                    return Ok(true);
                }
                Err(std_mpsc::TryRecvError::Disconnected) => return Ok(false),
            }
        }
    }

    /// One source of sound with its own recogniser for each language.
    struct Ear {
        sound: Sound,
        text: Vec<Reader>,
        backup: Backup<(Kind, String)>,
        mic: bool,
    }

    impl Ear {
        fn new(r: &[Ready], source: Source) -> Result<Self> {
            let text = r.iter().map(|r| Ok(Reader::new(r.model.recognizer(&r.grammar)?))).collect::<Result<_>>()?;
            Ok(Self { sound: Sound::open(source)?, text, backup: Backup::default(), mic: matches!(source, Source::Mic(_)) })
        }

        fn hear(&mut self, r: &[Ready], events: &mpsc::UnboundedSender<SpeechEvent>) -> Result<()> {
            let pcm = self.sound.pull()?;
            let found = self.text.iter_mut().zip(r).map(|(t, r)| t.read(&r.phrases, &pcm)).collect();
            self.say(found, events);
            Ok(())
        }

        fn rest(&mut self, r: &[Ready], events: &mpsc::UnboundedSender<SpeechEvent>) {
            let found = self.text.iter_mut().zip(r).map(|(t, r)| t.end(&r.phrases)).collect();
            self.say(found, events);
            for (kind, phrase) in self.backup.end() {
                let _ = events.send(SpeechEvent::Heard { kind, phrase, mic: self.mic });
            }
        }

        /// `found`: by each language.
        fn say(&mut self, found: Vec<Option<(Kind, String)>>, events: &mpsc::UnboundedSender<SpeechEvent>) {
            let mut found = found.into_iter().map(|f| f.into_iter().collect());
            let (first, second) = (found.next().unwrap_or_default(), found.next().unwrap_or_default());
            for (kind, phrase) in self.backup.step(Instant::now(), first, second) {
                let _ = events.send(SpeechEvent::Heard { kind, phrase, mic: self.mic });
            }
        }
    }

    /// Sound in, the wearer's phrases out.
    struct Reader {
        rec: Recognizer,
        said: Said,
        samples: u64,
    }

    impl Reader {
        fn new(rec: Recognizer) -> Self {
            Self { rec, said: Said::default(), samples: 0 }
        }

        fn read(&mut self, phrases: &Phrases, pcm: &[i16]) -> Option<(Kind, String)> {
            if pcm.is_empty() {
                return None;
            }
            self.samples += pcm.len() as u64;
            let end = self.rec.accept(pcm);
            let text = if end { self.rec.result() } else { self.rec.partial() };
            self.found(phrases, &text, end)
        }

        fn end(&mut self, phrases: &Phrases) -> Option<(Kind, String)> {
            let text = self.rec.finish();
            self.found(phrases, &text, true)
        }

        fn found(&mut self, phrases: &Phrases, text: &str, end: bool) -> Option<(Kind, String)> {
            let found = phrases.find(text);
            let news = self.said.step(found.map(|f| f.0), end, self.samples * 1000 / RATE as u64);
            found.filter(|_| news).map(|(k, p)| (k, p.to_owned()))
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// Needs the downloaded packs and spoken files (`NYAMOTE_SPEECH_DIR` with `packs/` and
        /// `wavs/<lang>-<voice>-<nn>.wav`, 16 kHz, one channel): cargo test speech -- --ignored
        #[test]
        #[ignore = "needs the language packs"]
        fn spoken_phrases() {
            let dir = std::path::PathBuf::from(std::env::var("NYAMOTE_SPEECH_DIR").unwrap());
            for lang in Lang::ALL {
                let r = load(&SpeechSettings { lang, ..Default::default() }, &dir.join("packs")).unwrap();
                println!("{lang:?}: unknown {:?}", r.phrases.unknown);
            }
            let r = load(&SpeechSettings::default(), &dir.join("packs")).unwrap();
            let (count, close) = (Some(Kind::Count), Some(Kind::Close));
            let want = [
                count, count, count, count, close, close, None, None, count, count, count, None, None, None, None, None, None, None, None, None,
            ];
            let (mut sound, start) = (0, Instant::now());
            for f in std::fs::read_dir(dir.join("wavs")).unwrap() {
                let f = f.unwrap().path();
                let name = f.file_stem().unwrap().to_str().unwrap().to_owned();
                if !name.starts_with("en-") {
                    continue;
                }
                let data = std::fs::read(&f).unwrap();
                let at = data.windows(4).position(|w| w == b"data").unwrap() + 8;
                let mut pcm: Vec<i16> = data[at..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
                pcm.extend([0; RATE]);
                sound += pcm.len();
                let mut t = Reader::new(r.model.recognizer(&r.grammar).unwrap());
                let mut got: Vec<_> = pcm.chunks(RATE / 10).filter_map(|c| t.read(&r.phrases, c)).collect();
                got.extend(t.end(&r.phrases));
                let i: usize = name[name.len() - 2..].parse().unwrap();
                assert_eq!(got.last().map(|g| g.0), want[i], "{name}: {got:?}");
                assert!(got.len() <= 2, "{name}: {got:?}");
            }
            println!("{} s of sound in {:?}", sound / RATE, start.elapsed());
        }

        /// Both listeners as the bridge runs them, for `NYAMOTE_SECONDS`, with everything they tell. Needs a running
        /// `VRChat.exe` that plays something, and the packs in `NYAMOTE_SPEECH_DIR/packs`.
        #[cfg(target_os = "linux")]
        #[test]
        #[ignore = "needs a sound server"]
        fn live() {
            use super::super::super::{size, Listener};
            let packs = std::path::PathBuf::from(std::env::var("NYAMOTE_SPEECH_DIR").unwrap()).join("packs");
            let (tx, mut rx) = mpsc::unbounded_channel();
            let l = Listener::start(SpeechSettings { enabled: true, mic: true, ..Default::default() }, String::new(), packs.clone(), tx.clone());
            l.near(true);
            let want = size::Want { mine: true, others: true, loud: 20, ..Default::default() };
            let both = (l, size::SizeListener::start(want, String::new(), packs, tx));
            let (secs, start) = (std::env::var("NYAMOTE_SECONDS").unwrap().parse().unwrap(), Instant::now());
            while start.elapsed() < Duration::from_secs(secs) {
                std::thread::sleep(Duration::from_millis(50));
                while let Ok(e) = rx.try_recv() {
                    println!("{:5.1} {e:?}", start.elapsed().as_secs_f32());
                }
            }
            drop(both);
        }

        /// Another program plays "I'm coming over later" at 1% volume; only its sound is heard here.
        #[cfg(windows)]
        #[test]
        #[ignore = "needs a sound card, the language packs and the spoken files"]
        fn another_programs_sound_is_heard() {
            let dir = std::path::PathBuf::from(std::env::var("NYAMOTE_SPEECH_DIR").unwrap());
            super::super::super::sound::init();
            let r = load_all(&SpeechSettings::default(), &dir.join("packs")).unwrap();
            let (tx, _rx) = mpsc::unbounded_channel();
            let mut wav = std::fs::read(dir.join("wavs/en-MicrosoftZiraDesktop-12.wav")).unwrap();
            let at = wav.windows(4).position(|w| w == b"data").unwrap() + 8;
            for b in wav[at..].chunks_exact_mut(2) {
                b.copy_from_slice(&(i16::from_le_bytes([b[0], b[1]]) / 100).to_le_bytes());
            }
            let quiet = std::env::temp_dir().join("nyamote-quiet.wav");
            std::fs::write(&quiet, wav).unwrap();
            let play = format!("Start-Sleep 2; (New-Object Media.SoundPlayer '{}').PlaySync(); Start-Sleep 1", quiet.display());
            let mut other = std::process::Command::new("powershell").args(["-NoProfile", "-Command", &play]).spawn().unwrap();
            let mut ear = Ear::new(&r, Source::Game(other.id())).unwrap();
            let mut own = Ear::new(&r, Source::Game(std::process::id())).unwrap();
            let mut pcm = Vec::new();
            while other.try_wait().unwrap().is_none() {
                ear.sound.wait();
                pcm.extend(ear.sound.pull().unwrap());
                own.hear(&r, &tx).unwrap();
            }
            std::fs::remove_file(quiet).unwrap();
            for s in &mut pcm {
                *s = s.saturating_mul(80);
            }
            let mut rec = r[0].model.recognizer(&r[0].grammar).unwrap();
            let mut said = String::new();
            for c in pcm.chunks(RATE / 10) {
                if rec.accept(c) {
                    said += &rec.result();
                }
            }
            said += &rec.finish();
            println!("{} s: {said:?}", pcm.len() / RATE);
            assert!(said.contains("i'm coming over"));
            assert_eq!(r[0].phrases.find(&said), None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Kind::{Close, Count};
    use super::*;

    #[test]
    fn a_phrase_is_news_once() {
        let mut s = Said::default();
        assert!(!s.step(Some(Count), false, 100), "more words may come");
        assert!(!s.step(None, false, 400), "and they changed it");
        assert!(!s.step(Some(Count), false, 500));
        assert!(s.step(Some(Count), false, 1800));
        assert!(!s.step(Some(Count), false, 5000) && !s.step(Some(Count), true, 6000));
        assert!(s.step(Some(Count), true, 7000), "said again");

        assert!(!s.step(Some(Close), false, 8000));
        assert!(s.step(Some(Close), false, 9300));
        assert!(!s.step(Some(Count), false, 9400));
        assert!(s.step(Some(Count), true, 9500), "from close to there");
        assert!(!s.step(None, true, 9600));
    }
}
