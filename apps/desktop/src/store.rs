use std::fs;
use std::io;

use pet_core::{PetConfig, PlatformConvention};
use pet_render::PetLook;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::backend::host_convention;
use crate::fsio;
use crate::paths::AppPaths;

pub const SCHEMA_VERSION: u32 = 1;
pub const HIDE_UNTIL_SUMMONED: u64 = u64::MAX;
pub const DEFAULT_PET_SIZE: u32 = 160;
pub const MIN_SLIDER_SIZE: u32 = 64;
pub const MAX_SLIDER_SIZE: u32 = 320;
pub const MIN_SIZE_PX: f32 = 16.0;
pub const MAX_SIZE_PX: f32 = 2048.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Locale {
    #[default]
    Ko,
    En,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AppSettings {
    pub schema_version: u32,
    pub locale: Locale,
    pub pet: PetConfig,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<PetLook>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub friends: Vec<PetLook>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sprite_pack_dir: Option<String>,
    pub pet_seed: u64,
    pub timed_hide_until_unix_ms: Option<u64>,
    pub launch_at_login: bool,
    pub exclude_from_capture: bool,
    pub uncapped_high_refresh: bool,
    pub summon_shortcut: Option<String>,
    pub hide_shortcut: Option<String>,
    pub onboarding_completed: bool,
    pub notify_crash_stopped: bool,
}

impl AppSettings {
    pub fn for_platform(platform: PlatformConvention) -> Self {
        let chord = match platform {
            PlatformConvention::MacOs => "Ctrl+Option",
            PlatformConvention::Windows => "Ctrl+Alt",
        };
        Self {
            schema_version: SCHEMA_VERSION,
            locale: Locale::default(),
            pet: PetConfig {
                convention: platform,
                size_px: DEFAULT_PET_SIZE as f32,
                ..PetConfig::default()
            },
            look: None,
            friends: Vec::new(),
            sprite_pack_dir: None,
            pet_seed: 0,
            timed_hide_until_unix_ms: None,
            launch_at_login: false,
            exclude_from_capture: false,
            uncapped_high_refresh: false,
            summon_shortcut: Some(format!("{chord}+P")),
            hide_shortcut: Some(format!("{chord}+H")),
            onboarding_completed: false,
            notify_crash_stopped: false,
        }
    }
}

impl Default for AppSettings {
    fn default() -> Self {
        Self::for_platform(host_convention())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadOrigin {
    Primary,
    BackupFallback,
    DefaultFallback,
}

fn parse(bytes: &[u8], platform: PlatformConvention) -> Option<AppSettings> {
    let Value::Object(mut stored) = serde_json::from_slice(bytes).ok()? else {
        return None;
    };
    if stored.get("schema_version")?.as_u64()? != u64::from(SCHEMA_VERSION) {
        return None;
    }
    // An unknown cosmetic preset must not discard the user's other preferences.
    let look = stored
        .remove("look")
        .and_then(|v| serde_json::from_value::<PetLook>(v).ok());
    let friends: Vec<PetLook> = stored
        .remove("friends")
        .and_then(|v| v.as_array().cloned())
        .map(|items| {
            items
                .into_iter()
                .filter_map(|v| serde_json::from_value::<PetLook>(v).ok())
                .take(pet_core::MAX_PETS.saturating_sub(1))
                .collect()
        })
        .unwrap_or_default();
    let mut merged = serde_json::to_value(AppSettings::for_platform(platform)).ok()?;
    merged.as_object_mut()?.extend(stored);
    let mut settings: AppSettings = serde_json::from_value(merged).ok()?;
    settings.pet.convention = platform;
    settings.look = look.filter(|v| v.species() == settings.pet.species);
    settings.friends = friends;
    (MIN_SIZE_PX..=MAX_SIZE_PX)
        .contains(&settings.pet.size_px)
        .then_some(settings)
}

#[derive(Clone, Debug)]
pub struct SettingsStore {
    paths: AppPaths,
    platform: PlatformConvention,
}

impl SettingsStore {
    pub fn new(paths: AppPaths, platform: PlatformConvention) -> Self {
        Self { paths, platform }
    }

    pub fn load(&self) -> (AppSettings, LoadOrigin) {
        let read = |path| {
            fs::read(path)
                .ok()
                .and_then(|bytes| parse(&bytes, self.platform))
        };
        if let Some(settings) = read(self.paths.settings()) {
            (settings, LoadOrigin::Primary)
        } else if let Some(settings) = read(self.paths.settings_backup()) {
            (settings, LoadOrigin::BackupFallback)
        } else {
            (
                AppSettings::for_platform(self.platform),
                LoadOrigin::DefaultFallback,
            )
        }
    }

    pub fn save(&self, settings: &AppSettings) -> io::Result<()> {
        fs::create_dir_all(self.paths.dir())?;
        let temp = self.paths.settings_temp();
        fsio::write_synced(&temp, &serde_json::to_vec_pretty(settings)?)?;
        let primary = self.paths.settings();
        if let Ok(previous) = fs::read(&primary) {
            if parse(&previous, self.platform).is_some() {
                fsio::write_synced(&self.paths.settings_backup(), &previous)?;
            }
        }
        fsio::replace(&temp, &primary)
    }
}
