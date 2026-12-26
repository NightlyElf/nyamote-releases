//! "Bigger" and "Smaller" for the Height integration, and the trigger words of the Kinks integration: one listener
//! for both. It hears the wearer's microphone, the people in VRChat (never for trigger words), or both, while
//! VRChat runs. The sound is never kept or sent, and neither is anything else that was said.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc as std_mpsc;

use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use super::{Lang, SpeechEvent};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Way {
    Bigger,
    Smaller,
}

/// What to listen for, and to whom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Want {
    pub lang: Lang,
    /// The backup for people who speak two.
    pub second: Option<Lang>,
    /// "Bigger" and "Smaller" from the wearer's microphone.
    pub mine: bool,
    /// The people heard in VRChat.
    pub others: bool,
    /// Others quieter than this (0–100) are never given to the recogniser.
    pub loud: u8,
    /// Trigger words from the wearer's microphone, as [`crate::kink::said`] writes them. Empty ones are skipped.
    pub words: Vec<String>,
}

/// What one microphone or game sound is listened to for.
#[derive(Debug, Clone, Default)]
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
struct Ask {
    size: bool,
    words: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
enum Hear {
    Way(Way),
    Word(usize),
}

/// The ways to say each one.
fn commands(lang: Lang) -> &'static [(Way, &'static str)] {
    use Way::{Bigger, Smaller};
    match lang {
        Lang::En => &[(Bigger, "bigger"), (Smaller, "smaller")],
        Lang::Fr => &[(Bigger, "plus grand"), (Bigger, "plus grande"), (Smaller, "plus petit"), (Smaller, "plus petite")],
        Lang::De => &[(Bigger, "größer"), (Smaller, "kleiner")],
        Lang::Es => &[(Bigger, "más grande"), (Smaller, "más pequeño"), (Smaller, "más pequeña")],
    }
}

/// Words up to two places before a command that turn it around ("don't get bigger"), ones right after it
/// that make it a comparison ("bigger than you"), and words that only sound like a command.
fn others(lang: Lang) -> (&'static [&'static str], &'static [&'static str], &'static [&'static str]) {
    match lang {
        Lang::En => (
            &["not", "don't", "never", "stop", "isn't"],
            &["than"],
            &["get", "be", "make", "me", "getting", "big", "small", "biggest", "smallest", "better", "digger", "trigger", "figure", "dinner", "taller"],
        ),
        Lang::Fr => (&["pas", "jamais", "arrête"], &["que"], &["plus", "grand", "petit", "deviens", "sois", "prends", "peu"]),
        Lang::De => (&["nicht", "nie", "kein"], &["als"], &["groß", "klein", "werde", "größe", "keiner", "einer", "meiner"]),
        Lang::Es => (&["no", "nunca"], &["que"], &["más", "grande", "pequeño", "hazte", "ponte", "menos"]),
    }
}

/// Everything the recogniser has to know, as the JSON list it takes. Other words become `[unk]`.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
fn grammar(lang: Lang, ask: &Ask, knows: impl Fn(&str) -> bool) -> String {
    let (before, after, alike) = others(lang);
    let mut all: Vec<&str> = ask.words.iter().map(String::as_str).filter(|w| !w.is_empty()).collect();
    if ask.size {
        all.extend(commands(lang).iter().map(|c| c.1).chain(before.iter().chain(after).chain(alike).copied()));
    }
    all.retain(|p| p.split(' ').all(&knows));
    let mut seen = std::collections::HashSet::new();
    all.retain(|p| seen.insert(*p));
    all.push("[unk]");
    serde_json::to_string(&all).unwrap_or_default()
}

/// The commands in what was said, in order.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
fn find(lang: Lang, said: &str) -> Vec<Way> {
    let said: Vec<&str> = said.split_whitespace().collect();
    let (before, after, _) = others(lang);
    let mut out = Vec::new();
    for i in 0..said.len() {
        for (way, phrase) in commands(lang) {
            let words: Vec<&str> = phrase.split(' ').collect();
            let turned = said[i.saturating_sub(2)..i].iter().any(|w| before.contains(w));
            let compared = said.get(i + words.len()).is_some_and(|w| after.contains(w));
            if said[i..].starts_with(&words) && !turned && !compared {
                out.push(*way);
            }
        }
    }
    out
}

/// Everything asked for in what was said, in order. Of two trigger words at one place the longer one counts.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
fn hear(lang: Lang, ask: &Ask, text: &str) -> Vec<Hear> {
    let mut out: Vec<Hear> = if ask.size { find(lang, text).into_iter().map(Hear::Way).collect() } else { Vec::new() };
    let said: Vec<&str> = text.split_whitespace().collect();
    let mut i = 0;
    while i < said.len() {
        let fits = |w: &String| {
            let words: Vec<&str> = w.split(' ').collect();
            (!w.is_empty() && said[i..].starts_with(&words)).then_some(words.len())
        };
        // The first of two that are the same.
        let best = ask.words.iter().enumerate().filter_map(|(n, w)| Some((fits(w)?, n))).max_by_key(|(len, n)| (*len, std::cmp::Reverse(*n)));
        match best {
            Some((len, n)) => {
                out.push(Hear::Word(n));
                i += len;
            }
            None => i += 1,
        }
    }
    out
}

/// A command that stands this long needs no end of the sentence.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
const STANDS_MS: u64 = 300;

/// Follows one stream of text: each command counts once, and "bigger, bigger" twice.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
struct Follow<T> {
    told: usize,
    seen: Vec<T>,
    since: u64,
}

impl<T> Default for Follow<T> {
    fn default() -> Self {
        Self { told: 0, seen: Vec::new(), since: 0 }
    }
}

#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
impl<T: Clone + PartialEq> Follow<T> {
    /// The commands that are new. `now`: milliseconds of sound.
    fn step(&mut self, found: Vec<T>, end: bool, now: u64) -> Vec<T> {
        if self.seen != found {
            (self.seen, self.since) = (found, now);
        }
        let mut news = Vec::new();
        if end || now - self.since >= STANDS_MS {
            news = self.seen.get(self.told..).unwrap_or_default().to_vec();
            self.told = self.told.max(self.seen.len());
        }
        if end {
            *self = Self::default();
        }
        news
    }
}

/// How loud sound is, 0–100: 0 is -60 dB and below, 100 as loud as it gets.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
fn loudness(pcm: &[i16]) -> u8 {
    if pcm.is_empty() {
        return 0;
    }
    let mean = pcm.iter().map(|s| (f64::from(*s) / 32768.0).powi(2)).sum::<f64>() / pcm.len() as f64;
    ((10.0 * mean.log10() + 60.0) / 60.0 * 100.0).clamp(0.0, 100.0) as u8
}

/// The loudest of the last moments, since words come out a bit after they were said.
#[derive(Default)]
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
struct Peak(VecDeque<u8>);

#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
impl Peak {
    fn add(&mut self, loud: u8) {
        self.0.push_back(loud);
        if self.0.len() > 12 {
            self.0.pop_front();
        }
    }

    fn get(&self) -> u8 {
        self.0.iter().copied().max().unwrap_or(0)
    }
}

/// Lets only loud enough sound through; the rest becomes silence before the recogniser gets it. The moment
/// around a loud one goes through too, so words keep their soft ends.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
struct Gate {
    least: u8,
    open: u8,
    before: Vec<i16>,
}

/// How many pieces of sound (a tenth of a second each) still pass after a loud one.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
const HANG: u8 = 3;

#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
impl Gate {
    fn new(least: u8) -> Self {
        Self { least, open: 0, before: Vec::new() }
    }

    fn pass(&mut self, pcm: Vec<i16>) -> Vec<i16> {
        if pcm.is_empty() || self.least == 0 {
            return pcm;
        }
        if loudness(&pcm) >= self.least {
            self.open = HANG;
            let mut out = std::mem::take(&mut self.before);
            out.extend(pcm);
            return out;
        }
        if self.open > 0 {
            self.open -= 1;
            return pcm;
        }
        // Held back for one piece, in case the next one is loud.
        let n = std::mem::replace(&mut self.before, pcm).len();
        vec![0; n]
    }
}

/// Runs until dropped.
pub struct SizeListener {
    _alive: std_mpsc::Sender<()>,
}

impl SizeListener {
    pub fn start(want: Want, root: PathBuf, events: mpsc::UnboundedSender<SpeechEvent>) -> Self {
        let (alive, rx) = std_mpsc::channel();
        #[cfg(any(windows, target_os = "linux"))]
        std::thread::Builder::new()
            .name("size".into())
            .spawn(move || ear::run(want, &root, &rx, &events))
            .map_or_else(|e| tracing::warn!("height by voice: {e}"), drop);
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            let _ = (want, root, rx);
            let _ = events.send(SpeechEvent::SizeState(super::State::Unsupported));
        }
        Self { _alive: alive }
    }
}

#[cfg(any(windows, target_os = "linux"))]
mod ear {
    use std::path::Path;
    use std::sync::mpsc as std_mpsc;
    use std::time::{Duration, Instant};

    use anyhow::{ensure, Result};
    use tokio::sync::mpsc;

    use super::super::backup::Backup;
    use super::super::listen::RATE;
    use super::super::sound::{Sound, Source};
    use super::super::vosk::{Model, Recognizer};
    use super::super::{pack, Lang, SpeechEvent, State};
    use super::{grammar, hear, loudness, Ask, Follow, Gate, Hear, Peak, Want};
    #[cfg(test)]
    use super::Way;

    const RETRY: Duration = Duration::from_secs(3);

    fn game() -> Option<u32> {
        crate::integrations::procs::pid_of("vrchat.exe")
    }

    /// The listener was dropped, now or within `wait`.
    fn over(alive: &std_mpsc::Receiver<()>, wait: Duration) -> bool {
        matches!(alive.recv_timeout(wait), Err(std_mpsc::RecvTimeoutError::Disconnected))
    }

    pub fn run(want: Want, root: &Path, alive: &std_mpsc::Receiver<()>, events: &mpsc::UnboundedSender<SpeechEvent>) {
        super::super::sound::init();
        let mut now = State::Off;
        let mut tell = |state: State| {
            if now != state {
                now = state.clone();
                let _ = events.send(SpeechEvent::SizeState(state));
            }
        };
        loop {
            match game() {
                None => tell(State::NoVrchat),
                Some(pid) => match session(&want, root, pid, alive, events, &mut tell) {
                    Ok(true) => continue,
                    Ok(false) => return,
                    Err(e) => tell(State::Failed(format!("{e:#}"))),
                },
            }
            if over(alive, RETRY) {
                return;
            }
        }
    }

    /// Listens until VRChat closes (true) or the listener is dropped (false). The language is only in
    /// memory in between.
    fn session(
        want: &Want,
        root: &Path,
        pid: u32,
        alive: &std_mpsc::Receiver<()>,
        events: &mpsc::UnboundedSender<SpeechEvent>,
        tell: &mut impl FnMut(State),
    ) -> Result<bool> {
        let langs = [Some(want.lang), want.second].into_iter().flatten();
        let there: Vec<_> = langs.filter_map(|l| Some((l, pack::installed(root, l)?))).collect();
        ensure!(!there.is_empty(), "Download the language pack first.");
        tell(State::Loading);
        let mut tongues = Vec::new();
        for (lang, (dll, dir)) in there {
            tongues.push((lang, Model::load(&dll, &dir)?));
        }
        let strange = |w: &&String| !w.is_empty() && !tongues.iter().any(|(_, m)| w.split(' ').all(|w| m.knows(w)));
        let _ = events.send(SpeechEvent::WordsUnknown(want.words.iter().filter(strange).cloned().collect()));
        let mut ears = Vec::new();
        let words = want.words.iter().any(|w| !w.is_empty());
        let asks = [(Ask { size: want.others, words: Vec::new() }, Source::Game(pid)), (Ask { size: want.mine, words: want.words.clone() }, Source::Mic)];
        for (ask, source) in asks {
            if ask.size || (words && source == Source::Mic) {
                let mine = source == Source::Mic;
                let gate = Gate::new(if mine { 0 } else { want.loud });
                let readers = tongues.iter().map(|(l, m)| Ok(Reader::new(m.recognizer(&grammar(*l, &ask, |w| m.knows(w)))?, *l, ask.clone()))).collect::<Result<Vec<_>>>()?;
                ears.push((Sound::open(source)?, gate, readers, Backup::default(), Peak::default(), mine));
            }
        }
        tell(State::Listening);
        let mut looked = Instant::now();
        loop {
            for (sound, gate, readers, backup, peak, mine) in &mut ears {
                let pcm = gate.pass(sound.pull()?);
                if !pcm.is_empty() {
                    peak.add(loudness(&pcm));
                }
                let mut found = readers.iter_mut().map(|r| r.read(&pcm));
                let (first, second) = (found.next().unwrap_or_default(), found.next().unwrap_or_default());
                for heard in backup.step(Instant::now(), first, second) {
                    let _ = events.send(match heard {
                        Hear::Way(way) => SpeechEvent::Size { way, mine: *mine, loud: peak.get() },
                        Hear::Word(n) => SpeechEvent::Word(n),
                    });
                }
            }
            match ears.first() {
                Some((sound, ..)) => sound.wait(),
                None => std::thread::sleep(Duration::from_millis(500)),
            }
            if over(alive, Duration::ZERO) {
                return Ok(false);
            }
            if looked.elapsed() >= RETRY {
                looked = Instant::now();
                if game() != Some(pid) {
                    return Ok(true);
                }
            }
        }
    }

    /// Sound in, commands out.
    struct Reader {
        rec: Recognizer,
        lang: Lang,
        ask: Ask,
        follow: Follow<Hear>,
        samples: u64,
    }

    impl Reader {
        fn new(rec: Recognizer, lang: Lang, ask: Ask) -> Self {
            Self { rec, lang, ask, follow: Follow::default(), samples: 0 }
        }

        fn read(&mut self, pcm: &[i16]) -> Vec<Hear> {
            if pcm.is_empty() {
                return Vec::new();
            }
            self.samples += pcm.len() as u64;
            let end = self.rec.accept(pcm);
            let text = if end { self.rec.result() } else { self.rec.partial() };
            self.follow.step(hear(self.lang, &self.ask, &text), end, self.samples * 1000 / RATE as u64)
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn size() -> Ask {
            Ask { size: true, words: Vec::new() }
        }

        /// Needs the downloaded packs in `packs/` and spoken files `size/<lang>-<b|s|n>...-<nn>.wav` (16 kHz,
        /// one channel; one letter per command, `n` for none) in `NYAMOTE_SPEECH_DIR`.
        #[test]
        #[ignore = "needs the language packs"]
        fn spoken_commands() {
            let dir = std::path::PathBuf::from(std::env::var("NYAMOTE_SPEECH_DIR").unwrap());
            let mut wrong = Vec::new();
            for (code, lang) in [("en", Lang::En), ("fr", Lang::Fr), ("de", Lang::De), ("es", Lang::Es)] {
                let Some((dll, at)) = pack::installed(&dir.join("packs"), lang) else { continue };
                let model = Model::load(&dll, &at).unwrap();
                let grammar = grammar(lang, &size(), |w| model.knows(w));
                println!("{code}: {grammar}");
                for f in std::fs::read_dir(dir.join("size")).unwrap() {
                    let f = f.unwrap().path();
                    let name = f.file_stem().unwrap().to_str().unwrap().to_owned();
                    let mut parts = name.split('-');
                    if parts.next() != Some(code) {
                        continue;
                    }
                    let want = parts.next().unwrap().replace('n', "");
                    let data = std::fs::read(&f).unwrap();
                    let at = data.windows(4).position(|w| w == b"data").unwrap() + 8;
                    let mut pcm: Vec<i16> = data[at..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
                    pcm.extend([0; RATE]);
                    let mut r = Reader::new(model.recognizer(&grammar).unwrap(), lang, size());
                    let got: String = pcm.chunks(RATE / 10).flat_map(|c| r.read(c)).map(|w| if w == Hear::Way(Way::Bigger) { 'b' } else { 's' }).collect();
                    println!("{name}: {got:?}");
                    if got != want {
                        wrong.push(name);
                    }
                }
            }
            assert!(wrong.is_empty(), "{wrong:?}");
        }

        /// The same files, with French in the other place: as the backup it must not add its own mistakes,
        /// and as the first language it must let English through.
        #[test]
        #[ignore = "needs the language packs"]
        fn spoken_with_a_second_language() {
            let dir = std::path::PathBuf::from(std::env::var("NYAMOTE_SPEECH_DIR").unwrap());
            let model = |lang| {
                let (dll, at) = pack::installed(&dir.join("packs"), lang).unwrap();
                Model::load(&dll, &at).unwrap()
            };
            let models = [(Lang::En, model(Lang::En)), (Lang::Fr, model(Lang::Fr))];
            let mut wrong = Vec::new();
            for order in [[0, 1], [1, 0]] {
                for f in std::fs::read_dir(dir.join("size")).unwrap() {
                    let f = f.unwrap().path();
                    let name = f.file_stem().unwrap().to_str().unwrap().to_owned();
                    let want = name.split('-').nth(1).unwrap().replace('n', "");
                    let data = std::fs::read(&f).unwrap();
                    let at = data.windows(4).position(|w| w == b"data").unwrap() + 8;
                    let mut pcm: Vec<i16> = data[at..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
                    pcm.extend([0; RATE * 2]);
                    let mut readers = order.map(|i| {
                        let (lang, m) = &models[i];
                        Reader::new(m.recognizer(&grammar(*lang, &size(), |w| m.knows(w))).unwrap(), *lang, size())
                    });
                    let (mut backup, t0, mut got) = (Backup::default(), Instant::now(), String::new());
                    for (i, c) in pcm.chunks(RATE / 10).enumerate() {
                        let [a, b] = &mut readers;
                        let ways = backup.step(t0 + Duration::from_millis(i as u64 * 100), a.read(c), b.read(c));
                        got.extend(ways.iter().map(|w| if *w == Hear::Way(Way::Bigger) { 'b' } else { 's' }));
                    }
                    if got != want {
                        wrong.push(format!("{order:?} {name}: {got}"));
                    }
                }
            }
            assert!(wrong.is_empty(), "{wrong:#?}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Way::{Bigger, Smaller};
    use super::*;

    #[test]
    fn commands_in_what_was_said() {
        let en = |s| find(Lang::En, s);
        assert_eq!(en("bigger"), [Bigger]);
        assert_eq!(en("[unk] get smaller"), [Smaller]);
        assert_eq!(en("bigger bigger smaller"), [Bigger, Bigger, Smaller]);
        for s in ["", "[unk]", "big", "don't get bigger", "not smaller", "bigger than me"] {
            assert!(en(s).is_empty(), "{s}");
        }
        assert_eq!(find(Lang::Fr, "plus grand"), [Bigger]);
        assert!(find(Lang::Fr, "pas plus grand").is_empty() && find(Lang::Fr, "grand").is_empty());
        assert_eq!(find(Lang::De, "kleiner"), [Smaller]);
        assert_eq!(find(Lang::Es, "más pequeña"), [Smaller]);
    }

    #[test]
    fn unknown_words_stay_out_of_the_grammar() {
        let g: Vec<String> = serde_json::from_str(&grammar(Lang::Fr, &Ask { size: true, words: vec![] }, |w| w != "petite")).unwrap();
        assert!(g.contains(&"plus petit".into()) && !g.contains(&"plus petite".into()) && g.contains(&"[unk]".into()));
    }

    #[test]
    fn trigger_words_in_what_was_said() {
        let ask = Ask { size: false, words: ["red", "good girl", "good", "", "red"].map(String::from).to_vec() };
        let got = |s| hear(Lang::En, &ask, s);
        assert_eq!(got("[unk] red"), [Hear::Word(0)], "the first of two that are the same");
        assert_eq!(got("good girl good"), [Hear::Word(1), Hear::Word(2)], "the longer one, once");
        assert_eq!(got("not red"), [Hear::Word(0)], "a safeword counts whatever is around it");
        assert!(got("bigger").is_empty() && got("redder").is_empty() && got("").is_empty());
        let g = grammar(Lang::En, &ask, |w| w != "girl");
        assert_eq!(g, r#"["red","good","[unk]"]"#);
        assert!(hear(Lang::En, &Ask::default(), "red bigger").is_empty());
        assert_eq!(hear(Lang::En, &Ask { size: true, words: vec!["red".into()] }, "bigger red"), [Hear::Way(Bigger), Hear::Word(0)]);
    }

    #[test]
    fn each_command_counts_once() {
        let mut f = Follow::default();
        assert!(f.step(vec![Bigger], false, 100).is_empty(), "it may still change");
        assert_eq!(f.step(vec![Bigger], false, 400), [Bigger]);
        assert!(f.step(vec![Bigger], false, 900).is_empty());
        assert!(f.step(vec![Bigger, Bigger], false, 1000).is_empty());
        assert_eq!(f.step(vec![Bigger, Bigger], true, 1100), [Bigger], "the end needs no wait");
        assert_eq!(f.step(vec![Smaller], true, 1200), [Smaller], "a new sentence");
        f.step(vec![Bigger], false, 1300);
        assert!(f.step(vec![], false, 1400).is_empty() && f.step(vec![], true, 2000).is_empty(), "it was something else");
    }

    #[test]
    fn quiet_voices_never_reach_the_recogniser() {
        let (quiet, loud) = (vec![100; 10], vec![5000; 10]);
        let mut g = Gate::new(50);
        assert!(g.pass(quiet.clone()).is_empty(), "held back");
        assert_eq!(g.pass(quiet.clone()), [0; 10]);
        assert_eq!(g.pass(loud.clone()), [quiet.clone(), loud.clone()].concat(), "the start of the word");
        for _ in 0..HANG {
            assert_eq!(g.pass(quiet.clone()), quiet);
        }
        assert!(g.pass(quiet.clone()).is_empty());
        assert_eq!(g.pass(quiet.clone()), [0; 10]);
        assert_eq!(Gate::new(0).pass(quiet.clone()), quiet);
    }

    #[test]
    fn how_loud() {
        assert_eq!(loudness(&[]), 0);
        assert_eq!(loudness(&[0; 100]), 0);
        assert_eq!(loudness(&[i16::MIN; 100]), 100);
        assert!((49..=51).contains(&loudness(&[1036; 100])), "-30 dB");
        let mut p = Peak::default();
        p.add(70);
        (0..11).for_each(|_| p.add(1));
        assert_eq!(p.get(), 70);
        p.add(1);
        assert_eq!(p.get(), 1);
    }
}
