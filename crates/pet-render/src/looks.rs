use pet_core::PetSpecies;
use serde::{Deserialize, Serialize};

use crate::palette::{Color, Palette};

/// A drawing preset. Physics and pickup rules always come from the species.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PetLook {
    Ink,
    Ginger,
    Calico,
    Beagle,
    Corgi,
    Dachshund,
    Snow,
    Lop,
    Dutch,
}

impl PetLook {
    pub const ALL: [Self; 9] = [
        Self::Ink,
        Self::Ginger,
        Self::Calico,
        Self::Beagle,
        Self::Corgi,
        Self::Dachshund,
        Self::Snow,
        Self::Lop,
        Self::Dutch,
    ];

    pub const fn species(self) -> PetSpecies {
        match self {
            Self::Ink | Self::Ginger | Self::Calico => PetSpecies::Cat,
            Self::Beagle | Self::Corgi | Self::Dachshund => PetSpecies::Dog,
            Self::Snow | Self::Lop | Self::Dutch => PetSpecies::Rabbit,
        }
    }

    pub fn resolve(species: PetSpecies, selected: Option<Self>) -> Self {
        selected
            .filter(|look| look.species() == species)
            .unwrap_or(match species {
                PetSpecies::Cat => Self::Ink,
                PetSpecies::Dog => Self::Beagle,
                PetSpecies::Rabbit => Self::Snow,
            })
    }

    pub(crate) fn colors(self, base: Palette) -> Palette {
        use PetLook::*;
        let (body, accent, outline, eyes) = match self {
            Ink => return base,
            Ginger => (0xf3a044, 0xffefcf, 0xb65a28, 0xfff5da),
            Calico => (0xffedd6, 0xeb8847, 0x433437, 0xfff9ec),
            Beagle => (0xcb7841, 0xffebcc, 0x5d3530, 0xfff3de),
            Corgi => (0xee9a46, 0xffeed5, 0xb0572d, 0xfff7e7),
            Dachshund => (0x412f3b, 0xdd8950, 0x291f2d, 0xffe7c1),
            Snow => (0xf5e7dc, 0xf4ab9e, 0xbd9392, 0xffe5d1),
            Lop => (0xd5a282, 0xffe8d7, 0x82504a, 0xfff3df),
            Dutch => (0x62637b, 0xfff6e6, 0x363649, 0xffedd9),
        };
        Palette {
            body: Color::rgb(body),
            accent: Color::rgb(accent),
            outline: Color::rgb(outline),
            eyes: Color::rgb(eyes),
            ..base
        }
    }
}
