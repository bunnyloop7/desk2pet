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
}

impl MockBackend {
    pub fn new(convention: PlatformConvention) -> Self {
        Self {
            convention,
            displays: Vec::new(),
            windows: Vec::new(),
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
}
