use pet_core::{DisplayInfo, PlatformConvention, Rect, StepOutput, WindowSnapshot};
use pet_render::PetVisualFrame;

use crate::backend::{
    CursorSample, HotkeyRegistrationResult, PlatformBackend, PlatformEnvironment, PlatformEvent,
};

#[derive(Debug)]
pub struct MockBackend {
    pub convention: PlatformConvention,
    pub displays: Vec<DisplayInfo>,
    pub windows: Vec<WindowSnapshot>,
    pub desktop_icons: Vec<Rect>,
    pub desktop_icon_queries: u32,
    pub cursor: CursorSample,
    pub events: Vec<PlatformEvent>,
    pub hotkey_result: HotkeyRegistrationResult,
    pub pets: Vec<StepOutput>,
    pub last_output: Option<StepOutput>,
    pub last_frame: Option<PetVisualFrame>,
    pub capture_exclusion: Option<bool>,
    pub hint: Option<crate::guide::Hint>,
    pub form: Option<crate::settings::SettingsForm>,
    pub invalidations: u32,
    pub settings_opened: u32,
    pub environment: PlatformEnvironment,
    pub watched: Option<u64>,
    pub last_toy: Option<pet_core::ToyState>,
    pub sprite_pack: Option<std::sync::Arc<pet_render::SpritePack>>,
    pub picked_folder: Option<String>,
    pub played_sounds: Vec<pet_core::SoundCue>,
    pub launch_at_login: crate::launch_login::LaunchAtLoginState,
    pub launch_at_login_error: Option<String>,
}

impl MockBackend {
    pub fn new(convention: PlatformConvention) -> Self {
        Self {
            convention,
            displays: Vec::new(),
            windows: Vec::new(),
            desktop_icons: Vec::new(),
            desktop_icon_queries: 0,
            cursor: CursorSample::default(),
            events: Vec::new(),
            hotkey_result: HotkeyRegistrationResult::default(),
            pets: vec![],
            last_output: None,
            last_frame: None,
            capture_exclusion: None,
            hint: None,
            form: None,
            invalidations: 0,
            settings_opened: 0,
            environment: PlatformEnvironment::default(),
            watched: None,
            last_toy: None,
            sprite_pack: None,
            picked_folder: None,
            played_sounds: Vec::new(),
            launch_at_login: crate::launch_login::LaunchAtLoginState::Disabled,
            launch_at_login_error: None,
        }
    }
}

impl PlatformBackend for MockBackend {
    fn platform(&self) -> PlatformConvention {
        self.convention
    }

    fn supports_capture_exclusion(&self) -> bool {
        self.convention == PlatformConvention::Windows
    }

    fn query_displays(&mut self) -> Vec<DisplayInfo> {
        self.displays.clone()
    }

    fn query_windows(&mut self) -> Vec<WindowSnapshot> {
        self.windows.clone()
    }

    fn query_desktop_icons(&mut self) -> Vec<Rect> {
        self.desktop_icon_queries += 1;
        self.desktop_icons.clone()
    }

    fn query_single_window(&mut self, window_id: u64) -> Option<Rect> {
        self.windows
            .iter()
            .find(|window| window.id == window_id)
            .map(|window| window.bounds)
    }

    fn query_cursor_and_modifiers(&mut self) -> CursorSample {
        self.cursor
    }

    fn register_hotkeys(
        &mut self,
        _summon: Option<&str>,
        _hide: Option<&str>,
    ) -> HotkeyRegistrationResult {
        self.hotkey_result
    }

    fn apply_frame(&mut self, output: &StepOutput, frame: Option<&PetVisualFrame>) {
        self.last_output = Some(output.clone());
        self.last_frame = frame.cloned();
    }

    fn apply_slot(
        &mut self,
        slot: usize,
        focus: bool,
        output: &StepOutput,
        frame: Option<&PetVisualFrame>,
    ) {
        self.pets.truncate(slot);
        self.pets.push(output.clone());
        if focus {
            self.apply_frame(output, frame);
        }
    }
    fn set_capture_exclusion(&mut self, enabled: bool) {
        self.capture_exclusion = Some(enabled);
    }

    fn open_settings_window(&mut self) {
        self.settings_opened += 1;
    }

    fn settings_active(&self) -> bool {
        self.settings_opened > 0
    }

    fn sync_settings(&mut self, form: crate::settings::SettingsForm) {
        self.form = Some(form);
    }

    fn drain_platform_events(&mut self) -> Vec<PlatformEvent> {
        std::mem::take(&mut self.events)
    }

    fn query_environment(&mut self) -> PlatformEnvironment {
        self.environment
    }

    fn show_hint(&mut self, hint: Option<crate::guide::Hint>) {
        self.hint = hint;
    }

    fn invalidate_surface(&mut self) {
        self.invalidations += 1;
    }

    fn watch_window(&mut self, window_id: Option<u64>) {
        self.watched = window_id;
    }

    fn apply_toy(&mut self, toy: Option<&pet_core::ToyState>) {
        self.last_toy = toy.copied();
    }

    fn set_sprite_pack(&mut self, pack: Option<std::sync::Arc<pet_render::SpritePack>>) {
        self.sprite_pack = pack;
    }

    fn pick_sprite_pack_folder(&mut self) -> Option<String> {
        self.picked_folder.take()
    }

    fn play_sound(&mut self, cue: pet_core::SoundCue) {
        self.played_sounds.push(cue);
    }

    fn query_launch_at_login(&self) -> crate::launch_login::LaunchAtLoginState {
        self.launch_at_login
    }

    fn set_launch_at_login(&mut self, enabled: bool) -> Result<bool, String> {
        if let Some(error) = &self.launch_at_login_error {
            return Err(error.clone());
        }
        self.launch_at_login = if enabled {
            crate::launch_login::LaunchAtLoginState::Enabled
        } else {
            crate::launch_login::LaunchAtLoginState::Disabled
        };
        Ok(enabled)
    }
}
