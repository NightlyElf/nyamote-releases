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
    pub const ALL: [Self; 15] = [
        Self::Humanoid,
        Self::Canine,
        Self::Feline,
        Self::Equine,
        Self::Bovine,
        Self::Rabbit,
        Self::Reptile,
        Self::Dragon,
        Self::Avian,
        Self::Aquatic,
        Self::Insectoid,
        Self::Robot,
        Self::Alien,
        Self::Demon,
        Self::Slime,
    ];

    /// How much they come, next to a humanoid of the same height. The built-in number: see [`crate::tuning`].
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

    /// They leave eggs too, unless the wearer says otherwise. Built in, like the amount.
    pub fn eggs(self) -> bool {
        self == Self::Insectoid
    }
}
