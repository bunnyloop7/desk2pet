use serde::{Deserialize, Serialize};

use crate::physics::GrabZone;
use crate::windows::PlatformConvention;

const REFERENCE_SIZE_PX: f32 = 240.0;
const REFERENCE_STRIDE_PX: f32 = 44.0;
const AUTONOMOUS_SHARE: f64 = 0.10;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivityRange {
    Quiet,
    #[default]
    Normal,
    Free,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Liveliness {
    Quiet,
    #[default]
    Normal,
    Active,
}

impl Liveliness {
    pub fn budget_share(self) -> f32 {
        match self {
            Self::Quiet => 0.4,
            Self::Normal => 0.7,
            Self::Active => 1.0,
        }
    }

    pub fn rest_interval_scale(self) -> f32 {
        match self {
            Self::Quiet => 2.5,
            Self::Normal => 1.4,
            Self::Active => 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PetSpecies {
    #[default]
    Cat,
    Dog,
    Rabbit,
    Fox,
    Bear,
    Hamster,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct BodyProfile {
    pub species: PetSpecies,
    pub max_stretch: f32,
    pub sag: f32,
    pub ungrabbable: &'static [GrabZone],
    pub stride_px: f32,
}

impl BodyProfile {
    pub fn stride_for(&self, action: crate::ActionKind) -> f32 {
        use crate::ActionKind::*;
        let distance = match (self.species, action) {
            (PetSpecies::Cat, Walk) => 84.0,
            (PetSpecies::Cat, Run) => 132.0,
            (PetSpecies::Cat, Stalk) => 52.0,
            (PetSpecies::Dog, Walk) => 62.0,
            (PetSpecies::Dog, Run) => 110.0,
            (PetSpecies::Rabbit, Walk) => 75.0,
            (PetSpecies::Rabbit, Run) => 120.0,
            (PetSpecies::Rabbit, Stalk) => 48.0,
            (PetSpecies::Fox, Walk) => 78.0,
            (PetSpecies::Fox, Run) => 126.0,
            (PetSpecies::Fox, Stalk) => 50.0,
            (PetSpecies::Bear, Walk) => 66.0,
            (PetSpecies::Bear, Run) => 104.0,
            (PetSpecies::Bear, Stalk) => 46.0,
            (PetSpecies::Hamster, Walk) => 54.0,
            (PetSpecies::Hamster, Run) => 92.0,
            (PetSpecies::Hamster, Stalk) => 42.0,
            _ => REFERENCE_STRIDE_PX,
        };
        self.stride_px * (distance / REFERENCE_STRIDE_PX)
    }
}

impl PetSpecies {
    pub fn body_profile(self, size_px: f32) -> BodyProfile {
        let (max_stretch, sag, ungrabbable): (f32, f32, &'static [GrabZone]) = match self {
            Self::Cat => (1.6, 0.85, &[GrabZone::Tail]),
            Self::Dog => (1.1, 0.25, &[GrabZone::Tail, GrabZone::Scruff]),
            Self::Rabbit => (1.2, 0.55, &[GrabZone::Tail, GrabZone::Scruff]),
            Self::Fox => (1.38, 0.58, &[GrabZone::Tail]),
            Self::Bear => (1.15, 0.42, &[GrabZone::Tail, GrabZone::Scruff]),
            Self::Hamster => (1.24, 0.62, &[GrabZone::Tail, GrabZone::Scruff]),
        };
        BodyProfile {
            species: self,
            max_stretch,
            sag,
            ungrabbable,
            stride_px: REFERENCE_STRIDE_PX * size_px / REFERENCE_SIZE_PX,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PetConfig {
    pub species: PetSpecies,
    pub activity_range: ActivityRange,
    pub liveliness: Liveliness,
    pub size_px: f32,
    pub pinned_display_id: Option<String>,
    pub sound_enabled: bool,
    pub reduced_motion: bool,
    pub on_battery: bool,
    pub power_saver: bool,
    pub modifier_override_enabled: bool,
    pub direct_grab: bool,
    pub excluded_apps: Vec<String>,
    pub convention: PlatformConvention,
}

impl Default for PetConfig {
    fn default() -> Self {
        Self {
            species: PetSpecies::default(),
            activity_range: ActivityRange::default(),
            liveliness: Liveliness::default(),
            size_px: REFERENCE_SIZE_PX,
            pinned_display_id: None,
            sound_enabled: false,
            reduced_motion: false,
            on_battery: false,
            power_saver: false,
            modifier_override_enabled: true,
            direct_grab: false,
            excluded_apps: Vec::new(),
            convention: PlatformConvention::MacOs,
        }
    }
}

impl PetConfig {
    pub fn effective_liveliness(&self) -> Liveliness {
        if self.reduced_motion {
            Liveliness::Quiet
        } else {
            self.liveliness
        }
    }

    pub fn is_power_saving(&self) -> bool {
        self.on_battery || self.power_saver
    }

    pub fn autonomous_budget_ratio(&self) -> f64 {
        let power = if self.is_power_saving() { 0.5 } else { 1.0 };
        let share = f64::from(self.effective_liveliness().budget_share());
        AUTONOMOUS_SHARE * share * power
    }
}
