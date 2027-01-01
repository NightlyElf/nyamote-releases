//! "Teach it": the wearer says a phrase a few times, and what the recogniser writes down each time is kept as one
//! more way to spell it. Only that text is kept, on this PC; the sound never is.

use std::path::{Path, PathBuf};
use std::sync::mpsc as std_mpsc;

use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use super::phrases::same;
use super::size::Way;
use super::{Kind, Lang, SpeechEvent};

/// Ways to spell one phrase, and all of them together.
pub const MAX_EACH: usize = 5;
pub const MAX_ALL: usize = 60;
/// Words in one.
const MAX_WORDS: usize = 6;
/// Times the wearer says it.
pub const TIMES: usize = 3;
/// The microphone is never open longer than this for it, in seconds.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
const MOST_S: u64 = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    /// Phrases that the wearer finished, and that it is close.
    Count,
    Close,
    Bigger,
    Smaller,
    /// A trigger word.
    Word,
}

impl From<Kind> for What {
    fn from(k: Kind) -> Self {
        match k {
            Kind::Count => Self::Count,
            Kind::Close => Self::Close,
        }
    }
}

impl From<Way> for What {
    fn from(w: Way) -> Self {
        match w {
            Way::Bigger => Self::Bigger,
            Way::Smaller => Self::Smaller,
        }
    }
}

/// The phrase that is taught. `phrase` is empty for Bigger and Smaller.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Target {
    pub what: What,
    #[serde(default)]
    pub phrase: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Learned {
    pub lang: Lang,
    #[serde(flatten)]
    pub target: Target,
    /// As the recogniser wrote it.
    pub said: String,
}

/// Everything it learned.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Book {
    pub list: Vec<Learned>,
}

/// What came of saying it once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "is", content = "of", rename_all = "snake_case")]
pub enum Outcome {
    Learned,
    /// It understands that already.
    Known,
    /// Words people say all the time.
    Common,
    /// It belongs to this other phrase.
    Taken(String),
    Full,
}

/// One phrase that means something already.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Used {
    pub target: Target,
    pub text: String,
}

impl Book {
    pub fn load(path: &Path) -> Self {
        let Ok(text) = std::fs::read_to_string(path) else { return Self::default() };
        let mut b: Self = serde_json::from_str(&text).unwrap_or_else(|e| {
            tracing::warn!("the voice file is unreadable: {e}");
            // Keep what is there for a look, instead of writing over it.
            let _ = std::fs::rename(path, path.with_extension("broken.json"));
            Self::default()
        });
        b.list.retain(|l| !l.said.trim().is_empty() && l.said.len() <= 200 && l.target.phrase.len() <= 400);
        b.list.truncate(MAX_ALL);
        b
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec(self)?)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
        }
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    /// Spellings of one phrase in one language.
    pub fn of(&self, lang: Lang, target: &Target) -> impl Iterator<Item = &str> {
        let target = target.clone();
        self.list.iter().filter(move |l| l.lang == lang && l.target == target).map(|l| l.said.as_str())
    }

    /// The wearer said `target`, and the recogniser wrote `said`. `used`: every phrase that means something now,
    /// this one too.
    pub fn hear(&mut self, lang: Lang, target: &Target, said: &str, used: &[Used]) -> Outcome {
        let said = crate::kink::said(said);
        let new = same(&said, lang);
        let has = |all: &str, part: &str| format!(" {all} ").contains(&format!(" {part} "));
        let own = |u: &&Used| u.target == *target;
        let learned = self.list.iter().filter(|l| l.lang == lang).map(|l| Used { target: l.target.clone(), text: l.said.clone() });
        let all: Vec<Used> = used.iter().cloned().chain(learned).map(|u| Used { text: same(&u.text, lang), ..u }).filter(|u| !u.text.is_empty()).collect();
        if all.iter().filter(own).any(|u| has(&new, &u.text)) {
            return Outcome::Known;
        }
        // One inside the other would set off both.
        let taken = |by: &dyn Fn(&str) -> bool| {
            let u = all.iter().filter(|u| !own(u)).find(|u| by(&u.text))?;
            Some(Outcome::Taken(if u.target.phrase.is_empty() { u.text.clone() } else { u.target.phrase.clone() }))
        };
        if let Some(t) = taken(&|text| has(&new, text)) {
            return t;
        }
        if common(lang, &new) || all.iter().filter(own).any(|u| has(&u.text, &new)) {
            return Outcome::Common;
        }
        if let Some(t) = taken(&|text| has(text, &new)) {
            return t;
        }
        if self.list.len() >= MAX_ALL || self.of(lang, target).count() >= MAX_EACH {
            return Outcome::Full;
        }
        self.list.push(Learned { lang, target: target.clone(), said });
        Outcome::Learned
    }

    pub fn forget(&mut self, gone: &Learned) -> bool {
        let n = self.list.len();
        self.list.retain(|l| l != gone);
        self.list.len() != n
    }
}

/// Too ordinary to mean something: only small words, one short word, or one word people say all the time.
fn common(lang: Lang, text: &str) -> bool {
    let (small, often) = ordinary(lang);
    let words: Vec<&str> = text.split(' ').filter(|w| !w.is_empty()).collect();
    match words[..] {
        [] => true,
        [w] => w.chars().count() < 4 || small.contains(&w) || often.contains(&w),
        _ => words.len() > MAX_WORDS || words.iter().all(|w| small.contains(w)),
    }
}

/// Small words, and longer ones that turn up in any talk.
fn ordinary(lang: Lang) -> (&'static [&'static str], &'static [&'static str]) {
    match lang {
        Lang::En => (
            &[
                "the", "a", "an", "and", "or", "but", "so", "if", "of", "to", "in", "on", "at", "for", "with", "by", "from", "as", "it", "it's", "its", "is", "are", "am", "was", "were", "be",
                "been", "i", "i'm", "i've", "i'll", "you", "you're", "your", "he", "she", "we", "they", "them", "me", "my", "him", "her", "his", "us", "our", "this", "that", "that's", "these", "those",
                "there", "here", "do", "does", "did", "don't", "not", "no", "yes", "yeah", "yep", "nope", "oh", "ah", "uh", "um", "huh", "hey", "hi", "well", "just", "like", "what", "who", "how",
                "when", "where", "why", "can", "can't", "will", "would", "could", "should", "have", "has", "had", "up", "down", "out", "now", "then", "too", "very", "okay", "ok", "get", "got", "go", "all",
                "some", "any", "one", "two", "know", "mean",
            ],
            &[
                "come", "came", "coming", "going", "gonna", "wanna", "good", "great", "nice", "right", "left", "really", "think", "thing", "things", "something", "nothing", "anything", "want", "need", "love",
                "look", "make", "made", "take", "time", "back", "over", "more", "much", "many", "only", "even", "also", "still", "again", "about", "after", "before", "because", "people", "person", "game",
                "play", "wait", "stop", "sorry", "thanks", "thank", "please", "hello", "maybe", "little", "around", "close", "first", "last", "other", "never", "always", "sure", "cool", "work", "home", "said",
                "tell", "talk", "feel", "give", "find", "they're", "we're", "let's", "what's", "there's", "didn't", "doesn't", "isn't", "wasn't", "world", "avatar", "friend", "guys", "actually", "literally",
            ],
        ),
        Lang::Fr => (
            &[
                "le", "la", "les", "l'", "un", "une", "des", "du", "de", "d'", "et", "ou", "mais", "donc", "si", "que", "qui", "quoi", "où", "à", "au", "aux", "en", "dans", "sur", "pour", "par", "avec", "je",
                "j'ai", "tu", "il", "elle", "on", "nous", "vous", "ils", "elles", "me", "te", "se", "moi", "toi", "lui", "mon", "ma", "mes", "ton", "ta", "tes", "son", "sa", "ses", "ce", "cet", "cette", "ça",
                "c'est", "est", "es", "suis", "sont", "était", "a", "as", "ai", "ont", "avez", "avons", "pas", "ne", "n'est", "non", "oui", "ouais", "ah", "oh", "euh", "ben", "bah", "hein", "bon", "bien", "là",
                "ici", "plus", "très", "tout", "tous", "fait", "va", "vais", "y",
            ],
            &[
                "viens", "vient", "venir", "faire", "dire", "voir", "quand", "comme", "alors", "aussi", "encore", "parce", "merci", "salut", "bonjour", "peut", "peux", "veux", "veut", "sais", "chose", "monde",
                "temps", "jamais", "toujours", "rien", "quelque", "beaucoup", "petit", "petite", "grand", "grande", "voilà", "attends", "allez", "aller", "même", "autre", "après", "avant", "juste", "vraiment",
            ],
        ),
        Lang::De => (
            &[
                "der", "die", "das", "den", "dem", "des", "ein", "eine", "einen", "einem", "einer", "und", "oder", "aber", "wenn", "weil", "dass", "ich", "du", "er", "sie", "es", "wir", "ihr", "mich", "mir", "dich",
                "dir", "ihn", "ihm", "uns", "euch", "mein", "meine", "dein", "deine", "sein", "seine", "ist", "bin", "bist", "sind", "seid", "war", "waren", "hat", "habe", "hab", "haben", "hast", "nicht", "kein",
                "keine", "ja", "nein", "ne", "oh", "ah", "äh", "ähm", "na", "so", "da", "hier", "dort", "in", "im", "an", "am", "auf", "aus", "bei", "mit", "nach", "von", "vom", "zu", "zum", "zur", "für", "was",
                "wer", "wie", "wo", "wann", "warum", "auch", "nur", "noch", "schon", "mal", "doch", "dann", "jetzt", "sehr",
            ],
            &[
                "komme", "kommt", "kommen", "komm", "gehen", "geht", "gehe", "machen", "macht", "mache", "kann", "kannst", "will", "willst", "muss", "gut", "okay", "danke", "bitte", "hallo", "alles", "nichts", "etwas",
                "immer", "wieder", "gleich", "genau", "vielleicht", "eigentlich", "einfach", "sagen", "sagt", "weiß", "wirklich", "leute", "ganz", "mehr", "viel", "klein", "groß", "warte", "stopp", "zeit",
            ],
        ),
        Lang::Es => (
            &[
                "el", "la", "los", "las", "un", "una", "unos", "y", "o", "pero", "si", "sí", "que", "qué", "de", "del", "a", "al", "en", "con", "por", "para", "sin", "yo", "tú", "tu", "él", "ella", "nosotros", "ellos",
                "me", "te", "se", "le", "lo", "nos", "mi", "mis", "su", "sus", "es", "soy", "eres", "son", "era", "está", "estoy", "estás", "están", "he", "ha", "has", "hay", "no", "ah", "oh", "eh", "este", "esta",
                "esto", "eso", "ese", "esa", "aquí", "ahí", "muy", "más", "ya", "bien", "como", "cómo", "cuando", "donde", "quien", "todo", "voy", "va", "vas", "ser",
            ],
            &[
                "vengo", "viene", "venir", "vamos", "bueno", "buena", "gracias", "hola", "hacer", "hace", "decir", "dice", "quiero", "quieres", "puede", "puedo", "tengo", "tiene", "ahora", "entonces", "también", "nada",
                "algo", "siempre", "nunca", "mucho", "poco", "grande", "pequeño", "tiempo", "gente", "cosa", "casa", "mismo", "otro", "otra", "porque", "claro", "verdad", "espera", "sabes",
            ],
        ),
    }
}

/// Listens to the wearer's microphone for a lesson: until dropped, said often enough, or for half a minute.
pub struct TeachListener {
    _alive: std_mpsc::Sender<()>,
}

impl TeachListener {
    /// `mic`: the one the wearer picked, or empty.
    pub fn start(lang: Lang, id: u32, mic: String, root: PathBuf, events: mpsc::UnboundedSender<SpeechEvent>) -> Self {
        let (alive, rx) = std_mpsc::channel();
        #[cfg(any(windows, target_os = "linux"))]
        std::thread::Builder::new()
            .name("teach".into())
            .spawn(move || ear::run(lang, id, &mic, &root, &rx, &events))
            .map_or_else(|e| tracing::warn!("teach it: {e}"), drop);
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            let _ = (lang, root, rx);
            let _ = events.send(SpeechEvent::TeachState(id, super::State::Unsupported));
        }
        Self { _alive: alive }
    }
}

#[cfg(any(windows, target_os = "linux"))]
mod ear {
    use std::path::Path;
    use std::sync::mpsc as std_mpsc;
    use std::time::{Duration, Instant};

    use anyhow::{Context, Result};
    use tokio::sync::mpsc;

    use super::super::caption::noise;
    use super::super::sound::{Sound, Source};
    use super::super::vosk::Model;
    use super::super::{pack, Lang, MicOpen, MicUse, SpeechEvent, State};
    use super::{MOST_S, TIMES};

    pub fn run(lang: Lang, id: u32, mic: &str, root: &Path, alive: &std_mpsc::Receiver<()>, events: &mpsc::UnboundedSender<SpeechEvent>) {
        super::super::sound::init();
        let end = match lesson(lang, id, mic, root, alive, events) {
            Ok(()) => State::Off,
            Err(e) => State::Failed(format!("{e:#}")),
        };
        let _ = events.send(SpeechEvent::TeachState(id, end));
    }

    fn lesson(lang: Lang, id: u32, mic: &str, root: &Path, alive: &std_mpsc::Receiver<()>, events: &mpsc::UnboundedSender<SpeechEvent>) -> Result<()> {
        let _ = events.send(SpeechEvent::TeachState(id, State::Loading));
        let (dll, dir) = pack::installed(root, lang).context("Download the language pack first.")?;
        let model = Model::load(&dll, &dir)?;
        let mut rec = model.dictation()?;
        let mut sound = Sound::open(Source::Mic(mic))?;
        let _open = MicOpen::new(MicUse::Teach, events);
        let _ = events.send(SpeechEvent::TeachState(id, State::Listening));
        let (start, mut times) = (Instant::now(), 0);
        while times < TIMES && start.elapsed() < Duration::from_secs(MOST_S) {
            if matches!(alive.try_recv(), Err(std_mpsc::TryRecvError::Disconnected)) {
                break;
            }
            sound.wait();
            let pcm = sound.pull()?;
            if !pcm.is_empty() && rec.accept(&pcm) {
                let text = rec.result();
                if !noise(&text) {
                    times += 1;
                    let _ = events.send(SpeechEvent::Taught(id, text));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(what: What, phrase: &str) -> Target {
        Target { what, phrase: phrase.into() }
    }

    fn used() -> Vec<Used> {
        [(What::Count, "I'm cumming", "I'm cumming"), (What::Count, "I came", "I came"), (What::Bigger, "", "bigger"), (What::Smaller, "", "smaller"), (What::Word, "good girl", "good girl")]
            .map(|(w, p, text)| Used { target: t(w, p), text: text.into() })
            .to_vec()
    }

    #[test]
    fn it_learns_and_forgets() {
        let mut b = Book::default();
        let big = t(What::Bigger, "");
        assert_eq!(b.hear(Lang::En, &big, "Beggar ", &used()), Outcome::Learned);
        assert_eq!(b.hear(Lang::En, &big, "beggar", &used()), Outcome::Known);
        assert_eq!(b.hear(Lang::En, &big, "get bigger", &used()), Outcome::Known, "it hears that already");
        assert_eq!(b.of(Lang::En, &big).collect::<Vec<_>>(), ["beggar"]);
        assert_eq!(b.of(Lang::De, &big).count(), 0);
        assert_eq!(b.hear(Lang::En, &t(What::Count, "I'm cumming"), "i'm coming", &used()), Outcome::Known, "the same word to the recogniser");

        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("voice.json");
        b.save(&f).unwrap();
        assert_eq!(Book::load(&f), b);
        let one = b.list[0].clone();
        assert!(b.forget(&one) && !b.forget(&one) && b.list.is_empty());
        std::fs::write(&f, "{broken").unwrap();
        assert_eq!(Book::load(&f), Book::default());
    }

    #[test]
    fn it_refuses_what_people_say_all_the_time() {
        let mut b = Book::default();
        for s in ["", "the", "yeah", "big", "um", "coming", "it is", "oh yeah okay", "one two one two one two seven", "a b c d e f gee"] {
            assert_eq!(b.hear(Lang::En, &t(What::Bigger, ""), s, &used()), Outcome::Common, "{s}");
        }
        assert_eq!(b.hear(Lang::En, &t(What::Word, "good girl"), "girl", &used()), Outcome::Common, "a part of it is not all of it");
        for (lang, s) in [(Lang::Fr, "ouais"), (Lang::Fr, "c'est ça"), (Lang::De, "komme"), (Lang::De, "ja genau das"), (Lang::Es, "gracias")] {
            let got = b.hear(lang, &t(What::Bigger, ""), s, &[]);
            assert_eq!(got == Outcome::Common, s != "ja genau das", "{s}: {got:?}");
        }
    }

    #[test]
    fn a_spelling_belongs_to_one_phrase() {
        let mut b = Book::default();
        assert_eq!(b.hear(Lang::En, &t(What::Bigger, ""), "I came", &used()), Outcome::Taken("I came".into()));
        assert_eq!(b.hear(Lang::En, &t(What::Bigger, ""), "smaller", &used()), Outcome::Taken("smaller".into()));
        assert_eq!(b.hear(Lang::En, &t(What::Word, "good girl"), "much bigger", &used()), Outcome::Taken("bigger".into()), "it would set off both");
        assert_eq!(b.hear(Lang::En, &t(What::Bigger, ""), "beggar", &used()), Outcome::Learned);
        assert_eq!(b.hear(Lang::En, &t(What::Smaller, ""), "beggar", &used()), Outcome::Taken("beggar".into()));
        assert_eq!(b.list.len(), 1);
    }

    #[test]
    fn there_is_an_end_to_it() {
        let mut b = Book::default();
        let say = |b: &mut Book, w: Target, n: usize| b.hear(Lang::En, &w, &format!("purple{n}"), &[]);
        for n in 0..MAX_EACH {
            assert_eq!(say(&mut b, t(What::Bigger, ""), n), Outcome::Learned);
        }
        assert_eq!(say(&mut b, t(What::Bigger, ""), 99), Outcome::Full);
        for n in 100..200 {
            say(&mut b, t(What::Word, &format!("word {n}")), n);
        }
        assert_eq!(b.list.len(), MAX_ALL);
    }
}
