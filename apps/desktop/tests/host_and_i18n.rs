mod common;

use std::collections::BTreeSet;
use std::fs;

use common::{mock, seed_settings, window, Rig, TempDir, MINUTE_MS, UNIX_BASE_MS};
use pet_core::{
    ActivityRange, FullscreenSignal, InputEvent, Liveliness, PlatformConvention, Point, Rect,
};
use pet_desktop::backend::{HidePreset, HotkeyId, MenuAction, PlatformEnvironment, PlatformEvent};
use pet_desktop::host::{DesktopHost, HostClock, NoticeKind, Startup};
use pet_desktop::i18n::{catalog, text, Message};
use pet_desktop::instance::{AcquireResult, InstanceGuard};
use pet_desktop::menu::{build_pet_context_menu, build_tray_menu, MenuItem};
use pet_desktop::store::{AppSettings, Locale, SettingsStore};

const MAC: PlatformConvention = PlatformConvention::MacOs;
const WINDOWS: PlatformConvention = PlatformConvention::Windows;

fn flatten(items: &[MenuItem]) -> Vec<&MenuItem> {
    items
        .iter()
        .flat_map(|item| std::iter::once(item).chain(flatten(&item.children)))
        .collect()
}

fn actions(items: &[MenuItem]) -> Vec<MenuAction> {
    flatten(items)
        .iter()
        .filter_map(|item| item.action.clone())
        .collect()
}

fn saved(dir: &TempDir) -> AppSettings {
    SettingsStore::new(dir.paths(), MAC).load().0
}

#[test]
fn both_languages_have_every_message() {
    let ko = catalog(Locale::Ko);
    let en = catalog(Locale::En);
    let keys = |list: &[(&str, &str)]| list.iter().map(|m| m.0.to_string()).collect::<Vec<_>>();
    assert_eq!(keys(&ko), keys(&en));
    assert_eq!(
        keys(&ko).into_iter().collect::<BTreeSet<_>>().len(),
        Message::ALL.len()
    );
    for (key, value) in ko.iter().chain(&en) {
        assert!(!value.trim().is_empty(), "{key}");
        assert!(!value.contains("TODO"), "{key}");
    }
    for &message in Message::ALL {
        let korean = text(Locale::Ko, message);
        let english = text(Locale::En, message);
        assert_eq!(
            korean.matches('{').count(),
            english.matches('{').count(),
            "{message:?}"
        );
        assert!(
            !english.chars().any(|c| ('가'..='힣').contains(&c))
                || message == Message::LanguageKorean,
            "{message:?}"
        );
    }
}

#[test]
fn tray_menu_offers_capture_exclusion_only_on_windows() {
    let settings = AppSettings::for_platform(MAC);
    let mac = actions(&build_tray_menu(&settings, 0, MAC, false, None));
    assert!(!mac.contains(&MenuAction::ToggleCaptureExclusion));
    let windows = actions(&build_tray_menu(&settings, 0, WINDOWS, false, None));
    assert!(windows.contains(&MenuAction::ToggleCaptureExclusion));
    for expected in [
        MenuAction::SummonPet,
        MenuAction::Sleep,
        MenuAction::TimedHide(HidePreset::Minutes30),
        MenuAction::TimedHide(HidePreset::Hour1),
        MenuAction::TimedHide(HidePreset::Hours2),
        MenuAction::TimedHide(HidePreset::UntilSummoned),
        MenuAction::SetActivityRange(ActivityRange::Free),
        MenuAction::SetLiveliness(Liveliness::Active),
        MenuAction::PinDisplay(None),
        MenuAction::SetSize(320),
        MenuAction::ToggleSound,
        MenuAction::OpenSettings,
        MenuAction::Quit,
    ] {
        assert!(mac.contains(&expected), "{expected:?}");
    }
}

#[test]
fn timed_hide_shows_when_the_pet_returns() {
    let mut settings = AppSettings::for_platform(MAC);
    settings.timed_hide_until_unix_ms = Some(10_000 + 65 * MINUTE_MS);
    let menu = build_tray_menu(&settings, 10_000, MAC, true, Some(65 * MINUTE_MS));
    assert_eq!(menu[0].return_at_unix_ms, Some(10_000 + 65 * MINUTE_MS));
    assert!(menu[0].label.contains("1시간 5분"), "{}", menu[0].label);
    assert!(!menu[0].enabled);
    settings.locale = Locale::En;
    let menu = build_tray_menu(&settings, 10_000, MAC, true, Some(29 * MINUTE_MS + 1));
    assert!(menu[0].label.contains("30 min"), "{}", menu[0].label);
    settings.timed_hide_until_unix_ms = Some(u64::MAX);
    let menu = build_tray_menu(&settings, 10_000, MAC, true, None);
    assert_eq!(
        menu[0].label,
        text(Locale::En, Message::HiddenUntilSummoned)
    );
    assert_eq!(menu[0].return_at_unix_ms, None);
}

#[test]
fn context_menu_excludes_an_app_only_while_perched() {
    let settings = AppSettings::for_platform(MAC);
    let floor = actions(&build_pet_context_menu(&settings, None));
    assert!(!floor.iter().any(|a| matches!(a, MenuAction::ExcludeApp(_))));
    for expected in [
        MenuAction::ComeHere,
        MenuAction::Sit,
        MenuAction::Sleep,
        MenuAction::OpenSettings,
    ] {
        assert!(floor.contains(&expected));
    }
    let perched = build_pet_context_menu(&settings, Some("Editor"));
    assert!(actions(&perched).contains(&MenuAction::ExcludeApp("Editor".to_string())));
    assert!(flatten(&perched)
        .iter()
        .any(|item| item.label == "이 앱에는 앉지 마"));
}

#[test]
fn a_new_install_gets_a_persisted_seed_and_draws_the_pet() {
    let dir = TempDir::new("fresh");
    let mut rig = Rig::start_at(&dir, mock(MAC), None, UNIX_BASE_MS);
    let tick = rig.tick(16);
    assert!(tick.visible && !tick.quit);
    assert_ne!(saved(&dir).pet_seed, 0);
    assert!(rig.host.backend().last_frame.is_some());
    assert!(rig.host.onboarding_pending());
    assert_eq!(rig.host.backend().capture_exclusion, None);
    assert_eq!(rig.host.backend().settings_opened, 0);
}

#[test]
fn timed_hide_survives_a_crash_and_expires_on_time() {
    let dir = TempDir::new("hide");
    let mut rig = Rig::start(&dir, mock(MAC));
    rig.tick(16);
    let tick = rig.menu(MenuAction::TimedHide(HidePreset::Minutes30));
    assert!(!tick.visible);
    let until = rig.unix_ms + 30 * MINUTE_MS;
    assert_eq!(saved(&dir).timed_hide_until_unix_ms, Some(until));
    assert_eq!(tick.next_wake_ms, Some(rig.mono_ms + 30 * MINUTE_MS));
    assert!(rig.host.backend().last_frame.is_none());
    drop(rig);

    let mut rig = Rig::start_at(&dir, mock(MAC), None, UNIX_BASE_MS + 10 * MINUTE_MS);
    let tick = rig.tick(16);
    assert!(!tick.visible);
    assert_eq!(tick.next_wake_ms, Some(rig.mono_ms + (until - rig.unix_ms)));
    let status = &rig.host.tray_menu(rig.clock())[0];
    assert!(status.label.contains("17:30"), "{}", status.label);

    let tick = rig.tick(21 * MINUTE_MS);
    assert!(tick.visible);
    assert_eq!(saved(&dir).timed_hide_until_unix_ms, None);
}

#[test]
fn an_expired_hide_is_cleared_on_startup() {
    let dir = TempDir::new("expired");
    let mut rig = Rig::start(&dir, mock(MAC));
    rig.tick(16);
    rig.menu(MenuAction::TimedHide(HidePreset::Hour1));
    drop(rig);
    let mut rig = Rig::start_at(&dir, mock(MAC), None, UNIX_BASE_MS + 90 * MINUTE_MS);
    assert_eq!(saved(&dir).timed_hide_until_unix_ms, None);
    assert!(rig.tick(16).visible);
}

#[test]
fn a_hide_expiring_during_fullscreen_waits_for_fullscreen_to_end() {
    let dir = TempDir::new("fullscreen");
    let mut rig = Rig::start(&dir, mock(MAC));
    rig.tick(16);
    rig.menu(MenuAction::TimedHide(HidePreset::Minutes30));
    rig.send(PlatformEvent::Fullscreen(FullscreenSignal::Native(true)));
    let tick = rig.tick(31 * MINUTE_MS);
    assert!(!tick.visible);
    assert_eq!(saved(&dir).timed_hide_until_unix_ms, None);
    assert!(!rig.tick(16).visible);
    let tick = rig.send(PlatformEvent::Fullscreen(FullscreenSignal::Native(false)));
    assert!(tick.visible);
}

#[test]
fn hide_until_summoned_persists_and_the_hotkey_brings_the_pet_back() {
    let dir = TempDir::new("untilsummoned");
    let mut rig = Rig::start(&dir, mock(MAC));
    rig.tick(16);
    let tick = rig.send(PlatformEvent::Hotkey(HotkeyId::Hide));
    assert!(!tick.visible);
    assert_eq!(tick.next_wake_ms, None);
    drop(rig);
    let mut rig = Rig::start_at(&dir, mock(MAC), None, UNIX_BASE_MS + 600 * MINUTE_MS);
    assert!(!rig.tick(16).visible);
    let tick = rig.send(PlatformEvent::Hotkey(HotkeyId::Summon));
    assert!(tick.visible);
    assert_eq!(saved(&dir).timed_hide_until_unix_ms, None);
}

#[test]
fn a_hotkey_conflict_clears_only_that_key_and_explains_it() {
    let dir = TempDir::new("hotkey");
    let mut backend = mock(MAC);
    backend.hotkey_result.summon_conflict = true;
    let rig = Rig::start(&dir, backend);
    assert_eq!(rig.host.shortcuts(), (None, Some("Ctrl+Option+H")));
    let notices = rig.host.notices();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].kind, NoticeKind::SummonShortcutConflict);
    assert!(notices[0].text.contains("Ctrl+Option+P"));
    assert!(!notices[0].text.contains('{'));
    assert_eq!(
        saved(&dir).summon_shortcut.as_deref(),
        Some("Ctrl+Option+P")
    );
}

#[test]
fn launching_again_summons_the_pet_and_opens_settings() {
    let dir = TempDir::new("relaunch");
    seed_settings(&dir, MAC);
    let AcquireResult::Primary(server) = InstanceGuard::acquire(&dir.0).unwrap() else {
        panic!("expected to become primary");
    };
    let mut rig = Rig::start_at(&dir, mock(MAC), Some(server), UNIX_BASE_MS);
    rig.tick(16);
    rig.menu(MenuAction::TimedHide(HidePreset::UntilSummoned));
    assert!(matches!(
        InstanceGuard::acquire(&dir.0).unwrap(),
        AcquireResult::SignaledExisting
    ));
    let tick = rig.tick(16);
    assert!(tick.visible);
    assert_eq!(rig.host.backend().settings_opened, 1);
    assert_eq!(saved(&dir).timed_hide_until_unix_ms, None);
}

fn perch(rig: &mut Rig) {
    rig.host.backend_mut().windows =
        vec![window(42, "Editor", Rect::new(400.0, 600.0, 700.0, 300.0))];
    rig.tick(16);
    let position = rig.host.backend().last_output.as_ref().unwrap().position;
    let grab = Point::new(position.x, position.y - 120.0);
    let backend = rig.host.backend_mut();
    backend.cursor.pos = grab;
    backend.cursor.shift_down = true;
    rig.tick(16);
    rig.host.backend_mut().cursor.primary_down = true;
    rig.send(PlatformEvent::Pointer(InputEvent::PrimaryDown));
    rig.host.backend_mut().cursor.pos = Point::new(grab.x, grab.y - 20.0);
    rig.tick(16);
    for step in 1..=20 {
        rig.host.backend_mut().cursor.pos = Point::new(grab.x, grab.y - 20.0 - 24.0 * step as f32);
        rig.tick(50);
    }
    rig.run(1_000);
    let backend = rig.host.backend_mut();
    backend.cursor.primary_down = false;
    backend.cursor.shift_down = false;
    rig.send(PlatformEvent::Pointer(InputEvent::PrimaryUp));
    rig.host.backend_mut().cursor.pos = Point::new(20.0, 60.0);
    rig.run(1_500);
}

#[test]
fn a_perched_window_is_followed_and_released_when_closed() {
    let dir = TempDir::new("watch");
    let mut rig = Rig::start(&dir, mock(MAC));
    perch(&mut rig);
    assert_eq!(rig.host.perched_app(), Some("Editor"));
    assert_eq!(rig.host.backend().watched, Some(42));
    assert!(
        actions(&rig.host.context_menu()).contains(&MenuAction::ExcludeApp("Editor".to_string()))
    );
    let before = rig.host.backend().last_output.as_ref().unwrap().position;
    assert_eq!(before.y, 600.0);

    rig.host.backend_mut().windows[0].bounds.y = 640.0;
    rig.tick(500);
    let after = rig.host.backend().last_output.as_ref().unwrap().position;
    assert_eq!(after.y, 640.0);

    rig.host.backend_mut().windows.clear();
    rig.run(1_000);
    assert_eq!(rig.host.perched_app(), None);
    assert_eq!(rig.host.backend().watched, None);
}

#[test]
fn excluding_an_app_is_saved_at_once() {
    let dir = TempDir::new("exclude");
    let mut rig = Rig::start(&dir, mock(MAC));
    perch(&mut rig);
    rig.menu(MenuAction::ExcludeApp("Editor".to_string()));
    assert_eq!(saved(&dir).pet.excluded_apps, vec!["Editor".to_string()]);
    assert_eq!(rig.host.perched_app(), None);
    rig.menu(MenuAction::ExcludeApp("editor".to_string()));
    assert_eq!(saved(&dir).pet.excluded_apps, vec!["Editor".to_string()]);
}

#[test]
fn a_covering_window_is_polled_until_it_goes_away() {
    let dir = TempDir::new("poll");
    let mut rig = Rig::start(&dir, mock(MAC));
    rig.tick(16);
    let cover = window(7, "Player", Rect::new(0.0, 0.0, 1500.0, 1000.0));
    rig.host.backend_mut().windows = vec![cover.clone()];
    let tick = rig.send(PlatformEvent::Fullscreen(FullscreenSignal::Borderless {
        windows: vec![cover],
        menu_bar_visible: true,
    }));
    assert!(!tick.visible);
    assert_eq!(tick.next_wake_ms, Some(rig.mono_ms + 1_000));
    assert!(!rig.tick(1_000).visible);
    rig.host.backend_mut().windows.clear();
    assert!(rig.tick(1_000).visible);
}

#[test]
fn typing_is_inferred_from_system_input_without_mouse_change() {
    let dir = TempDir::new("typing");
    let mut rig = Rig::start(&dir, mock(MAC));
    rig.tick(16);
    let position = rig.host.backend().last_output.as_ref().unwrap().position;
    rig.host.backend_mut().cursor.pos = Point::new(position.x, position.y - 120.0);
    rig.run(600);
    let enabled = |rig: &Rig| {
        rig.host
            .backend()
            .last_output
            .as_ref()
            .unwrap()
            .input_window_enabled
    };
    assert!(enabled(&rig));
    rig.host.backend_mut().cursor.last_system_input_ms = 5_000;
    rig.send(PlatformEvent::Pointer(InputEvent::SecondaryDown));
    assert!(enabled(&rig));
    rig.host.backend_mut().cursor.last_system_input_ms = 100;
    rig.tick(16);
    rig.host.backend_mut().cursor.last_system_input_ms = 900;
    rig.tick(16);
    assert!(!enabled(&rig));
}

#[test]
fn idle_wake_times_come_straight_from_the_engine() {
    let dir = TempDir::new("idle");
    let mut rig = Rig::start(&dir, mock(MAC));
    let mut longest = 0;
    let mut wake = rig.tick(16).next_wake_ms;
    while rig.mono_ms < 121_000 {
        let step = wake.map_or(16, |at| at - rig.mono_ms);
        let tick = rig.tick(step);
        let output = rig.host.backend().last_output.as_ref().unwrap();
        if rig.host.perched_app().is_none() {
            assert_eq!(tick.next_wake_ms, output.next_wake_ms);
        }
        wake = tick.next_wake_ms;
        longest = longest.max(wake.map_or(0, |at| at - rig.mono_ms));
    }
    assert!(longest >= 1_000, "{longest}");
}

#[test]
fn menu_choices_are_applied_and_saved() {
    let dir = TempDir::new("choices");
    let mut rig = Rig::start(&dir, mock(WINDOWS));
    assert_eq!(rig.host.backend().capture_exclusion, Some(false));
    rig.menu(MenuAction::ToggleCaptureExclusion);
    rig.menu(MenuAction::ToggleSound);
    rig.menu(MenuAction::SetActivityRange(ActivityRange::Free));
    rig.menu(MenuAction::SetLiveliness(Liveliness::Quiet));
    rig.menu(MenuAction::SetSize(0));
    assert_eq!(rig.host.settings().pet.size_px, 16.0);
    rig.menu(MenuAction::SetSize(320));
    rig.menu(MenuAction::PinDisplay(Some("main".to_string())));
    assert_eq!(rig.host.backend().capture_exclusion, Some(true));
    let stored = SettingsStore::new(dir.paths(), WINDOWS).load().0;
    assert!(stored.exclude_from_capture && stored.pet.sound_enabled);
    assert_eq!(stored.pet.activity_range, ActivityRange::Free);
    assert_eq!(stored.pet.liveliness, Liveliness::Quiet);
    assert_eq!(stored.pet.size_px, 320.0);
    assert_eq!(stored.pet.pinned_display_id.as_deref(), Some("main"));
    assert_eq!(
        rig.host.backend().last_frame.as_ref().unwrap().size_px,
        320.0
    );
    let menu = rig.host.tray_menu(rig.clock());
    assert!(actions(&menu).contains(&MenuAction::PinDisplay(Some("main".to_string()))));
}

#[test]
fn quitting_marks_a_clean_exit() {
    let dir = TempDir::new("quit");
    let mut rig = Rig::start(&dir, mock(MAC));
    assert!(rig.menu(MenuAction::Quit).quit);
    assert!(rig.send(PlatformEvent::QuitRequested).quit);
    rig.host.shutdown().unwrap();
    let crashes = fs::read_to_string(dir.paths().crashes()).unwrap();
    assert!(crashes.contains("\"clean_exit\":true"), "{crashes}");
}

#[test]
fn an_automatic_crash_loop_stops_and_the_next_manual_start_says_so() {
    let dir = TempDir::new("hostloop");
    let clock = |unix_ms| HostClock {
        mono_ms: 1_000,
        unix_ms,
        utc_offset_minutes: 0,
    };
    for attempt in 0..3 {
        let started = DesktopHost::start(
            dir.paths(),
            mock(MAC),
            None,
            true,
            clock(UNIX_BASE_MS + attempt),
        );
        let Startup::Running(host) = started else {
            panic!("attempt {attempt} should run");
        };
        assert!(!host.onboarding_pending());
        assert!(host.suppress_settings_window());
    }
    assert!(matches!(
        DesktopHost::start(dir.paths(), mock(MAC), None, true, clock(UNIX_BASE_MS + 3)),
        Startup::CrashLoopStopped
    ));
    let mut rig = Rig::start(&dir, mock(MAC));
    assert!(rig
        .host
        .notices()
        .iter()
        .any(|n| n.kind == NoticeKind::CrashLoopStopped));
    assert!(saved(&dir).notify_crash_stopped);
    rig.menu(MenuAction::OpenSettings);
    assert!(!saved(&dir).notify_crash_stopped);
    assert_eq!(rig.host.backend().settings_opened, 1);
}

#[test]
fn language_and_onboarding_choices_are_saved_at_once() {
    let dir = TempDir::new("locale");
    let mut backend = mock(MAC);
    backend.hotkey_result.summon_conflict = true;
    let mut rig = Rig::start(&dir, backend);
    let shortcut = saved(&dir).summon_shortcut.unwrap();
    let korean = rig.host.notices()[0].text.clone();
    assert!(rig.host.onboarding_pending());

    rig.host.set_locale(Locale::En);
    assert_eq!(saved(&dir).locale, Locale::En);
    assert_ne!(rig.host.notices()[0].text, korean);
    assert!(rig.host.notices()[0].text.contains(&shortcut));
    assert_eq!(saved(&dir).summon_shortcut.as_deref(), Some(&*shortcut));

    rig.host.set_onboarding_completed(true);
    assert!(saved(&dir).onboarding_completed);
    assert!(!rig.host.onboarding_pending());
    rig.host.set_onboarding_completed(false);
    assert!(!saved(&dir).onboarding_completed);
}

#[test]
fn battery_and_reduced_motion_reach_the_engine_without_being_saved() {
    let dir = TempDir::new("environment");
    let mut backend = mock(MAC);
    backend.environment.on_battery = true;
    let mut rig = Rig::start(&dir, backend);
    assert!(rig.host.engine_config().on_battery);
    assert!(!rig.host.engine_config().reduced_motion);

    for (on_battery, reduced_motion) in [(false, true), (true, true), (false, false)] {
        rig.host.backend_mut().environment = PlatformEnvironment {
            on_battery,
            reduced_motion,
        };
        rig.tick(16);
        assert_eq!(rig.host.engine_config().on_battery, on_battery);
        assert_eq!(rig.host.engine_config().reduced_motion, reduced_motion);
    }

    rig.host.backend_mut().environment = PlatformEnvironment {
        on_battery: true,
        reduced_motion: true,
    };
    rig.menu(MenuAction::SetLiveliness(Liveliness::Quiet));
    assert!(rig.host.engine_config().on_battery);
    assert!(rig.host.engine_config().reduced_motion);
    let stored = saved(&dir);
    assert!(!stored.pet.on_battery);
    assert!(!stored.pet.reduced_motion);
}
