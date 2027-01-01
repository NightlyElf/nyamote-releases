//! "Bigger" and "Smaller" for the Height integration, and the trigger words of the Kinks integration: one listener
//! for both. It hears the wearer's microphone, the people in VRChat (never for trigger words), or both, while
//! VRChat runs. The sound is never kept or sent, and neither is anything else that was said.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc as std_mpsc;

use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use super::{Lang, MicUse, SpeechEvent};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Way {
    Bigger,
    Smaller,
}

/// What to listen for, and to whom.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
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
    /// More ways to say them in the first language, from "Teach it". Only for the wearer's own voice.
    pub ways_too: Vec<(Way, String)>,
    /// The same for trigger words, by their place in the list.
    pub words_too: Vec<(usize, String)>,
}

impl Want {
    /// The microphone is needed for something.
    fn mic(&self) -> bool {
        self.mine || self.words.iter().any(|w| !w.is_empty())
    }

    /// A listener with that wish can take this one without starting over.
    pub fn same_langs(&self, other: &Self) -> bool {
        self.lang == other.lang && self.second == other.second
    }

    /// What the wearer is listened to for, in one of the languages.
    #[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
    fn ask(&self, lang: Lang) -> Ask {
        let too = lang == self.lang;
        Ask {
            size: self.mine,
            words: self.words.clone(),
            ways_too: if too && self.mine { self.ways_too.clone() } else { Vec::new() },
            words_too: if too { self.words_too.clone() } else { Vec::new() },
        }
    }

    #[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
    fn uses(&self) -> Vec<MicUse> {
        let words = self.words.iter().any(|w| !w.is_empty());
        [self.mine.then_some(MicUse::Height), words.then_some(MicUse::Words)].into_iter().flatten().collect()
    }
}

/// What one microphone or game sound is listened to for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
struct Ask {
    size: bool,
    words: Vec<String>,
    ways_too: Vec<(Way, String)>,
    words_too: Vec<(usize, String)>,
}

/// What a new wish means for a microphone or game sound that may be open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
enum Turn {
    Keep,
    /// It stays open, and is listened to for something else.
    Learn,
    Open,
    Close,
}

/// The wearer's microphone only: who else is listened to, and how loud, is no reason to touch it.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
fn turn(open: bool, was: &Want, now: &Want) -> Turn {
    match (open, now.mic()) {
        (false, false) => Turn::Keep,
        (true, false) => Turn::Close,
        (false, true) => Turn::Open,
        (true, true) if [Some(now.lang), now.second].into_iter().flatten().any(|l| was.ask(l) != now.ask(l)) => Turn::Learn,
        (true, true) => Turn::Keep,
    }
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

/// The same, for whoever must not take them for something else.
pub fn spoken(lang: Lang) -> &'static [(Way, &'static str)] {
    commands(lang)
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
    let mut all: Vec<&str> = ask.words.iter().chain(ask.words_too.iter().map(|w| &w.1)).chain(ask.ways_too.iter().map(|w| &w.1)).map(String::as_str).filter(|w| !w.is_empty()).collect();
    if ask.size {
        all.extend(commands(lang).iter().map(|c| c.1).chain(before.iter().chain(after).chain(alike).copied()));
    }
    all.retain(|p| p.split(' ').all(&knows));
    let mut seen = std::collections::HashSet::new();
    all.retain(|p| seen.insert(*p));
    all.push("[unk]");
    serde_json::to_string(&all).unwrap_or_default()
}

/// The commands in what was said, in order. `too`: more ways to say them.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
fn find(lang: Lang, too: &[(Way, String)], said: &str) -> Vec<Way> {
    let said: Vec<&str> = said.split_whitespace().collect();
    let (before, after, _) = others(lang);
    let mut out = Vec::new();
    for i in 0..said.len() {
        for (way, phrase) in commands(lang).iter().copied().chain(too.iter().map(|(w, p)| (*w, p.as_str()))) {
            let words: Vec<&str> = phrase.split(' ').collect();
            let turned = said[i.saturating_sub(2)..i].iter().any(|w| before.contains(w));
            let compared = said.get(i + words.len()).is_some_and(|w| after.contains(w));
            if said[i..].starts_with(&words) && !turned && !compared {
                out.push(way);
            }
        }
    }
    out
}

/// Small words a command may have right beside it: "make me bigger", "even bigger now".
fn beside(lang: Lang) -> &'static [&'static str] {
    match lang {
        Lang::En => &[
            "get", "gets", "getting", "be", "become", "go", "grow", "make", "me", "you", "him", "her", "it", "them", "us", "much", "even", "way", "far", "lot", "bit", "little", "and", "now", "then", "or", "please", "again",
            "more", "oh", "okay", "ok", "yes", "yeah", "uh", "um", "huh", "the", "a",
        ],
        Lang::Fr => &["deviens", "devenir", "sois", "rends", "moi", "toi", "encore", "beaucoup", "peu", "bien", "et", "maintenant", "oh", "oui", "ouais", "allez", "ok", "euh"],
        Lang::De => &["werde", "werd", "mach", "mich", "dich", "ihn", "sie", "noch", "viel", "etwas", "bisschen", "und", "jetzt", "bitte", "oh", "ja", "okay", "mal", "wieder"],
        Lang::Es => &["hazte", "ponte", "hazme", "ponme", "mucho", "aún", "todavía", "poco", "y", "ahora", "oh", "sí", "ok", "por"],
    }
}

/// Right before a command these make it one, whatever someone says after it.
fn leads(lang: Lang) -> &'static [&'static str] {
    match lang {
        Lang::En => &["get", "go", "grow", "me", "you", "him", "her", "them"],
        Lang::Fr => &["deviens", "sois", "moi", "toi"],
        Lang::De => &["werde", "werd", "mich", "dich", "ihn", "sie"],
        Lang::Es => &["hazte", "ponte", "hazme", "ponme"],
    }
}

/// A word of the second look: how sure it is, and the silence before it in seconds.
#[derive(Debug, Clone, Copy)]
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
struct Spoken<'a> {
    word: &'a str,
    conf: f32,
    gap: f32,
}

/// Less sure than this, a word beside a command is someone else's, half heard.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
const SURE: f32 = 0.7;
/// After this much silence it is another sentence.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
const PAUSE: f32 = 0.35;

/// The commands in what the recogniser wrote with every word it knows. One in the middle of a sentence
/// ("a bigger problem", "my room is smaller") is talk, and none.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
fn clear(lang: Lang, too: &[(Way, String)], words: &[Spoken]) -> Vec<Way> {
    let phrases: Vec<(Way, Vec<&str>)> = commands(lang).iter().copied().chain(too.iter().map(|(w, p)| (*w, p.as_str()))).map(|(w, p)| (w, p.split(' ').collect())).collect();
    let said: Vec<&str> = words.iter().map(|w| w.word).collect();
    let at = |i: usize| phrases.iter().find(|(_, p)| said[i..].starts_with(p));
    let (before, after, _) = others(lang);
    // By word: part of a command, a small word, or talk.
    let mut part = vec![false; said.len()];
    let (mut found, mut i) = (Vec::new(), 0);
    while i < said.len() {
        let Some((way, p)) = at(i) else {
            i += 1;
            continue;
        };
        part[i..i + p.len()].fill(true);
        found.push((*way, i, i + p.len()));
        i += p.len();
    }
    let fine = |i: usize| part[i] || words[i].conf < SURE || beside(lang).contains(&said[i]);
    found.retain(|(_, from, to)| {
        let turned = said[from.saturating_sub(3)..*from].iter().any(|w| before.contains(w));
        let compared = said.get(*to).is_some_and(|w| after.contains(w));
        let led = *from > 0 && leads(lang).contains(&said[from - 1]);
        let starts = *from == 0 || words[*from].gap >= PAUSE || fine(from - 1);
        let ends = led || *to == said.len() || words[*to].gap >= PAUSE || fine(*to);
        !turned && !compared && starts && ends
    });
    found.into_iter().map(|f| f.0).collect()
}

/// Everything asked for in what was said, in order. Of two trigger words at one place the longer one counts.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
fn hear(lang: Lang, ask: &Ask, text: &str) -> Vec<Hear> {
    let mut out: Vec<Hear> = if ask.size { find(lang, &ask.ways_too, text).into_iter().map(Hear::Way).collect() } else { Vec::new() };
    let said: Vec<&str> = text.split_whitespace().collect();
    let mut i = 0;
    while i < said.len() {
        let fits = |w: &String| {
            let words: Vec<&str> = w.split(' ').collect();
            (!w.is_empty() && said[i..].starts_with(&words)).then_some(words.len())
        };
        // The first of two that are the same.
        let all = ask.words.iter().enumerate().chain(ask.words_too.iter().map(|(n, w)| (*n, w)));
        let best = all.filter_map(|(n, w)| Some((fits(w)?, n))).max_by_key(|(len, n)| (*len, std::cmp::Reverse(*n)));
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
    wants: std_mpsc::Sender<Want>,
}

impl SizeListener {
    /// `mic`: the one the wearer picked, or empty.
    pub fn start(want: Want, mic: String, root: PathBuf, events: mpsc::UnboundedSender<SpeechEvent>) -> Self {
        let (wants, rx) = std_mpsc::channel();
        #[cfg(any(windows, target_os = "linux"))]
        std::thread::Builder::new()
            .name("size".into())
            .spawn(move || ear::run(want, &mic, &root, &rx, &events))
            .map_or_else(|e| tracing::warn!("height by voice: {e}"), drop);
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            let _ = (want, mic, root, rx);
            let _ = events.send(SpeechEvent::SizeState(super::State::Unsupported));
        }
        Self { wants }
    }

    /// Listen for this from now on, in the same languages. What needn't change stays open.
    pub fn set(&self, want: Want) {
        let _ = self.wants.send(want);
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
    use super::super::vosk::{Model, Recognizer, Word};
    use super::super::{pack, Lang, MicOpen, SpeechEvent, State};
    use super::{clear, grammar, hear, loudness, turn, Ask, Follow, Gate, Hear, Peak, Spoken, Turn, Want, Way};

    const RETRY: Duration = Duration::from_secs(3);

    fn game() -> Option<u32> {
        crate::integrations::procs::pid_of("vrchat.exe")
    }

    /// The newest wish that came within `wait`, if any. Err: the listener was dropped.
    fn news(wants: &std_mpsc::Receiver<Want>, wait: Duration) -> std::result::Result<Option<Want>, ()> {
        let mut new = match wants.recv_timeout(wait) {
            Ok(w) => Some(w),
            Err(std_mpsc::RecvTimeoutError::Timeout) => None,
            Err(std_mpsc::RecvTimeoutError::Disconnected) => return Err(()),
        };
        while let Ok(w) = wants.try_recv() {
            new = Some(w);
        }
        Ok(new)
    }

    pub fn run(mut want: Want, picked: &str, root: &Path, wants: &std_mpsc::Receiver<Want>, events: &mpsc::UnboundedSender<SpeechEvent>) {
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
                Some(pid) => match session(&mut want, picked, root, pid, wants, events, &mut tell) {
                    Ok(true) => continue,
                    Ok(false) => return,
                    Err(e) => tell(State::Failed(format!("{e:#}"))),
                },
            }
            match news(wants, RETRY) {
                Ok(new) => want = new.unwrap_or(want),
                Err(()) => return,
            }
        }
    }

    /// The wearer's microphone or VRChat's sound, with a recogniser for each language.
    struct Ear {
        sound: Sound,
        gate: Gate,
        readers: Vec<Reader>,
        backup: Backup<Hear>,
        peak: Peak,
    }

    impl Ear {
        fn new(source: Source, least: u8, readers: Vec<Reader>) -> Result<Self> {
            Ok(Self { sound: Sound::open(source)?, gate: Gate::new(least), readers, backup: Backup::default(), peak: Peak::default() })
        }

        /// What was said since the last time, and how loud.
        fn hear(&mut self) -> Result<Vec<(Hear, u8)>> {
            let pcm = self.gate.pass(self.sound.pull()?);
            if !pcm.is_empty() {
                self.peak.add(loudness(&pcm));
            }
            let mut found = self.readers.iter_mut().map(|r| r.read(&pcm)).collect::<Result<Vec<_>>>()?.into_iter();
            let (first, second) = (found.next().unwrap_or_default(), found.next().unwrap_or_default());
            Ok(self.backup.step(Instant::now(), first, second).into_iter().map(|h| (h, self.peak.get())).collect())
        }
    }

    fn readers(tongues: &[(Lang, Model)], ask: impl Fn(Lang) -> Ask) -> Result<Vec<Reader>> {
        tongues.iter().map(|(l, m)| Reader::new(m, *l, ask(*l))).collect()
    }

    /// Listens until VRChat closes (true) or the listener is dropped (false). The language is only in
    /// memory in between.
    fn session(
        want: &mut Want,
        picked: &str,
        root: &Path,
        pid: u32,
        wants: &std_mpsc::Receiver<Want>,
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
        let tell_strange = |want: &Want| {
            let _ = events.send(SpeechEvent::WordsUnknown(want.words.iter().filter(strange).cloned().collect()));
        };
        tell_strange(want);
        let using = |want: &Want| want.uses().into_iter().map(|u| MicOpen::new(u, events)).collect::<Vec<_>>();
        let (mut mic, mut uses) = (None, Vec::new());
        if want.mic() {
            mic = Some(Ear::new(Source::Mic(picked), 0, readers(&tongues, |l| want.ask(l))?)?);
            uses = using(want);
        }
        // VRChat's sound comes and goes on its own: whatever happens to it, the microphone stays as it is.
        let mut game_ear: Option<Ear> = None;
        let mut game_at: Option<Instant> = None;
        let mut looked = Instant::now();
        loop {
            if !want.others {
                (game_ear, game_at) = (None, None);
            } else if game_ear.is_none() && game_at.is_none_or(|t| t.elapsed() >= RETRY) {
                game_at = Some(Instant::now());
                let only_size = |_| Ask { size: true, ..Ask::default() };
                match readers(&tongues, only_size).and_then(|r| Ear::new(Source::Game(pid), want.loud, r)) {
                    Ok(e) => game_ear = Some(e),
                    Err(e) if mic.is_none() => return Err(e),
                    Err(e) => tell(State::Failed(format!("{e:#}"))),
                }
            }
            if game_ear.is_some() || !want.others {
                tell(State::Listening);
            }
            let mut heard = Vec::new();
            if let Some(e) = &mut mic {
                heard.extend(e.hear()?.into_iter().map(|h| (h, true)));
            }
            if let Some(e) = &mut game_ear {
                match e.hear() {
                    Ok(h) => heard.extend(h.into_iter().map(|h| (h, false))),
                    Err(e) => {
                        tracing::debug!("VRChat's sound: {e:#}");
                        game_ear = None;
                    }
                }
            }
            for ((what, loud), mine) in heard {
                let _ = events.send(match what {
                    Hear::Way(way) => SpeechEvent::Size { way, mine, loud },
                    Hear::Word(n) => SpeechEvent::Word(n),
                });
            }
            match mic.as_ref().or(game_ear.as_ref()) {
                Some(e) => e.sound.wait(),
                None => std::thread::sleep(Duration::from_millis(500)),
            }
            match news(wants, Duration::ZERO) {
                Err(()) => return Ok(false),
                Ok(None) => {}
                Ok(Some(new)) => {
                    let was = std::mem::replace(want, new);
                    if let Some(e) = &mut game_ear {
                        e.gate.least = want.loud;
                    }
                    let what = turn(mic.is_some(), &was, want);
                    match (what, &mut mic) {
                        (Turn::Keep, _) => {}
                        (Turn::Learn, Some(e)) => {
                            (e.readers, e.backup) = (readers(&tongues, |l| want.ask(l))?, Backup::default());
                            // The new ones first, so the window never shows it closed.
                            let new = using(want);
                            uses = new;
                        }
                        (Turn::Close, _) => (mic, uses) = (None, Vec::new()),
                        (Turn::Open | Turn::Learn, _) => {
                            mic = Some(Ear::new(Source::Mic(picked), 0, readers(&tongues, |l| want.ask(l))?)?);
                            uses = using(want);
                        }
                    }
                    if was.words != want.words {
                        tell_strange(want);
                    }
                }
            }
            if looked.elapsed() >= RETRY {
                looked = Instant::now();
                if game() != Some(pid) {
                    drop(uses);
                    return Ok(true);
                }
            }
        }
    }

    /// A command waits this long for the rest of the sentence: "bigger" may go on with "problem".
    const REST: usize = RATE * 7 / 10;
    /// The second look goes back this far at most.
    const BACK: usize = RATE * 5;
    /// Calls without sound that are as good as the end of the sentence: VRChat sends nothing while it is silent.
    const NOTHING: u8 = 40;

    /// Sound in, commands out. The first look knows only the commands and a few words, and takes other talk for
    /// them all the time. So "Bigger" and "Smaller" count only when a second look at the same sound, with every
    /// word of the language, finds them too.
    struct Reader {
        rec: Recognizer,
        model: Model,
        lang: Lang,
        ask: Ask,
        follow: Follow<Hear>,
        samples: u64,
        /// The sentence so far. Only in memory, and gone with its end.
        sound: Vec<i16>,
        /// Found by the first look, and how much sound came since.
        found: Vec<Way>,
        since: usize,
        nothing: u8,
        second: Option<Second>,
    }

    struct Second {
        rec: Recognizer,
        sound: Vec<i16>,
        at: usize,
        found: Vec<Way>,
        words: Vec<Word>,
    }

    impl Second {
        /// A piece at a time, so no new sound is missed meanwhile. True once it is through.
        fn step(&mut self) -> bool {
            let to = (self.at + RATE / 2).min(self.sound.len());
            if self.rec.accept(&self.sound[self.at..to]) {
                self.words.extend(self.rec.words(false));
            }
            self.at = to;
            let through = to == self.sound.len();
            if through {
                self.words.extend(self.rec.words(true));
            }
            through
        }

        fn sure(&self, lang: Lang, too: &[(Way, String)]) -> Vec<Way> {
            let mut before = 0.0;
            let words: Vec<Spoken> = self.words.iter().map(|w| Spoken { word: &w.word, conf: w.conf, gap: w.start - std::mem::replace(&mut before, w.end) }).collect();
            clear(lang, too, &words)
        }
    }

    impl Reader {
        fn new(model: &Model, lang: Lang, ask: Ask) -> Result<Self> {
            let rec = model.recognizer(&grammar(lang, &ask, |w| model.knows(w)))?;
            let model = model.clone();
            Ok(Self { rec, model, lang, ask, follow: Follow::default(), samples: 0, sound: Vec::new(), found: Vec::new(), since: 0, nothing: 0, second: None })
        }

        /// Call it often, also without sound.
        fn read(&mut self, pcm: &[i16]) -> Result<Vec<Hear>> {
            let mut out = Vec::new();
            let mut end = false;
            if pcm.is_empty() {
                self.nothing = self.nothing.saturating_add(1);
            } else {
                self.nothing = 0;
                self.samples += pcm.len() as u64;
                self.sound.extend(pcm);
                if self.sound.len() > BACK {
                    self.sound.drain(..self.sound.len() - BACK);
                }
                self.since += pcm.len();
                end = self.rec.accept(pcm);
                let text = if end { self.rec.result() } else { self.rec.partial() };
                for h in self.follow.step(hear(self.lang, &self.ask, &text), end, self.samples * 1000 / RATE as u64) {
                    match h {
                        Hear::Way(w) => {
                            if self.found.is_empty() {
                                self.since = 0;
                            }
                            self.found.push(w);
                        }
                        Hear::Word(_) => out.push(h),
                    }
                }
            }
            if !self.found.is_empty() && self.second.is_none() && (end || self.since >= REST || self.nothing >= NOTHING) {
                let (sound, found) = (std::mem::take(&mut self.sound), std::mem::take(&mut self.found));
                self.second = Some(Second { rec: self.model.dictation()?.with_words(), sound, at: 0, found, words: Vec::new() });
            } else if end && self.found.is_empty() {
                self.sound.clear();
            }
            if self.second.as_mut().is_some_and(Second::step) {
                let Some(second) = self.second.take() else { return Ok(out) };
                let mut sure = second.sure(self.lang, &self.ask.ways_too);
                // Both looks have to agree on each.
                for w in second.found {
                    if let Some(i) = sure.iter().position(|s| *s == w) {
                        sure.remove(i);
                        out.push(Hear::Way(w));
                    }
                }
                #[cfg(test)]
                if std::env::var("NYAMOTE_TELL").is_ok() {
                    println!("    second look: {}", second.words.iter().map(|w| format!("{} {:.2}", w.word, w.conf)).collect::<Vec<_>>().join(", "));
                }
            }
            Ok(out)
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn size() -> Ask {
            Ask { size: true, ..Ask::default() }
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
                    let mut r = Reader::new(&model, lang, size()).unwrap();
                    let got: String = pcm.chunks(RATE / 10).flat_map(|c| r.read(c).unwrap()).map(|w| if w == Hear::Way(Way::Bigger) { 'b' } else { 's' }).collect();
                    println!("{name}: {got:?}");
                    if got != want {
                        wrong.push(name);
                    }
                }
            }
            assert!(wrong.is_empty(), "{wrong:?}");
        }

        fn wav(f: &Path) -> Vec<i16> {
            let data = std::fs::read(f).unwrap();
            let at = data.windows(4).position(|w| w == b"data").unwrap() + 8;
            data[at..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect()
        }

        fn sounds(d: &str) -> Vec<(String, Vec<i16>)> {
            let dir = std::path::PathBuf::from(std::env::var("NYAMOTE_SPEECH_DIR").unwrap());
            let mut l: Vec<_> = std::fs::read_dir(dir.join(d)).unwrap().map(|f| f.unwrap().path()).collect();
            l.sort();
            l.iter().map(|f| (f.file_stem().unwrap().to_str().unwrap().to_owned(), wav(f))).collect()
        }

        fn model(lang: Lang) -> Model {
            let dir = std::path::PathBuf::from(std::env::var("NYAMOTE_SPEECH_DIR").unwrap());
            let (dll, at) = pack::installed(&dir.join("packs"), lang).unwrap();
            Model::load(&dll, &at).unwrap()
        }

        // In `NYAMOTE_SPEECH_DIR`: the packs in `packs/`, the commands in `size/` and any talk in `talk/`.

        /// People who talk at once, each through the lines in another order, and none asks for anything.
        fn crowd(people: usize, lines: usize) -> Vec<i16> {
            let (talk, mut all) = (sounds("talk"), Vec::<f32>::new());
            for (p, step) in [7usize, 11, 29].into_iter().take(people).enumerate() {
                let (mut at, gain) = (p * 9000, [0.5, 0.35, 0.25][p]);
                for i in 0..lines {
                    let line = &talk[(i * step + p * 31) % talk.len()].1;
                    all.resize(all.len().max(at + line.len()), 0.0);
                    line.iter().zip(&mut all[at..]).for_each(|(s, o)| *o += f32::from(*s) * gain);
                    at += line.len() + 4000;
                }
            }
            all.into_iter().map(|s| s.clamp(-32768.0, 32767.0) as i16).collect()
        }

        /// How often the first look alone finds a command, and how often both do.
        fn looks(m: &Model, lang: Lang, pcm: &[i16]) -> (usize, usize) {
            let mut r = Reader::new(m, lang, size()).unwrap();
            let (mut rec, mut follow) = (m.recognizer(&grammar(lang, &size(), |w| m.knows(w))).unwrap(), Follow::default());
            let (mut one, mut both) = (0, 0);
            for (n, c) in pcm.chunks(RATE / 10).enumerate() {
                let end = rec.accept(c);
                let text = if end { rec.result() } else { rec.partial() };
                one += follow.step(hear(lang, &size(), &text), end, n as u64 * 100).len();
                both += r.read(c).unwrap().len();
            }
            (one, both)
        }

        fn nobody_asks(lang: Lang, people: usize) {
            let pcm = crowd(people, 10);
            let (one, both) = looks(&model(lang), lang, &pcm);
            println!("{lang:?}, {people} talking, {} s: first look {one} wrong, both {both}", pcm.len() / RATE);
            assert!(both * 20 <= one.max(20), "{both}");
        }

        /// The commands, and talk with the same words in it, over a crowd this loud.
        fn said_over(loud: f32, least: usize) {
            // `least`: percent of the commands that have to come through.
            let (m, noise) = (model(Lang::En), crowd(3, 20));
            let (mut all, mut now, mut before, mut wrong, mut wrong_before) = (0, 0, 0, 0, 0);
            for (k, (name, said)) in sounds("size").into_iter().enumerate().step_by(2) {
                let want = name.split('-').nth(1).unwrap().replace('n', "").len();
                let mut pcm = vec![0i16; RATE / 2];
                pcm.extend(said);
                pcm.extend([0; RATE * 3 / 2]);
                let over = noise[k * 5000..].iter();
                pcm.iter_mut().zip(over).for_each(|(s, n)| *s = s.saturating_add((f32::from(*n) * loud) as i16));
                let (one, both) = looks(&m, Lang::En, &pcm);
                if want == 0 {
                    (wrong_before, wrong) = (wrong_before + one, wrong + both);
                } else {
                    (all, before, now) = (all + want, before + one.min(want), now + both.min(want));
                }
                if want != both {
                    println!("  {name} at {loud}: {both}, first look {one}");
                }
            }
            println!("crowd at {loud}: of {all} commands first look {before}, both {now}; talk with the words in it: {wrong_before} wrong, now {wrong}");
            assert!(now * 100 >= all * least && wrong * 4 <= wrong_before);
        }

        macro_rules! crowds {
            ($($name:ident: $what:expr;)*) => { $(#[test] #[ignore = "needs the language packs"] fn $name() { $what })* };
        }
        crowds! {
            crowd_one_talks: nobody_asks(Lang::En, 1);
            crowd_two_talk: nobody_asks(Lang::En, 2);
            crowd_three_talk: nobody_asks(Lang::En, 3);
            crowd_heard_as_french: nobody_asks(Lang::Fr, 2);
            crowd_none_around: said_over(0.0, 80);
            crowd_quiet_around: said_over(0.15, 40);
            crowd_loud_around: said_over(0.4, 10);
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
                        Reader::new(m, *lang, size()).unwrap()
                    });
                    let (mut backup, t0, mut got) = (Backup::default(), Instant::now(), String::new());
                    for (i, c) in pcm.chunks(RATE / 10).enumerate() {
                        let [a, b] = &mut readers;
                        let ways = backup.step(t0 + Duration::from_millis(i as u64 * 100), a.read(c).unwrap(), b.read(c).unwrap());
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
        let en = |s| find(Lang::En, &[], s);
        assert_eq!(en("bigger"), [Bigger]);
        assert_eq!(en("[unk] get smaller"), [Smaller]);
        assert_eq!(en("bigger bigger smaller"), [Bigger, Bigger, Smaller]);
        for s in ["", "[unk]", "big", "don't get bigger", "not smaller", "bigger than me"] {
            assert!(en(s).is_empty(), "{s}");
        }
        assert_eq!(find(Lang::Fr, &[], "plus grand"), [Bigger]);
        assert!(find(Lang::Fr, &[], "pas plus grand").is_empty() && find(Lang::Fr, &[], "grand").is_empty());
        assert_eq!(find(Lang::De, &[], "kleiner"), [Smaller]);
        assert_eq!(find(Lang::Es, &[], "más pequeña"), [Smaller]);
    }

    #[test]
    fn only_a_command_counts_and_not_talk_with_the_word_in_it() {
        // "word" is sure, "word?" half heard, and "|" a pause.
        let ways = |lang, s: &str| {
            let mut gap = 0.0;
            let mut words = Vec::new();
            for w in s.split(' ') {
                if w == "|" {
                    gap = 1.0;
                } else {
                    words.push(Spoken { word: w.trim_end_matches('?'), conf: if w.ends_with('?') { 0.5 } else { 1.0 }, gap: std::mem::take(&mut gap) });
                }
            }
            clear(lang, &[(Bigger, "beggar".into())], &words)
        };
        let en = |s| ways(Lang::En, s);
        for s in ["bigger", "get bigger", "make me bigger", "much bigger", "oh bigger please?", "beggar", "what about you make me bigger looks really good", "see you later | bigger | that was fun", "cats? bigger dogs?"] {
            assert_eq!(en(s), [Bigger], "{s}");
        }
        assert_eq!(en("bigger bigger | now smaller"), [Bigger, Bigger, Smaller]);
        for s in ["a bigger problem", "my room is smaller", "i need a bigger hard drive", "don't make me bigger", "you never get smaller", "me bigger than you", "it got bigger", "the trigger", ""] {
            assert!(en(s).is_empty(), "{s}");
        }
        assert_eq!(ways(Lang::Fr, "deviens plus grand"), [Bigger]);
        assert!(ways(Lang::Fr, "un plus petit problème").is_empty());
        assert_eq!(ways(Lang::De, "mach mich kleiner"), [Smaller]);
        assert!(ways(Lang::De, "ein größer haus").is_empty());
        assert_eq!(ways(Lang::Es, "ponte más pequeño"), [Smaller]);
    }

    #[test]
    fn unknown_words_stay_out_of_the_grammar() {
        let g: Vec<String> = serde_json::from_str(&grammar(Lang::Fr, &Ask { size: true, ..Ask::default() }, |w| w != "petite")).unwrap();
        assert!(g.contains(&"plus petit".into()) && !g.contains(&"plus petite".into()) && g.contains(&"[unk]".into()));
    }

    #[test]
    fn trigger_words_in_what_was_said() {
        let ask = Ask { words: ["red", "good girl", "good", "", "red"].map(String::from).to_vec(), ..Ask::default() };
        let got = |s| hear(Lang::En, &ask, s);
        assert_eq!(got("[unk] red"), [Hear::Word(0)], "the first of two that are the same");
        assert_eq!(got("good girl good"), [Hear::Word(1), Hear::Word(2)], "the longer one, once");
        assert_eq!(got("not red"), [Hear::Word(0)], "a safeword counts whatever is around it");
        assert!(got("bigger").is_empty() && got("redder").is_empty() && got("").is_empty());
        let g = grammar(Lang::En, &ask, |w| w != "girl");
        assert_eq!(g, r#"["red","good","[unk]"]"#);
        assert!(hear(Lang::En, &Ask::default(), "red bigger").is_empty());
        assert_eq!(hear(Lang::En, &Ask { size: true, words: vec!["red".into()], ..Ask::default() }, "bigger red"), [Hear::Way(Bigger), Hear::Word(0)]);
    }

    #[test]
    fn learned_spellings_mean_the_same() {
        let ask = Ask { size: true, words: vec!["red".into(), "good girl".into()], ways_too: vec![(Bigger, "beggar".into())], words_too: vec![(1, "could curl".into())] };
        let got = |s| hear(Lang::En, &ask, s);
        assert_eq!(got("beggar"), [Hear::Way(Bigger)]);
        assert!(got("not beggar").is_empty() && got("beggar than me").is_empty(), "the words around it still turn it around");
        assert_eq!(got("could curl red"), [Hear::Word(1), Hear::Word(0)]);
        let g = grammar(Lang::En, &ask, |_| true);
        assert!(g.contains("beggar") && g.contains("could curl"));

        let want = Want { mine: true, second: Some(Lang::Fr), ways_too: ask.ways_too.clone(), words_too: ask.words_too.clone(), ..Want::default() };
        assert!(want.ask(Lang::Fr).ways_too.is_empty() && !want.ask(Lang::En).ways_too.is_empty(), "in the language it was taught in");
    }

    #[test]
    fn only_the_wearers_own_wishes_touch_their_microphone() {
        let want = Want { mine: true, others: true, loud: 50, words: vec!["red".into()], ..Want::default() };
        for new in [Want { loud: 80, ..want.clone() }, Want { others: false, ..want.clone() }, Want { others: false, loud: 1, ..want.clone() }] {
            assert_eq!(turn(true, &want, &new), Turn::Keep);
            assert!(new.same_langs(&want), "the listener stays");
        }
        assert_eq!(turn(true, &want, &Want { words: vec!["blue".into()], ..want.clone() }), Turn::Learn, "it stays open");
        assert_eq!(turn(true, &want, &Want { mine: false, ..want.clone() }), Turn::Learn);
        let crowd = Want { mine: false, words: vec![String::new()], ..want.clone() };
        assert_eq!(turn(true, &want, &crowd), Turn::Close);
        assert_eq!((turn(false, &crowd, &want), turn(false, &crowd, &crowd)), (Turn::Open, Turn::Keep));
        assert!(!want.same_langs(&Want { lang: Lang::De, ..want.clone() }));
        assert_eq!((want.uses(), crowd.uses()), (vec![MicUse::Height, MicUse::Words], vec![]));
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
