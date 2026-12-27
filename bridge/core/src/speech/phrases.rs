//! Which words count. The recogniser only knows a short list: the phrases, and the words that turn them
//! into something else ("I'm coming over", "when I came").

use super::{Kind, Lang, SpeechSettings};

/// Most phrases of one kind, and the longest one.
pub const MAX_PHRASES: usize = 40;
pub const MAX_LEN: usize = 60;

pub fn usual(lang: Lang, kind: Kind) -> &'static [&'static str] {
    match (lang, kind) {
        (Lang::En, Kind::Count) => &["I'm cumming", "I came", "I just came", "cumming inside you", "I finished inside", "I'm finishing"],
        (Lang::En, Kind::Close) => &["gonna cum", "going to cum", "about to cum", "I'm close", "so close", "almost there"],
        (Lang::Fr, Kind::Count) => &["je jouis", "je viens", "j'ai joui", "je viens de jouir"],
        (Lang::Fr, Kind::Close) => &["je vais jouir", "je vais venir", "presque"],
        (Lang::De, Kind::Count) => &["ich komme", "ich bin gekommen", "ich spritze"],
        (Lang::De, Kind::Close) => &["ich komme gleich", "gleich komme ich", "fast so weit"],
        (Lang::Es, Kind::Count) => &["me vengo", "me corro", "me estoy viniendo", "me estoy corriendo", "me vine", "me corrí"],
        (Lang::Es, Kind::Close) => &["me voy a venir", "me voy a correr", "estoy a punto"],
    }
}

/// Words right before or right after a phrase that make it mean something else.
fn guards(lang: Lang) -> (&'static [&'static str], &'static [&'static str]) {
    match lang {
        Lang::En => (
            &["if", "when", "before", "until", "wish", "like", "never", "not", "since", "that"],
            &["over", "to", "home", "back", "from", "with", "later", "tomorrow", "tonight", "soon", "up", "down", "here", "there", "around", "by", "online", "after", "yet"],
        ),
        Lang::Fr => (
            &["si", "quand", "que", "avant", "pas"],
            &["de", "demain", "chez", "avec", "te", "voir", "à", "au", "ici", "vers", "plus", "pas", "tard", "du", "bientôt"],
        ),
        Lang::De => (
            &["wenn", "ob", "dass", "bevor", "nicht"],
            &["aus", "nach", "zu", "zum", "zur", "mit", "später", "morgen", "gleich", "nicht", "vorbei", "wieder", "zurück", "rein", "rüber", "noch"],
        ),
        Lang::Es => (&["no", "si", "cuando", "casi", "que"], &["a", "de", "con", "mañana", "para", "por", "luego"]),
    }
}

/// The phrases in use: the wearer's own, or the usual ones.
pub fn chosen(s: &SpeechSettings, kind: Kind) -> Vec<String> {
    let own = if kind == Kind::Count { &s.count } else { &s.close };
    let own: Vec<&str> = own.iter().map(|t| t.trim()).filter(|t| !t.is_empty()).collect();
    let list = if own.is_empty() { usual(s.lang, kind).to_vec() } else { own };
    list.into_iter().take(MAX_PHRASES).map(|t| t.chars().take(MAX_LEN).collect()).collect()
}

/// A phrase as the recogniser would write it, to tell whether two are the same.
pub fn same(text: &str, lang: Lang) -> String {
    words(text, lang).join(" ")
}

/// Lower case, plain apostrophes, no other signs, and one spelling for words that sound the same.
fn words(text: &str, lang: Lang) -> Vec<String> {
    text.to_lowercase()
        .replace(['’', '`'], "'")
        .split(|c: char| !(c.is_alphanumeric() || c == '\'' || c == '[' || c == ']'))
        .filter(|w| !w.is_empty())
        .map(|w| {
            let w = if lang != Lang::En {
                w
            } else {
                match w {
                    "cum" => "come",
                    "cumming" | "cummin" | "comin" | "cumin" | "cummin'" | "comin'" => "coming",
                    "cummed" => "came",
                    "im" => "i'm",
                    _ => w,
                }
            };
            w.to_owned()
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Phrase {
    kind: Kind,
    /// As the wearer wrote it.
    text: String,
    words: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Phrases {
    list: Vec<Phrase>,
    before: &'static [&'static str],
    after: &'static [&'static str],
    lang: Lang,
    /// Phrases with a word the recogniser doesn't know.
    pub unknown: Vec<String>,
}

impl Phrases {
    /// `knows`: whether the recogniser has a word.
    pub fn new(s: &SpeechSettings, knows: impl Fn(&str) -> bool) -> Self {
        let (before, after) = guards(s.lang);
        let mut out = Self { list: Vec::new(), before, after, lang: s.lang, unknown: Vec::new() };
        for kind in [Kind::Count, Kind::Close] {
            for text in chosen(s, kind) {
                let words = words(&text, s.lang);
                if words.is_empty() {
                    continue;
                }
                if words.iter().all(|w| knows(w)) {
                    out.list.push(Phrase { kind, text, words });
                } else {
                    out.unknown.push(text);
                }
            }
        }
        for (kind, text, spelling) in &s.learned {
            let words = words(spelling, s.lang);
            if !words.is_empty() && words.iter().all(|w| knows(w)) {
                out.list.push(Phrase { kind: *kind, text: text.clone(), words });
            }
        }
        // The longest one says the most.
        out.list.sort_by_key(|p| std::cmp::Reverse(p.words.len()));
        out
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// Everything the recogniser has to know, as the JSON list it takes. Other words become `[unk]`.
    pub fn grammar(&self, knows: impl Fn(&str) -> bool) -> String {
        let mut all: Vec<String> = self.list.iter().map(|p| p.words.join(" ")).collect();
        all.extend(self.list.iter().flat_map(|p| p.words.clone()));
        all.extend(self.before.iter().chain(self.after).filter(|w| knows(w)).map(|w| (*w).to_owned()));
        all.sort();
        all.dedup();
        all.push("[unk]".into());
        serde_json::to_string(&all).unwrap_or_default()
    }

    /// The phrase in what was said, if one is there and means it. One that counts goes first.
    pub fn find(&self, said: &str) -> Option<(Kind, &str)> {
        let said = words(said, self.lang);
        let mut close = None;
        for p in &self.list {
            let there = said.windows(p.words.len()).enumerate().any(|(i, w)| {
                let ok = |at: Option<&String>, list: &[&str]| at.is_none_or(|w| !list.contains(&w.as_str()));
                w == p.words && ok(i.checked_sub(1).and_then(|i| said.get(i)), self.before) && ok(said.get(i + p.words.len()), self.after)
            });
            match p.kind {
                _ if !there => {}
                Kind::Count => return Some((Kind::Count, &p.text)),
                Kind::Close => close = close.or(Some((Kind::Close, p.text.as_str()))),
            }
        }
        close
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(lang: Lang) -> Phrases {
        Phrases::new(&SpeechSettings { lang, ..Default::default() }, |_| true)
    }

    #[test]
    fn it_tells_the_real_thing_from_the_rest() {
        let p = of(Lang::En);
        let kind = |s| p.find(s).map(|f| f.0);
        for s in ["I'm coming", "oh god i'm coming", "i came", "i just came", "i'm coming inside you", "I’m cumming!", "[unk] i'm coming [unk]"] {
            assert_eq!(kind(s), Some(Kind::Count), "{s}");
        }
        for s in ["i'm gonna come", "i'm about to come", "i'm so close"] {
            assert_eq!(kind(s), Some(Kind::Close), "{s}");
        }
        for s in ["don't come yet", "did you come", "i'm not coming yet", "i came home", "i'm coming over later", "are you coming to the party", "when i came", "come inside me", "[unk]", ""] {
            assert_eq!(kind(s), None, "{s}");
        }
        assert_eq!(p.find("i just came"), Some((Kind::Count, "I just came")));
    }

    #[test]
    fn other_languages() {
        let kind = |l, s| of(l).find(s).map(|f| f.0);
        assert_eq!(kind(Lang::Fr, "je viens de jouir"), Some(Kind::Count));
        assert_eq!(kind(Lang::Fr, "je viens demain"), None);
        assert_eq!(kind(Lang::Fr, "je vais jouir"), Some(Kind::Close));
        assert_eq!(kind(Lang::De, "ich komme"), Some(Kind::Count));
        assert_eq!(kind(Lang::De, "ich komme gleich"), Some(Kind::Close));
        assert_eq!(kind(Lang::Es, "me vengo"), Some(Kind::Count));
        assert_eq!(kind(Lang::Es, "casi me vengo"), None);
    }

    #[test]
    fn learned_spellings_mean_their_phrase() {
        let learned = vec![(Kind::Count, "I'm cumming".into(), "um humming".into()), (Kind::Close, "I'm close".into(), "blorp".into())];
        let p = Phrases::new(&SpeechSettings { learned, ..Default::default() }, |w| w != "blorp");
        assert_eq!(p.find("oh um humming"), Some((Kind::Count, "I'm cumming")));
        assert_eq!(p.find("when um humming"), None, "the words around it still turn it around");
        assert_eq!(p.find("i'm coming"), Some((Kind::Count, "I'm cumming")), "the phrase itself stays");
        assert!(p.grammar(|_| true).contains("um humming") && p.unknown.is_empty());
    }

    #[test]
    fn own_phrases_and_unknown_words() {
        let s = SpeechSettings { count: vec!["  Filling you up ".into(), "blorp it".into(), " ".into()], ..Default::default() };
        let p = Phrases::new(&s, |w| w != "blorp");
        assert_eq!(p.find("i'm filling you up"), Some((Kind::Count, "Filling you up")));
        assert_eq!(p.find("i'm coming"), None, "the usual ones are replaced");
        assert_eq!(p.unknown, ["blorp it"]);
        let g: Vec<String> = serde_json::from_str(&p.grammar(|w| w != "over")).unwrap();
        assert!(g.contains(&"filling you up".into()) && g.contains(&"[unk]".into()) && !g.contains(&"over".into()));
        assert!(!g.iter().any(|w| w.contains("blorp")));
    }
}
