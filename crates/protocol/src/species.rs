//! What an avatar is: its amounts, its eggs, and how its babies look.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Species {
    #[default]
    Humanoid,
    Canine,
    Feline,
    Equine,
    Bovine,
    Rabbit,
    Reptile,
    Dragon,
    Avian,
    Aquatic,
    Insectoid,
    Robot,
    Alien,
    Demon,
    Slime,
}

impl Species {
    /// How much they come, next to a humanoid of the same height.
    pub fn factor(self) -> f64 {
        match self {
            Self::Humanoid | Self::Reptile => 1.0,
            Self::Canine | Self::Robot => 1.5,
            Self::Feline | Self::Rabbit | Self::Avian => 0.6,
            Self::Equine | Self::Aquatic => 4.0,
            Self::Bovine | Self::Slime => 3.0,
            Self::Dragon => 5.0,
            Self::Insectoid => 0.8,
            Self::Alien | Self::Demon => 2.0,
        }
    }

    /// They leave eggs too, unless the wearer says otherwise.
    pub fn eggs(self) -> bool {
        self == Self::Insectoid
    }
}
