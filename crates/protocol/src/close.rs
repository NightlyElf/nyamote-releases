//! What partners who are linked in game tell each other through the server. Their avatars only say who they are, with a
//! number the server made up; everything after that goes this way, and only for as long as they are linked.
//!
//! Only words and numbers come of it: nothing here reaches a device.

use serde::{Deserialize, Serialize};

use crate::kink::HeatKind;
use crate::species::Species;

/// Two finishes this far apart at most, in seconds, are one together.
pub const SYNC_SECS: u64 = 10;
/// Whoever was milked says how much within this many seconds after someone drank.
pub const DRINK_SECS: u64 = 20;
/// Of several cocks at once, this many are told apart.
pub const MAX_SHOTS: usize = 4;
const MAX_EGGS: u32 = 1000;

/// One cock's finish.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Given {
    pub ml: u16,
    #[serde(default)]
    pub eggs: u32,
}

/// Bridge → server, and from there to those linked with the wearer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Close {
    /// How the wearer is now: in heat, and whether others may know that a headpat was theirs.
    Mood {
        #[serde(default)]
        heat: Option<HeatKind>,
        #[serde(default)]
        pats: bool,
    },
    /// The wearer finished in someone. `since`: how long they were in, in ms, to tell in whom.
    Gave {
        shots: Vec<Given>,
        species: Species,
        #[serde(default)]
        since: u32,
    },
    /// The wearer finished, wherever. The server doesn't pass it on, it only looks who else did.
    Came,
    /// The wearer drinks from whoever their avatar milks now. To the other bridge: they drank what was just milked.
    Drink,
    /// Someone's avatar milked the wearer of this much. To the other bridge: that is what they drank.
    Milked { ml: u16 },
    /// The wearer's hand is on someone's head.
    Pat,
}

impl Close {
    /// Within what the wearer's bridge would send.
    pub fn tidy(mut self) -> Self {
        if let Self::Gave { shots, .. } = &mut self {
            shots.truncate(MAX_SHOTS);
            shots.retain(|s| s.ml > 0);
            shots.iter_mut().for_each(|s| s.eggs = s.eggs.min(MAX_EGGS));
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_cut_to_what_makes_sense() {
        let one = |ml, eggs| Given { ml, eggs };
        let all = Close::Gave { shots: vec![one(0, 5), one(9, u32::MAX), one(1, 0), one(2, 0), one(3, 0)], species: Species::Dragon, since: 5 };
        assert_eq!(all.tidy(), Close::Gave { shots: vec![one(9, MAX_EGGS), one(1, 0), one(2, 0)], species: Species::Dragon, since: 5 });
        assert_eq!(serde_json::to_string(&Close::Milked { ml: 7 }).unwrap(), r#"{"do":"milked","ml":7}"#);
        assert!(serde_json::from_str::<Close>(r#"{"do":"shock"}"#).is_err());
    }
}
