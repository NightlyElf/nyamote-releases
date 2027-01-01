//! Speech recognition on this PC. Here: phrases like "I'm cumming", listened for while someone is in. They are
//! only listed, except the wearer's own voice while their plug is in someone, when they switched that on. The sound
//! is never kept or sent, and neither is what else was said: only the phrase, and when.
//!
//! Nothing opens the microphone by itself: each use has its own listener, and tells with [`MicOpen`] when it does.

use serde::{Deserialize, Serialize};

#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
mod backup;
pub mod caption;
mod listen;
pub mod pack;
#[cfg(any(windows, target_os = "linux"))]
mod parakeet;
pub mod phrases;
pub mod size;
#[cfg(any(windows, target_os = "linux"))]
#[cfg_attr(target_os = "linux", path = "speech/sound_linux.rs")]
mod sound;
pub mod teach;
#[cfg(any(windows, target_os = "linux"))]
mod vosk;

pub use listen::Listener;
pub use pack::Pack;

/// The bridge can listen on this system.
pub const CAN_LISTEN: bool = cfg!(any(windows, target_os = "linux"));

/// What the recogniser listens for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Lang {
    #[default]
    En,
    Fr,
    De,
    Es,
}

impl Lang {
    pub const ALL: [Self; 4] = [Self::En, Self::Fr, Self::De, Self::Es];
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SpeechSettings {
    pub enabled: bool,
    /// Comes from the settings around this one, like `second`: neither is saved here.
    #[serde(skip)]
    pub lang: Lang,
    /// A backup for people who speak two, from the same place. It has only its usual phrases.
    #[serde(skip)]
    pub second: Option<Lang>,
    /// Listen to the wearer's own microphone too.
    pub mic: bool,
    /// Listen while the wearer's plug is in someone too. Its own switch: the question asked before 0.14 only named sockets.
    pub plug: bool,
    /// The wearer's own voice counts then, for everything that uses it.
    pub counts: bool,
    /// Phrases that count, and ones that only say it is close. Empty: the usual ones of the language.
    pub count: Vec<String>,
    pub close: Vec<String>,
    /// More ways to spell them, from "Teach it": the phrase, and the spelling. Kept in a file of its own.
    #[serde(skip)]
    pub learned: Vec<(Kind, String, String)>,
}

/// A microphone of this PC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Mic {
    /// As the system knows it.
    pub id: String,
    pub name: String,
}

/// The microphones that are there now. It opens none of them.
pub fn microphones() -> Vec<Mic> {
    #[cfg(any(windows, target_os = "linux"))]
    {
        // On a thread of its own: Windows wants that set up in a way the window's threads may not be.
        let look = || {
            sound::init();
            sound::mics().unwrap_or_else(|e| {
                tracing::warn!("microphones: {e:#}");
                Vec::new()
            })
        };
        std::thread::spawn(look).join().unwrap_or_default()
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    Vec::new()
}

/// What has the microphone open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MicUse {
    Height,
    Words,
    Cum,
    Captions,
    Teach,
}

/// Lives as long as the microphone is open for that.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
pub(crate) struct MicOpen {
    what: MicUse,
    events: tokio::sync::mpsc::UnboundedSender<SpeechEvent>,
}

#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
impl MicOpen {
    pub fn new(what: MicUse, events: &tokio::sync::mpsc::UnboundedSender<SpeechEvent>) -> Self {
        let _ = events.send(SpeechEvent::Mic(what, true));
        Self { what, events: events.clone() }
    }
}

impl Drop for MicOpen {
    fn drop(&mut self) {
        let _ = self.events.send(SpeechEvent::Mic(self.what, false));
    }
}

impl SpeechSettings {
    /// The wearer's voice counts: only from their microphone, and only for their plug.
    pub fn mine_counts(&self) -> bool {
        self.mic && self.plug && self.counts
    }
}

/// Why it doesn't listen now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Quiet {
    /// No contact right now.
    #[default]
    NoContact,
    /// No avatar yet: VRChat is closed or the avatar loads.
    NoAvatar,
    /// This avatar has nothing it could listen for.
    NoZones,
    /// Contact, but only in sockets that don't count.
    OtherSocket,
    /// The wearer's plug is in, and they didn't switch that on.
    PlugOff,
}

/// What the listener does now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
#[serde(tag = "is", content = "why", rename_all = "snake_case")]
pub enum State {
    #[default]
    Off,
    /// Only on Windows and Linux.
    Unsupported,
    /// Nobody is in, so it doesn't listen.
    Waiting,
    Loading,
    /// VRChat isn't running.
    NoVrchat,
    Listening,
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Count,
    Close,
}

/// From the listener to the engine.
#[derive(Debug, Clone, PartialEq)]
pub enum SpeechEvent {
    State(State),
    /// The pack of a language, and how many MB are still to be downloaded.
    Pack(Lang, Pack, u32),
    /// The same for the better recogniser.
    Better(Pack, u32),
    /// Phrases with words the language pack doesn't know.
    Unknown(Vec<String>),
    /// One of the wearer's phrases.
    Heard { kind: Kind, phrase: String, mic: bool },
    /// What the listener of the Height integration does.
    SizeState(State),
    /// One of the wearer's trigger words, by its place in their list. Only from their own microphone.
    Word(usize),
    /// Trigger words that the language pack doesn't know.
    WordsUnknown(Vec<String>),
    /// "Bigger" or "Smaller", from the wearer or someone else, and how loud (0–100).
    Size { way: size::Way, mine: bool, loud: u8 },
    /// What the listener of the live captions does.
    CaptionState(State),
    /// What the wearer says: so far, or all of it.
    Caption { text: String, end: bool },
    /// Something opened the wearer's microphone, or closed it again.
    Mic(MicUse, bool),
    /// What the listener of "Teach it" does, for the lesson with this number. Off: it is over.
    TeachState(u32, State),
    /// What the recogniser wrote down, of all the words it knows.
    Taught(u32, String),
}

/// What came of a phrase.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// It changed the wearer's numbers.
    Counted,
    /// This time was counted already.
    Already,
    /// It would have, but only the wearer's own voice can, and only when they switched that on.
    Would,
    No,
}

/// A phrase that was heard, as the window shows it. Kept until the bridge closes.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Heard {
    /// Unix milliseconds.
    pub at: i64,
    pub kind: Kind,
    pub phrase: String,
    pub mic: bool,
    pub outcome: Outcome,
}

/// Phrases for cumming, as the window shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct SpeechLive {
    pub state: State,
    /// Why, while the state is waiting.
    pub quiet: Quiet,
    pub pack: Pack,
    /// The size of the download, in MB.
    pub mb: u32,
    /// The same for the second language.
    pub pack2: Pack,
    pub mb2: u32,
    /// The same for the better recogniser.
    pub better: Pack,
    pub better_mb: u32,
    pub unknown: Vec<String>,
    pub heard: Vec<Heard>,
    /// The language's usual phrases.
    pub count: Vec<&'static str>,
    pub close: Vec<&'static str>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What this PC has. Nothing is opened.
    #[test]
    #[ignore = "needs a sound card"]
    fn the_microphones_here() {
        let all = microphones();
        println!("{} found, {} with a name", all.len(), all.iter().filter(|m| !m.name.is_empty()).count());
        assert!(all.iter().all(|m| !m.id.is_empty()));
    }

    /// A picked microphone that isn't there: the default one is used.
    #[test]
    #[ignore = "needs a microphone"]
    #[cfg(windows)]
    fn a_missing_microphone_is_no_end() {
        std::thread::spawn(|| {
            sound::init();
            let pcm = |id: &str| {
                let mut s = sound::Sound::open(sound::Source::Mic(id)).unwrap();
                let (start, mut n) = (std::time::Instant::now(), 0);
                while start.elapsed().as_millis() < 700 {
                    s.wait();
                    n += s.pull().unwrap().len();
                }
                n
            };
            assert!(pcm("{0.0.1.00000000}.{00000000-0000-0000-0000-000000000000}") > 0 && pcm("nonsense") > 0);
            for m in microphones() {
                println!("{} samples", pcm(&m.id));
            }
        })
        .join()
        .unwrap();
    }
}
