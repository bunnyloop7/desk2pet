use pet_core::{
    ActivityRange, DisplayInfo, FullscreenSignal, InputEvent, Liveliness, PlatformConvention,
    Point, Rect, StepOutput, TrackedWindowEvent, WindowSnapshot,
};
use pet_render::PetVisualFrame;

use crate::menu::MenuItem;
use crate::store::Locale;

pub fn host_convention() -> PlatformConvention {
    if cfg!(target_os = "windows") {
        PlatformConvention::Windows
    } else {
        PlatformConvention::MacOs
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CursorSample {
    pub pos: Point,
    pub primary_down: bool,
    pub shift_down: bool,
    pub last_system_input_ms: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlatformEnvironment {
    pub on_battery: bool,
    pub power_saver: bool,
    pub reduced_motion: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HotkeyRegistrationResult {
    pub summon_conflict: bool,
    pub hide_conflict: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HotkeyId {
    Summon,
    Hide,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HidePreset {
    Minutes30,
    Hour1,
    Hours2,
    UntilSummoned,
}

impl HidePreset {
    pub fn duration_ms(self) -> Option<u64> {
        match self {
            Self::Minutes30 => Some(1_800_000),
            Self::Hour1 => Some(3_600_000),
            Self::Hours2 => Some(7_200_000),
            Self::UntilSummoned => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuAction {
    SummonPet,
    ComeHere,
    Sit,
    Sleep,
    TimedHide(HidePreset),
    SetLook(pet_render::PetLook),
    ChooseSpritePack,
    LoadSpritePack(String),
    ClearSpritePack,
    AddFriend(pet_render::PetLook),
    RemoveFriend,
    RemoveFriendAt(usize),
    Together(pet_core::Together),
    TossToy,
    StartFocus(u64),
    CancelFocus,
    SetActivityRange(ActivityRange),
    SetLiveliness(Liveliness),
    PinDisplay(Option<String>),
    SetSize(u32),
    ToggleSound,
    ToggleCaptureExclusion,
    Locale(Locale),
    ExcludeApp(String),
    AllowApp(String),
    SetClickThrough(bool),
    SetDirectGrab(bool),
    SetHighRefresh(bool),
    SetModifier(bool),
    SetReducedMotion(bool),
    SetLaunchAtLogin(bool),
    OpenSettings,
    SkipGuide,
    ReplayGuide,
    Quit,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PlatformEvent {
    Hotkey(HotkeyId),
    MenuAction(MenuAction),
    SizePreview(u32),
    Window(TrackedWindowEvent),
    ActiveWindow(Option<Rect>),
    Fullscreen(FullscreenSignal),
    DisplaysChanged,
    SleepResumed,
    Pointer(InputEvent),
    PointerDown(Point),
    PointerMove(Point),
    PointerUp(Point),
    InputLost,
    QuitRequested,
}

pub trait PlatformBackend {
    fn platform(&self) -> PlatformConvention;
    fn supports_capture_exclusion(&self) -> bool;
    fn query_displays(&mut self) -> Vec<DisplayInfo>;
    fn query_windows(&mut self) -> Vec<WindowSnapshot>;
    fn query_desktop_icons(&mut self) -> Vec<Rect> {
        Vec::new()
    }
    fn query_single_window(&mut self, window_id: u64) -> Option<Rect>;
    fn query_cursor_and_modifiers(&mut self) -> CursorSample;
    fn register_hotkeys(
        &mut self,
        summon: Option<&str>,
        hide: Option<&str>,
    ) -> HotkeyRegistrationResult;
    fn apply_frame(&mut self, output: &StepOutput, frame: Option<&PetVisualFrame>);
    fn resize_group(&mut self, _count: usize) -> bool {
        true
    }
    fn apply_slot(
        &mut self,
        _slot: usize,
        focus: bool,
        output: &StepOutput,
        frame: Option<&PetVisualFrame>,
    ) {
        if focus {
            self.apply_frame(output, frame);
        }
    }
    fn set_capture_exclusion(&mut self, enabled: bool);
    fn open_settings_window(&mut self);
    fn settings_active(&self) -> bool {
        false
    }
    fn sync_settings(&mut self, _form: crate::settings::SettingsForm) {}
    fn drain_platform_events(&mut self) -> Vec<PlatformEvent>;
    fn query_environment(&mut self) -> PlatformEnvironment {
        PlatformEnvironment::default()
    }
    fn show_hint(&mut self, _hint: Option<crate::guide::Hint>) {}
    fn invalidate_surface(&mut self) {}
    fn watch_window(&mut self, _window_id: Option<u64>) {}
    fn sync_menus(&mut self, _tray: &[MenuItem], _pet_context: &[MenuItem]) {}
    fn apply_toy(&mut self, _toy: Option<&pet_core::ToyState>) {}
    fn set_sprite_pack(&mut self, _pack: Option<std::sync::Arc<pet_render::SpritePack>>) {}
    fn pick_sprite_pack_folder(&mut self) -> Option<String> {
        None
    }
    fn play_sound(&mut self, _cue: pet_core::SoundCue) {}
    fn query_launch_at_login(&self) -> crate::launch_login::LaunchAtLoginState {
        crate::launch_login::LaunchAtLoginState::Disabled
    }
    fn set_launch_at_login(&mut self, enabled: bool) -> Result<bool, String> {
        Ok(enabled)
    }
}
