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
    RedFox,
    Fennec,
    RedPanda,
    Panda,
    Teddy,
    Polar,
    Golden,
    Pearl,
    Capybara,
}

impl PetLook {
    pub const ALL: [Self; 18] = [
        Self::Ink,
        Self::Ginger,
        Self::Calico,
        Self::Beagle,
        Self::Corgi,
        Self::Dachshund,
        Self::Snow,
        Self::Lop,
        Self::Dutch,
        Self::RedFox,
        Self::Fennec,
        Self::RedPanda,
        Self::Panda,
        Self::Teddy,
        Self::Polar,
        Self::Golden,
        Self::Pearl,
        Self::Capybara,
    ];

    pub const fn species(self) -> PetSpecies {
        match self {
            Self::Ink | Self::Ginger | Self::Calico => PetSpecies::Cat,
            Self::Beagle | Self::Corgi | Self::Dachshund => PetSpecies::Dog,
            Self::Snow | Self::Lop | Self::Dutch => PetSpecies::Rabbit,
            Self::RedFox | Self::Fennec | Self::RedPanda => PetSpecies::Fox,
            Self::Panda | Self::Teddy | Self::Polar => PetSpecies::Bear,
            Self::Golden | Self::Pearl | Self::Capybara => PetSpecies::Hamster,
        }
    }

    pub fn resolve(species: PetSpecies, selected: Option<Self>) -> Self {
        selected
            .filter(|look| look.species() == species)
            .unwrap_or(match species {
                PetSpecies::Cat => Self::Ink,
                PetSpecies::Dog => Self::Beagle,
                PetSpecies::Rabbit => Self::Snow,
                PetSpecies::Fox => Self::RedFox,
                PetSpecies::Bear => Self::Panda,
                PetSpecies::Hamster => Self::Golden,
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
            RedFox => (0xe57034, 0xfff2dc, 0x442a26, 0xffefc6),
            Fennec => (0xf0cba1, 0xfff7ea, 0x8b6046, 0xfff4dd),
            RedPanda => (0xc85532, 0xfff1dc, 0x362426, 0xffecd0),
            Panda => (0xf8f4ec, 0x2d2b35, 0x26242e, 0xfff5e4),
            Teddy => (0xb9784a, 0xfae3c2, 0x5d3826, 0xfff2dc),
            Polar => (0xf0f4fa, 0xd8e5f4, 0x6b7c92, 0xfff7ec),
            Golden => (0xe6a35a, 0xfff5e3, 0x86502c, 0xfff4df),
            Pearl => (0xf5f0ea, 0xb7b1be, 0x666170, 0xfff7eb),
            Capybara => (0xa77452, 0xd8b18c, 0x4a3123, 0xfff0da),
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
