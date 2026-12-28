//! Wire protocol shared by the Nyamote server, the desktop bridge and web viewers.
//!
//! Every WebSocket frame is one JSON object with a `"t"` field naming the message.
//! Parameter names never carry the `/avatar/parameters/` prefix; use [`osc::param_address`].

pub mod bridge;
pub mod carry;
pub mod close;
pub mod cycle;
pub mod kink;
pub mod osc;
pub mod oscquery;
pub mod prefabs;
pub mod rules;
pub mod species;
pub mod tuning;
pub mod value;
pub mod viewer;

pub use value::{Access, ParamInfo, ParamKind, Value};

/// Bumped when a change breaks old bridges. The server refuses a bridge with a different major.
pub const PROTOCOL_VERSION: u32 = 1;
