//! The speech test: while someone is in, a small speech recogniser on this PC listens to VRChat's sound for
//! phrases like "I'm cumming". It only shows what it would have counted, except for the wearer's own voice
//! while their plug is in someone, when they switched that on. The sound is never kept or sent, and neither
//! is what else was said: only the wearer's own phrase, and when.

use serde::{Deserialize, Serialize};

#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
mod backup;
pub mod caption;
mod listen;
pub mod pack;
pub mod phrases;
pub mod size;
#[cfg(any(windows, target_os = "linux"))]
#[cfg_attr(target_os = "linux", path = "speech/sound_linux.rs")]
mod sound;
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
    /// Comes from the Speech recognition integration, like `second`: neither is saved here.
    #[serde(skip)]
    pub lang: Lang,
    /// A backup for people who speak two, from the same place. It has only its usual phrases.
    #[serde(skip)]
    pub second: Option<Lang>,
    /// Listen to the wearer's own microphone too.
    pub mic: bool,
    /// Listen while the wearer's plug is in someone too. Its own switch: the question asked before 0.14 only named sockets.
    pub plug: bool,
    /// The wearer's own voice counts then: in the SPS stats, and for the partner's pregnancy.
    pub counts: bool,
    /// Phrases that count, and ones that only say it is close. Empty: the usual ones of the language.
    pub count: Vec<String>,
    pub close: Vec<String>,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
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
}

/// What came of a phrase.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// It changed the wearer's numbers.
    Counted,
    /// This time was counted already.
    Already,
    /// Only a test: it would have counted.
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

/// The speech test as the window shows it.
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
    pub unknown: Vec<String>,
    pub heard: Vec<Heard>,
    /// The language's usual phrases.
    pub count: Vec<&'static str>,
    pub close: Vec<&'static str>,
}
