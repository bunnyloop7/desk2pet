mod common;

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{mock, Rig, TempDir};
use pet_core::{
    logical_frames, DisplayInfo, PhysicalDisplay, PlatformConvention, Point, Rect, StepOutput,
    WindowSnapshot,
};
use pet_desktop::backend::{
    CursorSample, HotkeyRegistrationResult, MenuAction, PlatformBackend, PlatformEvent,
};
use pet_desktop::menu::{build_tray_menu, MenuItem};
use pet_desktop::mock::MockBackend;
use pet_desktop::native::{
    hit_rect, logical_to_physical, menu_refresh_in, picture_rect, premultiply, raster_side, smoke,
    wait_timeout, NativeShell, RenderGate, GROUND_OFFSET,
};
use pet_desktop::shortcut::{parse_shortcut, Key, Modifiers, Shortcut};
use pet_desktop::store::{AppSettings, Locale};
use pet_render::PetVisualFrame;

#[test]
fn shortcuts_map_to_the_key_codes_of_both_systems() {
    let summon = parse_shortcut("Ctrl+Option+P").unwrap();
    assert_eq!(
        summon,
        Shortcut {
            modifiers: Modifiers {
                ctrl: true,
                alt: true,
                ..Modifiers::default()
            },
            key: Key::Letter(b'P'),
        }
    );
    assert_eq!(
        (summon.mac_key_code(), summon.carbon_modifiers()),
        (35, 0x1800)
    );
    let hide = parse_shortcut("Ctrl+Alt+H").unwrap();
    assert_eq!(
        (hide.windows_key_code(), hide.windows_modifiers()),
        (0x48, 0x3)
    );
    let function = parse_shortcut(" control + shift + F12 ").unwrap();
    assert_eq!(function.key, Key::Function(12));
    assert_eq!(
        (function.mac_key_code(), function.windows_key_code()),
        (111, 0x7B)
    );
    let space = parse_shortcut("Cmd+Space").unwrap();
    assert_eq!(
        (space.carbon_modifiers(), space.windows_modifiers()),
        (0x100, 0x8)
    );
    let digit = parse_shortcut("Win+0").unwrap();
    assert_eq!((digit.mac_key_code(), digit.windows_key_code()), (29, 0x30));
}

#[test]
fn unusable_shortcuts_are_rejected() {
    for text in [
        "",
        "P",
        "Shift+P",
        "Ctrl+",
        "Ctrl",
        "Ctrl+Ctrl+P",
        "Ctrl+Control+P",
        "Ctrl+Hyper+P",
        "Ctrl+F13",
        "Ctrl+F01",
        "Ctrl+PP",
        "P+Ctrl",
    ] {
        assert_eq!(parse_shortcut(text), None, "{text:?}");
    }
}

#[test]
fn default_shortcuts_are_registrable_on_both_systems() {
    for platform in [PlatformConvention::MacOs, PlatformConvention::Windows] {
        let settings = AppSettings::for_platform(platform);
        for text in [settings.summon_shortcut, settings.hide_shortcut] {
            let text = text.unwrap();
            assert!(parse_shortcut(&text).is_some(), "{text}");
        }
    }
}

#[test]
fn overlay_rectangles_stand_on_the_pet_position() {
    let position = Point::new(500.0, 900.0);
    assert_eq!(
        hit_rect(position, 100.0),
        Rect::new(450.0, 800.0, 100.0, 100.0)
    );
    let picture = picture_rect(position, 100.0);
    assert!((picture.bottom() - 900.0 - 100.0 * GROUND_OFFSET).abs() < 0.001);
    assert_eq!((picture.x, picture.width), (450.0, 100.0));
    assert_eq!(raster_side(128.0, 1.5), 192);
    assert_eq!(raster_side(0.0, 2.0), 1);
}

#[test]
fn pixels_are_premultiplied_in_either_channel_order() {
    let pixel = [255, 128, 0, 128];
    assert_eq!(premultiply(&pixel, false), [128, 64, 0, 128]);
    assert_eq!(premultiply(&pixel, true), [0, 64, 128, 128]);
    let pixels = [1, 10, 30, 0, 1, 10, 30, 255, 1, 10, 30, 127, 99];
    assert_eq!(
        premultiply(&pixels, false),
        [0, 0, 0, 0, 1, 10, 30, 255, 0, 5, 15, 127]
    );
    assert_eq!(
        premultiply(&pixels, true),
        [0, 0, 0, 0, 30, 10, 1, 255, 15, 5, 0, 127]
    );
}

#[test]
fn logical_points_map_onto_mixed_scale_displays() {
    let physical = [
        PhysicalDisplay {
            frame: Rect::new(0.0, 0.0, 3000.0, 2000.0),
            scale_factor: 2.0,
            is_primary: true,
        },
        PhysicalDisplay {
            frame: Rect::new(3000.0, 0.0, 1920.0, 1080.0),
            scale_factor: 1.0,
            is_primary: false,
        },
    ];
    let logical = logical_frames(&physical);
    let map = |x, y| logical_to_physical(Point::new(x, y), &physical, &logical);
    assert_eq!(map(100.0, 50.0), Point::new(200.0, 100.0));
    assert_eq!(map(1600.0, 50.0), Point::new(3100.0, 50.0));
    assert_eq!(map(1500.0, 50.0), Point::new(3000.0, 50.0));
}

#[test]
fn the_loop_sleeps_until_the_earliest_deadline() {
    let millis = Duration::from_millis;
    assert_eq!(wait_timeout(1_000, None, 0, None, None), None);
    assert_eq!(
        wait_timeout(1_000, Some(1_500), 10, None, None),
        Some(millis(100))
    );
    assert_eq!(
        wait_timeout(1_000, Some(1_040), 10, Some(millis(70)), None),
        Some(millis(40))
    );
    assert_eq!(
        wait_timeout(1_000, None, 0, Some(millis(70)), Some(millis(20))),
        Some(millis(20))
    );
    assert_eq!(
        wait_timeout(1_000, Some(900), 0, None, None),
        Some(millis(1))
    );
}

#[test]
fn an_unchanged_picture_is_not_drawn_again() {
    let dir = TempDir::new("gate");
    let mut rig = Rig::start(&dir, mock(PlatformConvention::MacOs));
    rig.tick(16);
    let backend = rig.host.backend();
    let output = backend.last_output.as_ref().unwrap();
    let frame = backend.last_frame.as_ref().unwrap();
    let mut gate = RenderGate::default();
    assert!(gate.admit(output, frame, 256));
    assert!(!gate.admit(output, frame, 256));
    assert!(gate.admit(output, frame, 512));
    gate.reset();
    assert!(gate.admit(output, frame, 512));
}

#[test]
fn the_tray_countdown_is_refreshed_on_the_minute() {
    let settings = AppSettings::for_platform(PlatformConvention::MacOs);
    let tray = |remaining| {
        build_tray_menu(
            &settings,
            10_000,
            PlatformConvention::MacOs,
            remaining != 0,
            (remaining != 0).then_some(remaining),
        )
    };
    let millis = Duration::from_millis;
    assert_eq!(menu_refresh_in(&tray(0), 10_000), None);
    assert_eq!(
        menu_refresh_in(&tray(150_000), 10_000),
        Some(millis(30_000))
    );
    assert_eq!(
        menu_refresh_in(&tray(120_000), 10_000),
        Some(millis(60_000))
    );
    assert_eq!(menu_refresh_in(&tray(120_001), 10_000), Some(millis(1)));
}

type Synced = Arc<Mutex<Vec<(Vec<MenuItem>, Vec<MenuItem>)>>>;

struct MenuShell {
    inner: MockBackend,
    hide: bool,
    rendered: u64,
    hidden_checks: Arc<std::sync::atomic::AtomicUsize>,
    synced: Synced,
    wake: Sender<()>,
    woken: Receiver<()>,
}

impl PlatformBackend for MenuShell {
    fn platform(&self) -> PlatformConvention {
        self.inner.platform()
    }

    fn supports_capture_exclusion(&self) -> bool {
        false
    }

    fn query_displays(&mut self) -> Vec<DisplayInfo> {
        self.inner.query_displays()
    }

    fn query_windows(&mut self) -> Vec<WindowSnapshot> {
        Vec::new()
    }

    fn query_single_window(&mut self, _window_id: u64) -> Option<Rect> {
        None
    }

    fn query_cursor_and_modifiers(&mut self) -> CursorSample {
        self.inner.query_cursor_and_modifiers()
    }

    fn register_hotkeys(
        &mut self,
        _summon: Option<&str>,
        _hide: Option<&str>,
    ) -> HotkeyRegistrationResult {
        HotkeyRegistrationResult::default()
    }

    fn apply_frame(&mut self, output: &StepOutput, frame: Option<&PetVisualFrame>) {
        self.rendered += u64::from(frame.is_some());
        self.inner.apply_frame(output, frame);
    }

    fn set_capture_exclusion(&mut self, _enabled: bool) {}

    fn open_settings_window(&mut self) {
        self.inner.open_settings_window();
    }

    fn drain_platform_events(&mut self) -> Vec<PlatformEvent> {
        self.inner.drain_platform_events()
    }

    fn sync_menus(&mut self, tray: &[MenuItem], pet_context: &[MenuItem]) {
        let mut synced = self.synced.lock().unwrap();
        if synced.is_empty() {
            let action = if self.hide {
                MenuAction::TimedHide(pet_desktop::backend::HidePreset::UntilSummoned)
            } else {
                MenuAction::Locale(Locale::En)
            };
            self.inner.events.push(PlatformEvent::MenuAction(action));
        }
        synced.push((tray.to_vec(), pet_context.to_vec()));
    }
}

impl NativeShell for MenuShell {
    const NAME: &'static str = "test";

    fn waker(&self) -> Box<dyn Fn() + Send> {
        let wake = self.wake.clone();
        Box::new(move || {
            let _ = wake.send(());
        })
    }

    fn wait(&mut self, timeout: Option<Duration>) {
        let longest = Duration::from_secs(3);
        let _ = self
            .woken
            .recv_timeout(timeout.unwrap_or(longest).min(longest));
    }

    fn utc_offset_minutes(&self) -> i32 {
        0
    }

    fn cursor_poll_hz(&self) -> u16 {
        if self.inner.last_frame.is_some() {
            20
        } else {
            0
        }
    }

    fn next_check_in(&self) -> Option<Duration> {
        if self.inner.last_frame.is_none() {
            self.hidden_checks
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return Some(Duration::from_millis(10));
        }
        None
    }

    fn frames_rendered(&self) -> u64 {
        self.rendered
    }

    fn settings_requests(&self) -> u64 {
        u64::from(self.inner.settings_opened)
    }

    fn menu_entries(&self) -> u64 {
        self.synced
            .lock()
            .unwrap()
            .last()
            .map_or(0, |(tray, pet)| (tray.len() + pet.len()) as u64)
    }
}

#[test]
fn the_loop_syncs_native_menus_only_when_they_change() {
    let synced = Synced::default();
    let shared = Arc::clone(&synced);
    let report = smoke(
        move || {
            let (wake, woken) = channel();
            Ok(MenuShell {
                inner: mock(PlatformConvention::MacOs),
                hide: false,
                rendered: 0,
                hidden_checks: Arc::default(),
                synced: shared,
                wake,
                woken,
            })
        },
        Duration::from_millis(600),
    )
    .unwrap();
    assert!(report.wakes > 2, "{}", report.wakes);
    let synced = synced.lock().unwrap();
    assert_eq!(synced.len(), 2);
    assert_eq!(synced[0].1[0].label, "이리 와");
    assert_eq!(synced[1].1[0].label, "Come here");
    assert_ne!(synced[0].0, synced[1].0);
}

#[test]
fn a_user_hide_suspends_native_polling_until_an_event_arrives() {
    let checks = Arc::<std::sync::atomic::AtomicUsize>::default();
    let counter = Arc::clone(&checks);
    let report = smoke(
        move || {
            let (wake, woken) = channel();
            Ok(MenuShell {
                inner: mock(PlatformConvention::Windows),
                hide: true,
                rendered: 0,
                hidden_checks: counter,
                synced: Synced::default(),
                wake,
                woken,
            })
        },
        Duration::from_millis(600),
    )
    .unwrap();
    assert!(report.wakes >= 3);
    assert_eq!(checks.load(std::sync::atomic::Ordering::Relaxed), 0);
}
