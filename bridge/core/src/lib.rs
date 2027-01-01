//! The Nyamote bridge without a window. It finds VRChat on this PC, reads the avatar, links to the
//! Nyamote server and carries changes both ways. The desktop app (`bridge/src-tauri`) is a thin shell
//! around [`runtime::start`]; nothing here needs a window or Windows itself, so a mobile shell can
//! reuse it.

pub mod close;
pub mod console;
pub mod depth;
pub mod dns;
pub mod diary;
pub mod family;
pub mod engine;
pub mod feet;
pub mod finish;
pub mod integrations;
pub mod kink;
pub mod kinky;
pub mod link;
pub mod oscquery_host;
pub mod overlay;
pub mod pair;
pub mod platform;
pub mod picks;
pub mod plays;
pub mod models;
pub mod nearby;
pub mod vore;
pub mod pregnancy;
pub mod reports;
pub mod runtime;
pub mod secret;
pub mod seen;
pub mod settings;
pub mod speech;
pub mod shape;
pub mod species;
pub mod spstats;
pub mod stream;
pub mod sync;
pub mod vrchat;
pub mod vrclog;
pub mod wrist;

pub use engine::{Status, UiEvent};
pub use nyamote_protocol::prefabs::CounterKind;
pub use runtime::{start, Command, Handle, Options};
pub use settings::Settings;
