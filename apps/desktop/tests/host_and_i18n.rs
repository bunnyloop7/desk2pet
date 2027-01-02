mod common;

use std::collections::BTreeSet;
use std::fs;

use common::{mock, seed_settings, window, Rig, TempDir, MINUTE_MS, UNIX_BASE_MS};
use pet_core::{
    ActionKind, ActivityRange, FullscreenSignal, InputEvent, Liveliness, PlatformConvention, Point,
    Rect,
};
use pet_desktop::backend::{HidePreset, HotkeyId, MenuAction, PlatformEnvironment, PlatformEvent};
use pet_desktop::host::{DesktopHost, HostClock, NoticeKind, Startup};
use pet_desktop::i18n::{catalog, text, Message};
use pet_desktop::instance::{AcquireResult, InstanceGuard};
use pet_desktop::menu::{build_pet_context_menu, build_tray_menu, MenuItem};
use pet_desktop::menu_dispatch::{build_menu, MenuCommands, MenuSink};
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
    let grab = Point::new(
        position.x,
        position.y - rig.host.engine_config().size_px / 2.0,
    );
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
    rig.host.backend_mut().cursor.pos = Point::new(
        position.x,
        position.y - rig.host.engine_config().size_px / 2.0,
    );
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
            power_saver: false,
            reduced_motion,
        };
        rig.tick(16);
        assert_eq!(rig.host.engine_config().on_battery, on_battery);
        assert_eq!(rig.host.engine_config().reduced_motion, reduced_motion);
    }

    rig.host.backend_mut().environment = PlatformEnvironment {
        on_battery: true,
        power_saver: false,
        reduced_motion: true,
    };
    rig.menu(MenuAction::SetLiveliness(Liveliness::Quiet));
    assert!(rig.host.engine_config().on_battery);
    assert!(rig.host.engine_config().reduced_motion);
    let stored = saved(&dir);
    assert!(!stored.pet.on_battery);
    assert!(!stored.pet.reduced_motion);
}

#[derive(Debug)]
enum Entry {
    Command(u32, MenuItem),
    Submenu(Vec<Entry>),
}

struct Recorder;

impl MenuSink for Recorder {
    type Menu = Vec<Entry>;

    fn menu(&mut self) -> Vec<Entry> {
        Vec::new()
    }

    fn command(&mut self, menu: &mut Vec<Entry>, item: &MenuItem, id: u32) {
        menu.push(Entry::Command(id, item.clone()));
    }

    fn submenu(&mut self, menu: &mut Vec<Entry>, _item: &MenuItem, child: Vec<Entry>) {
        menu.push(Entry::Submenu(child));
    }
}

fn leaves(entries: &[Entry]) -> Vec<(u32, &MenuItem)> {
    entries
        .iter()
        .flat_map(|entry| match entry {
            Entry::Command(id, item) => vec![(*id, item)],
            Entry::Submenu(children) => leaves(children),
        })
        .collect()
}

fn every_menu(platform: PlatformConvention) -> (Vec<MenuItem>, Vec<MenuItem>) {
    let dir = TempDir::new("menus");
    let mut rig = Rig::start(&dir, mock(platform));
    rig.tick(16);
    rig.menu(MenuAction::TimedHide(HidePreset::Hour1));
    let tray = rig.host.tray_menu(rig.clock());
    let context = build_pet_context_menu(rig.host.settings(), Some("Editor"));
    (tray, context)
}

#[test]
fn every_menu_command_id_maps_back_to_its_item() {
    for platform in [MAC, WINDOWS] {
        let (tray, context) = every_menu(platform);
        let mut commands = MenuCommands::default();
        let native_tray = build_menu(&mut Recorder, &tray, &mut commands);
        let native_context = build_menu(&mut Recorder, &context, &mut commands);
        let mut entries = leaves(&native_tray);
        entries.extend(leaves(&native_context));
        let expected: Vec<&MenuItem> = flatten(&tray)
            .into_iter()
            .chain(flatten(&context))
            .filter(|item| item.children.is_empty())
            .collect();
        assert_eq!(
            entries.iter().map(|entry| entry.1).collect::<Vec<_>>(),
            expected
        );
        let mut seen = BTreeSet::new();
        for (id, item) in entries {
            match &item.action {
                Some(action) => {
                    assert!(id > 0 && seen.insert(id), "{id}");
                    assert_eq!(commands.action(id).as_ref(), Some(action));
                }
                None => {
                    assert_eq!(id, 0);
                    assert!(!item.enabled);
                }
            }
        }
        assert_eq!(commands.action(0), None);
        assert_eq!(commands.action(seen.len() as u32 + 1), None);
        assert_eq!(commands.action(u32::MAX), None);
    }
}

#[test]
fn every_menu_choice_reaches_the_host() {
    for platform in [MAC, WINDOWS] {
        let (tray, context) = every_menu(platform);
        let mut choices = actions(&tray);
        choices.extend(actions(&context));
        assert_eq!(
            choices.contains(&MenuAction::ToggleCaptureExclusion),
            platform == WINDOWS
        );
        for expected in [
            MenuAction::SummonPet,
            MenuAction::ComeHere,
            MenuAction::Sit,
            MenuAction::Sleep,
            MenuAction::Locale(Locale::Ko),
            MenuAction::Locale(Locale::En),
            MenuAction::PinDisplay(Some("main".to_string())),
            MenuAction::ExcludeApp("Editor".to_string()),
            MenuAction::OpenSettings,
            MenuAction::Quit,
        ] {
            assert!(choices.contains(&expected), "{expected:?}");
        }
        for action in choices {
            reaches_the_host(platform, action);
        }
    }
}

fn reaches_the_host(platform: PlatformConvention, action: MenuAction) {
    let dir = TempDir::new("choice");
    let mut rig = Rig::start(&dir, mock(platform));
    rig.tick(16);
    if action == MenuAction::SummonPet {
        rig.menu(MenuAction::TimedHide(HidePreset::UntilSummoned));
    }
    rig.run(3_000);
    let tick = rig.menu(action.clone());
    let stored = SettingsStore::new(dir.paths(), platform).load().0;
    let now = rig.unix_ms;
    match action {
        MenuAction::SummonPet => {
            assert!(tick.visible);
            assert_eq!(stored.timed_hide_until_unix_ms, None);
        }
        MenuAction::ComeHere => {
            let cursor = rig.host.backend().cursor.pos;
            let before = (output(&rig).position.x - cursor.x).abs();
            rig.run(8_000);
            let after = (output(&rig).position.x - cursor.x).abs();
            assert!(after < before - 100.0, "{before} -> {after}");
        }
        MenuAction::Sit => {
            rig.run(5_000);
            assert_eq!(output(&rig).action, ActionKind::Sit);
        }
        MenuAction::Sleep => {
            rig.run(10_000);
            assert!(output(&rig).asleep);
        }
        MenuAction::TimedHide(preset) => {
            assert!(!tick.visible);
            let until = preset.duration_ms().map_or(u64::MAX, |ms| now + ms);
            assert_eq!(stored.timed_hide_until_unix_ms, Some(until));
        }
        MenuAction::AddFriend(_) => assert_eq!(rig.host.backend().pets.len(), 2),
        MenuAction::RemoveFriend | MenuAction::RemoveFriendAt(_) | MenuAction::Together(_) => {
            assert_eq!(rig.host.backend().pets.len(), 1)
        }
        MenuAction::TossToy => assert!(rig.host.backend().last_toy.is_some()),
        MenuAction::StartFocus(ms) => {
            assert_eq!(rig.host.focus_status().map(|f| f.total_ms), Some(ms))
        }
        MenuAction::CancelFocus => assert!(rig.host.focus_status().is_none()),
        MenuAction::SetDirectGrab(enabled) => assert_eq!(stored.pet.direct_grab, enabled),
        MenuAction::SetHighRefresh(enabled) => assert_eq!(stored.uncapped_high_refresh, enabled),
        MenuAction::SetLook(look) => {
            assert_eq!(stored.pet.species, look.species());
            assert_eq!(
                pet_render::PetLook::resolve(stored.pet.species, stored.look),
                look
            );
        }
        MenuAction::ChooseSpritePack
        | MenuAction::LoadSpritePack(_)
        | MenuAction::ClearSpritePack => {}
        MenuAction::SetActivityRange(range) => assert_eq!(stored.pet.activity_range, range),
        MenuAction::SetLiveliness(level) => assert_eq!(stored.pet.liveliness, level),
        MenuAction::PinDisplay(id) => assert_eq!(stored.pet.pinned_display_id, id),
        MenuAction::SetSize(size) => assert_eq!(stored.pet.size_px, size as f32),
        MenuAction::ToggleSound => assert!(stored.pet.sound_enabled),
        MenuAction::ToggleCaptureExclusion => {
            assert!(stored.exclude_from_capture);
            assert_eq!(rig.host.backend().capture_exclusion, Some(true));
        }
        MenuAction::SetClickThrough(enabled) => assert!(rig
            .host
            .tray_menu(rig.clock())
            .iter()
            .any(|item| item.checked == enabled
                && item.action == Some(MenuAction::SetClickThrough(!enabled)))),
        MenuAction::AllowApp(app) => assert!(!stored.pet.excluded_apps.contains(&app)),
        MenuAction::SetModifier(value) => assert_eq!(stored.pet.modifier_override_enabled, value),
        MenuAction::SetReducedMotion(value) => assert_eq!(stored.pet.reduced_motion, value),
        MenuAction::SetLaunchAtLogin(value) => assert_eq!(stored.launch_at_login, value),
        MenuAction::ExcludeApp(app) => assert_eq!(stored.pet.excluded_apps, vec![app]),
        MenuAction::Locale(locale) => assert_eq!(stored.locale, locale),
        MenuAction::OpenSettings => assert_eq!(rig.host.backend().settings_opened, 1),
        MenuAction::SkipGuide => assert!(stored.onboarding_completed),
        MenuAction::ReplayGuide => assert!(rig.host.onboarding_pending()),
        MenuAction::Quit => assert!(tick.quit),
    }
}

#[test]
fn the_tray_menu_switches_the_language() {
    let dir = TempDir::new("traylocale");
    let mut rig = Rig::start(&dir, mock(MAC));
    rig.tick(16);
    let checked = |menu: &[MenuItem]| {
        flatten(menu)
            .into_iter()
            .filter(|item| item.checked && matches!(item.action, Some(MenuAction::Locale(_))))
            .filter_map(|item| item.action.clone())
            .collect::<Vec<_>>()
    };
    let korean = rig.host.tray_menu(rig.clock());
    assert_eq!(checked(&korean), vec![MenuAction::Locale(Locale::Ko)]);
    assert!(flatten(&korean).iter().any(|item| item.label == "언어"));
    rig.menu(MenuAction::Locale(Locale::En));
    let english = rig.host.tray_menu(rig.clock());
    assert_eq!(checked(&english), vec![MenuAction::Locale(Locale::En)]);
    assert!(flatten(&english)
        .iter()
        .any(|item| item.label == "Language"));
    assert_eq!(actions(&english), actions(&korean));
    assert!(flatten(&rig.host.context_menu())
        .iter()
        .any(|item| item.label == "Come here"));
    assert_eq!(saved(&dir).locale, Locale::En);
}

#[test]
fn the_monitor_list_follows_display_changes() {
    let dir = TempDir::new("monitors");
    let mut rig = Rig::start(&dir, mock(MAC));
    rig.tick(16);
    let mut second = rig.host.backend().displays[0].clone();
    second.display_id = "side".to_string();
    second.is_primary = false;
    second.frame.x = 1500.0;
    second.work_area.x = 1500.0;
    rig.host.backend_mut().displays.push(second);
    rig.send(PlatformEvent::DisplaysChanged);
    let menu = rig.host.tray_menu(rig.clock());
    assert!(actions(&menu).contains(&MenuAction::PinDisplay(Some("side".to_string()))));
}

fn output(rig: &Rig) -> &pet_core::StepOutput {
    rig.host.backend().last_output.as_ref().unwrap()
}

fn settle(rig: &mut Rig) -> Point {
    rig.tick(16);
    let position = output(rig).position;
    let grab = Point::new(
        position.x,
        position.y - rig.host.engine_config().size_px / 2.0,
    );
    let backend = rig.host.backend_mut();
    backend.cursor.pos = grab;
    backend.cursor.shift_down = true;
    rig.tick(16);
    assert!(output(rig).input_window_enabled);
    grab
}

fn press(rig: &mut Rig, at: Point) {
    let backend = rig.host.backend_mut();
    backend.cursor.pos = at;
    backend.cursor.primary_down = true;
    rig.send(PlatformEvent::PointerDown(at));
}

fn drag(rig: &mut Rig, to: Point) {
    rig.host.backend_mut().cursor.pos = to;
    rig.send(PlatformEvent::PointerMove(to));
}

fn let_go(rig: &mut Rig, at: Point) {
    let backend = rig.host.backend_mut();
    backend.cursor.pos = at;
    backend.cursor.primary_down = false;
    backend.cursor.shift_down = false;
    rig.send(PlatformEvent::PointerUp(at));
}

fn pick_up(rig: &mut Rig) -> Point {
    let grab = settle(rig);
    press(rig, grab);
    let mut at = grab;
    for _ in 0..20 {
        at.y -= 20.0;
        drag(rig, at);
    }
    rig.run(1_000);
    assert!(output(rig).hold.is_some());
    assert_eq!(output(rig).action, ActionKind::HoldBelly);
    at
}

fn lands(rig: &mut Rig) {
    rig.host.backend_mut().cursor.pos = Point::new(20.0, 60.0);
    let mut seen = Vec::new();
    for _ in 0..200 {
        rig.tick(16);
        seen.push(output(rig).action);
    }
    assert!(seen.contains(&ActionKind::Land), "{seen:?}");
    assert!(output(rig).hold.is_none());
    assert_eq!(output(rig).position.y, 950.0);
}

#[test]
fn a_dragged_pet_is_held_and_lands_when_let_go() {
    let dir = TempDir::new("drag");
    let mut rig = Rig::start(&dir, mock(MAC));
    let at = pick_up(&mut rig);
    let_go(&mut rig, at);
    assert!(output(&rig).hold.is_none());
    assert_ne!(output(&rig).action, ActionKind::Fly);
    lands(&mut rig);
}

#[test]
fn a_flicked_pet_flies() {
    let dir = TempDir::new("flick");
    let mut rig = Rig::start(&dir, mock(MAC));
    let mut at = pick_up(&mut rig);
    for _ in 0..8 {
        at.x -= 30.0;
        drag(&mut rig, at);
    }
    let_go(&mut rig, at);
    assert_eq!(output(&rig).action, ActionKind::Fly);
    lands(&mut rig);
}

#[test]
fn a_release_seen_before_its_event_still_throws() {
    let dir = TempDir::new("latebutton");
    let mut rig = Rig::start(&dir, mock(MAC));
    let mut at = pick_up(&mut rig);
    for _ in 0..8 {
        at.x -= 30.0;
        drag(&mut rig, at);
    }
    rig.host.backend_mut().cursor.primary_down = false;
    rig.tick(16);
    assert!(output(&rig).hold.is_some());
    let_go(&mut rig, at);
    assert_eq!(output(&rig).action, ActionKind::Fly);
}

#[test]
fn a_hold_recovers_when_the_release_never_arrives() {
    let dir = TempDir::new("lostup");
    let mut rig = Rig::start(&dir, mock(MAC));
    pick_up(&mut rig);
    rig.host.backend_mut().cursor.primary_down = false;
    rig.tick(16);
    rig.tick(16);
    assert!(output(&rig).hold.is_none());
    lands(&mut rig);
}

#[test]
fn losing_input_puts_the_pet_down_without_throwing_it() {
    let dir = TempDir::new("inputlost");
    let mut rig = Rig::start(&dir, mock(MAC));
    let mut at = pick_up(&mut rig);
    for _ in 0..8 {
        at.x -= 30.0;
        drag(&mut rig, at);
    }
    rig.send(PlatformEvent::InputLost);
    assert!(output(&rig).hold.is_none());
    assert_ne!(output(&rig).action, ActionKind::Fly);
    rig.host.backend_mut().cursor.primary_down = false;
    lands(&mut rig);
}

#[test]
fn a_press_and_drag_delivered_together_grabs_where_it_was_pressed() {
    let dir = TempDir::new("batched");
    let mut rig = Rig::start(&dir, mock(MAC));
    let grab = settle(&mut rig);
    let far = Point::new(grab.x, grab.y - 400.0);
    let backend = rig.host.backend_mut();
    backend.cursor.pos = far;
    backend.cursor.primary_down = true;
    backend.events = vec![
        PlatformEvent::PointerDown(grab),
        PlatformEvent::PointerMove(far),
    ];
    let tick = rig.tick(16);
    assert_eq!(tick.next_wake_ms, Some(rig.mono_ms + pet_core::FRAME_MS));
    rig.run(1_000);
    assert_eq!(output(&rig).action, ActionKind::HoldBelly);
}

#[test]
fn a_quick_click_pokes_without_lifting() {
    let dir = TempDir::new("poke");
    let mut rig = Rig::start(&dir, mock(MAC));
    let grab = settle(&mut rig);
    rig.host.backend_mut().events = vec![
        PlatformEvent::PointerDown(grab),
        PlatformEvent::PointerUp(grab),
    ];
    rig.tick(16);
    rig.tick(16);
    assert!(output(&rig).hold.is_none());
    assert_eq!(output(&rig).action, ActionKind::LookAt);
}

#[test]
fn settings_follow_the_tray_and_restore_individual_exclusions() {
    for platform in [MAC, WINDOWS] {
        let dir = TempDir::new("preferences");
        let mut rig = Rig::start(&dir, mock(platform));
        rig.tick(16);
        assert!(rig.host.backend().form.is_none());
        rig.menu(MenuAction::OpenSettings);
        let form = rig.host.backend().form.as_ref().unwrap();
        assert_eq!(form.title, text(Locale::Ko, Message::SettingsTitle));
        assert!(form.shortcuts.contains("Ctrl+"));
        assert!(form.rows.iter().all(|row| row.selected < row.choices.len()));
        let pick = |rig: &Rig, action: MenuAction| {
            let form = rig.host.backend().form.as_ref().unwrap();
            for (i, row) in form.rows.iter().enumerate() {
                for (j, choice) in row.choices.iter().enumerate() {
                    if choice.action.as_ref() == Some(&action) {
                        return form.action(i, j).unwrap();
                    }
                }
            }
            panic!("missing {action:?}");
        };
        rig.menu(pick(&rig, MenuAction::SetSize(160)));
        rig.menu(pick(&rig, MenuAction::SetModifier(false)));
        rig.menu(pick(&rig, MenuAction::SetReducedMotion(true)));
        rig.menu(MenuAction::ExcludeApp("Editor".into()));
        rig.menu(MenuAction::ExcludeApp("Mail".into()));
        rig.menu(pick(&rig, MenuAction::AllowApp("Editor".into())));
        rig.menu(MenuAction::Locale(Locale::En));
        let form = rig.host.backend().form.as_ref().unwrap();
        assert_eq!(form.title, text(Locale::En, Message::SettingsTitle));
        assert_eq!(form.action(999, 0), None);
        assert_eq!(form.action(0, 999), None);
        assert!(form
            .rows
            .iter()
            .any(|row| row.choices[row.selected].action == Some(MenuAction::SetSize(160))));
        let settings = SettingsStore::new(dir.paths(), platform).load().0;
        assert_eq!(settings.pet.excluded_apps, ["Mail"]);
        assert_eq!(settings.pet.size_px, 160.0);
        assert!(!settings.pet.modifier_override_enabled);
        assert!(settings.pet.reduced_motion);
        assert_eq!(rig.host.engine_config(), &settings.pet);
    }
}

#[test]
fn click_through_keeps_the_pet_visible_without_accepting_pointer_input() {
    for platform in [MAC, WINDOWS] {
        let dir = TempDir::new("passthrough");
        let mut rig = Rig::start(&dir, mock(platform));
        let at = settle(&mut rig);
        rig.menu(MenuAction::OpenSettings);
        rig.menu(MenuAction::SetClickThrough(true));
        assert!(rig
            .host
            .tray_menu(rig.clock())
            .iter()
            .any(|item| item.checked && item.action == Some(MenuAction::SetClickThrough(false))));
        let form = rig.host.backend().form.as_ref().unwrap();
        assert!(
            form.rows
                .iter()
                .any(|row| row.choices[row.selected].action
                    == Some(MenuAction::SetClickThrough(true)))
        );
        for i in 0..100 {
            rig.host.backend_mut().cursor.shift_down = i >= 50;
            rig.tick(16);
            assert!(output(&rig).visible);
            assert!(!output(&rig).input_window_enabled);
            assert_eq!(output(&rig).cursor_shape, pet_core::CursorShape::Default);
        }
        press(&mut rig, at);
        drag(&mut rig, Point::new(at.x - 70.0, at.y));
        assert!(output(&rig).hold.is_none());
        let_go(&mut rig, at);
        rig.menu(MenuAction::SetClickThrough(false));
        assert!(!output(&rig).input_window_enabled);
        settle(&mut rig);
        rig.menu(MenuAction::SetClickThrough(true));
        rig.host.shutdown().unwrap();
        let mut again = Rig::start(&dir, mock(platform));
        settle(&mut again);
    }
}

#[test]
fn locking_mid_drag_releases_without_a_throw() {
    let dir = TempDir::new("lock-held");
    let mut rig = Rig::start(&dir, mock(MAC));
    let at = pick_up(&mut rig);
    drag(&mut rig, Point::new(at.x - 140.0, at.y));
    rig.menu(MenuAction::SetClickThrough(true));
    assert!(!output(&rig).input_window_enabled);
    assert!(output(&rig).hold.is_none());
    assert_ne!(output(&rig).action, ActionKind::Fly);
}

#[test]
fn wake_discards_stale_drag_events_and_rechecks_the_monitor() {
    for platform in [MAC, WINDOWS] {
        let dir = TempDir::new("resume");
        let mut rig = Rig::start(&dir, mock(platform));
        let grab = settle(&mut rig);
        let backend = rig.host.backend_mut();
        backend.cursor.primary_down = true;
        backend.displays[0].display_id = "replacement".into();
        backend.events = vec![
            PlatformEvent::PointerDown(grab),
            PlatformEvent::PointerMove(Point::new(grab.x, grab.y - 200.0)),
            PlatformEvent::SleepResumed,
            PlatformEvent::SleepResumed,
        ];
        rig.tick(16);
        assert!(!output(&rig).input_window_enabled);
        assert_eq!(rig.host.backend().invalidations, 1);
        assert_eq!(output(&rig).display_id, "replacement");
        rig.tick(16);
        assert!(output(&rig).hold.is_none());
        rig.host.backend_mut().cursor.primary_down = false;
        rig.run(2400);
        assert!(output(&rig).visible);
        settle(&mut rig);
    }
}

#[test]
fn resume_never_overrides_a_timed_hide_or_fullscreen() {
    let dir = TempDir::new("resume-hidden");
    let mut rig = Rig::start(&dir, mock(WINDOWS));
    rig.menu(MenuAction::TimedHide(HidePreset::Minutes30));
    rig.send(PlatformEvent::Fullscreen(FullscreenSignal::Native(true)));
    for _ in 0..20 {
        assert!(!rig.send(PlatformEvent::SleepResumed).visible);
        assert_eq!(output(&rig).cursor_poll_hz, 0);
    }
    rig.unix_ms += 31 * MINUTE_MS;
    assert!(!rig.send(PlatformEvent::SleepResumed).visible);
    assert!(
        rig.send(PlatformEvent::Fullscreen(FullscreenSignal::Native(false)))
            .visible
    );
}

#[test]
fn wake_releases_a_held_pet_even_if_the_mouse_up_was_lost() {
    for platform in [MAC, WINDOWS] {
        let dir = TempDir::new("wake-held");
        let mut rig = Rig::start(&dir, mock(platform));
        pick_up(&mut rig);
        rig.host.backend_mut().cursor.primary_down = false;
        rig.send(PlatformEvent::SleepResumed);
        assert!(!output(&rig).input_window_enabled);
        assert!(output(&rig).hold.is_none());
        assert_ne!(output(&rig).action, ActionKind::Fly);
        rig.run(2500);
        assert_eq!(rig.host.backend().invalidations, 1);
        assert!(output(&rig).visible);
    }
}

#[test]
fn first_run_hints_follow_visibility_language_skip_and_replay() {
    for platform in [MAC, WINDOWS] {
        let dir = TempDir::new("guide");
        let mut rig = Rig::start(&dir, mock(platform));
        rig.tick(16);
        let first = rig.host.backend().hint.as_ref().unwrap();
        assert!(first.text.contains("커서"));
        assert!(first.rect.x >= 0.0 && first.rect.right() <= 1500.0);
        assert!(first.rect.y >= 30.0 && first.rect.bottom() <= 950.0);
        rig.menu(MenuAction::Locale(Locale::En));
        rig.tick(7_000);
        assert!(rig
            .host
            .backend()
            .hint
            .as_ref()
            .unwrap()
            .text
            .contains("lift"));
        rig.send(PlatformEvent::Fullscreen(FullscreenSignal::Native(true)));
        assert!(rig.host.backend().hint.is_none());
        rig.tick(30_000);
        assert!(rig.host.onboarding_pending());
        rig.send(PlatformEvent::Fullscreen(FullscreenSignal::Native(false)));
        assert!(rig
            .host
            .backend()
            .hint
            .as_ref()
            .unwrap()
            .text
            .contains("lift"));
        rig.tick(7_000);
        assert!(rig
            .host
            .backend()
            .hint
            .as_ref()
            .unwrap()
            .text
            .contains("Hide"));
        rig.tick(7_000);
        assert!(rig.host.backend().hint.is_none());
        assert!(saved(&dir).onboarding_completed);
        rig.menu(MenuAction::ReplayGuide);
        assert!(rig.host.backend().hint.is_some());
        rig.menu(MenuAction::SkipGuide);
        assert!(rig.host.backend().hint.is_none());
        rig.host.shutdown().unwrap();
        let mut again = Rig::start(&dir, mock(platform));
        again.tick(16);
        assert!(again.host.backend().hint.is_none());
    }
}

#[test]
fn the_slider_previews_each_change_and_saves_the_last_value() {
    for platform in [MAC, WINDOWS] {
        let dir = TempDir::new("slider");
        let mut rig = Rig::start(&dir, mock(platform));
        rig.tick(16);
        rig.menu(MenuAction::OpenSettings);
        let saved = || {
            SettingsStore::new(dir.paths(), platform)
                .load()
                .0
                .pet
                .size_px
        };
        assert_eq!(saved(), 160.0);
        for px in [1000, 211, 72, 4, 93, 137] {
            let tick = rig.send(PlatformEvent::SizePreview(px));
            let expected = px.clamp(64, 320) as f32;
            assert_eq!(
                rig.host.backend().last_frame.as_ref().unwrap().size_px,
                expected
            );
            assert_eq!(saved(), 160.0);
            assert!(tick.next_wake_ms.is_some_and(|at| at <= rig.mono_ms + 220));
        }
        rig.tick(240);
        assert_eq!(saved(), 137.0);
        let form = rig.host.backend().form.as_ref().unwrap();
        assert_eq!(
            form.rows.iter().find_map(|row| row.slider_value()),
            Some(137)
        );
        for menu in [rig.host.context_menu(), rig.host.tray_menu(rig.clock())] {
            let checked = flatten(&menu)
                .into_iter()
                .filter(|item| item.checked && matches!(item.action, Some(MenuAction::SetSize(_))))
                .collect::<Vec<_>>();
            assert_eq!(checked.len(), 1);
            assert_eq!(checked[0].action, Some(MenuAction::SetSize(137)));
        }
        rig.send(PlatformEvent::SizePreview(155));
        rig.host.shutdown().unwrap();
        assert_eq!(saved(), 155.0);
    }
}

#[test]
fn compact_sizes_apply_from_both_menus_and_survive_relaunch() {
    for platform in [MAC, WINDOWS] {
        let dir = TempDir::new("sizes");
        let mut rig = Rig::start(&dir, mock(platform));
        rig.tick(16);
        rig.menu(MenuAction::OpenSettings);
        rig.menu(MenuAction::Sleep);
        rig.run(3_000);
        assert!(output(&rig).asleep);
        let sizes = [64, 96, 128, 160, 240, 320];
        for size in sizes.into_iter().rev() {
            let action = MenuAction::SetSize(size);
            rig.menu(action.clone());
            let frame = rig.host.backend().last_frame.as_ref().unwrap();
            assert_eq!(frame.size_px, size as f32);
            assert!(output(&rig).asleep);
            for menu in [rig.host.context_menu(), rig.host.tray_menu(rig.clock())] {
                let choices = flatten(&menu)
                    .into_iter()
                    .filter_map(|it| match it.action {
                        Some(MenuAction::SetSize(n)) => Some((n, it.checked)),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                assert_eq!(choices, sizes.map(|s| (s, s == size)));
            }
            let form = rig.host.backend().form.as_ref().unwrap();
            let row = form
                .rows
                .iter()
                .find(|row| row.choices[row.selected].action.as_ref() == Some(&action))
                .unwrap();
            assert_eq!(row.choices[row.selected].label, format!("{size} px"));
        }
        rig.host.shutdown().unwrap();
        let mut restored = Rig::start(&dir, mock(platform));
        restored.tick(16);
        assert_eq!(restored.host.engine_config().size_px, 64.0);
        assert_eq!(
            restored.host.backend().last_frame.as_ref().unwrap().size_px,
            64.0
        );
    }
}

#[test]
fn resting_pose_survives_cursor_polls_but_not_resize_or_hiding() {
    let dir = TempDir::new("idle-pose");
    let mut rig = Rig::start(&dir, mock(MAC));
    rig.tick(16);
    let expected = rig.host.backend().last_frame.clone().unwrap();
    let before = rig.mono_ms;
    for _ in 0..10 {
        rig.tick(16);
        assert_eq!(output(&rig).phase, 0.0);
        assert!(!output(&rig).overlay.active);
        assert_eq!(rig.host.backend().last_frame.as_ref(), Some(&expected));
    }
    assert_eq!(rig.mono_ms - before, 160);
    rig.menu(MenuAction::SetSize(320));
    assert_eq!(
        rig.host.backend().last_frame.as_ref().unwrap().size_px,
        320.0
    );
    rig.menu(MenuAction::TimedHide(HidePreset::UntilSummoned));
    assert!(rig.host.backend().last_frame.is_none());
    rig.menu(MenuAction::SummonPet);
    assert!(rig.host.backend().last_frame.is_some());
}

#[test]
fn wake_defers_a_summon_until_monitors_settle_and_blocks_stale_presses() {
    for platform in [MAC, WINDOWS] {
        let dir = TempDir::new("wake-call");
        let mut rig = Rig::start(&dir, mock(platform));
        let grab = settle(&mut rig);
        rig.send(PlatformEvent::SleepResumed);
        rig.send(PlatformEvent::Hotkey(HotkeyId::Summon));
        assert!(!output(&rig).input_window_enabled);
        press(&mut rig, grab);
        drag(&mut rig, Point::new(grab.x, grab.y - 150.));
        assert!(output(&rig).hold.is_none());
        rig.host.backend_mut().cursor.primary_down = false;
        rig.host.backend_mut().cursor.pos = Point::new(220., 420.);
        rig.run(1700);
        assert_eq!(output(&rig).action, ActionKind::Stand);
        rig.run(350);
        assert_eq!(output(&rig).action, ActionKind::Run);
        rig.run(2100);
        assert_eq!(
            output(&rig).position.y,
            420. + rig.host.engine_config().size_px / 2.
        );
    }
}

#[test]
fn a_new_hide_cancels_the_summon_queued_behind_a_fullscreen_window() {
    let dir = TempDir::new("cancel-call");
    let mut rig = Rig::start(&dir, mock(MAC));
    rig.send(PlatformEvent::Fullscreen(FullscreenSignal::Native(true)));
    rig.send(PlatformEvent::Hotkey(HotkeyId::Summon));
    rig.menu(MenuAction::TimedHide(HidePreset::Minutes30));
    assert!(
        !rig.send(PlatformEvent::Fullscreen(FullscreenSignal::Native(false)))
            .visible
    );
    rig.unix_ms += 31 * MINUTE_MS;
    rig.tick(16);
    assert!(output(&rig).visible);
    assert_eq!(output(&rig).action, ActionKind::Stand);
}

#[test]
fn summon_and_monitor_changes_recheck_cached_windows_once_per_batch() {
    for platform in [MAC, WINDOWS] {
        let dir = TempDir::new("recover-panels");
        let mut rig = Rig::start(&dir, mock(platform));
        rig.tick(16);
        rig.send(PlatformEvent::Hotkey(HotkeyId::Summon));
        assert_eq!(rig.host.backend().invalidations, 1);
        rig.send(PlatformEvent::DisplaysChanged);
        assert_eq!(rig.host.backend().invalidations, 2);
        rig.host.backend_mut().events = vec![
            PlatformEvent::SleepResumed,
            PlatformEvent::DisplaysChanged,
            PlatformEvent::MenuAction(MenuAction::SummonPet),
        ];
        rig.tick(16);
        rig.run(2100);
        assert_eq!(rig.host.backend().invalidations, 3);
    }
}

#[test]
fn pets_change_at_rest_persist_and_respect_hiding() {
    use pet_render::PetLook;
    for platform in [MAC, WINDOWS] {
        let dir = TempDir::new("choose-pet");
        let mut rig = Rig::start(&dir, mock(platform));
        rig.tick(16);
        rig.menu(MenuAction::OpenSettings);
        rig.menu(MenuAction::Sleep);
        rig.run(3_000);
        assert!(output(&rig).asleep);
        let seed = rig.host.settings().pet_seed;
        let mut prior = None;
        for look in PetLook::ALL {
            let action = MenuAction::SetLook(look);
            let controls = rig.host.backend().form.as_ref().unwrap();
            let (row, choice) = controls
                .rows
                .iter()
                .enumerate()
                .find_map(|(i, row)| {
                    row.choices
                        .iter()
                        .position(|item| item.action.as_ref() == Some(&action))
                        .map(|j| (i, j))
                })
                .unwrap();
            assert_eq!(controls.action(row, choice), Some(action.clone()));
            let invalidations = rig.host.backend().invalidations;
            rig.menu(action.clone());
            assert_eq!(rig.host.engine_config().species, look.species());
            assert_eq!(rig.host.settings().pet_seed, seed);
            assert!(output(&rig).asleep);
            let backend = rig.host.backend();
            if let Some(prev) = prior {
                assert_eq!(backend.invalidations, invalidations + 1);
                assert_ne!(backend.last_frame.as_ref().unwrap(), &prev);
            }
            prior = backend.last_frame.clone();
            assert_eq!(backend.form.as_ref().unwrap().rows[row].selected, choice);
            for menu in [rig.host.context_menu(), rig.host.tray_menu(rig.clock())] {
                let checked = flatten(&menu)
                    .into_iter()
                    .filter(|it| it.checked && matches!(it.action, Some(MenuAction::SetLook(_))))
                    .collect::<Vec<_>>();
                assert_eq!(checked.len(), 1);
                assert_eq!(checked[0].action.as_ref(), Some(&action));
            }
        }
        rig.menu(MenuAction::TimedHide(HidePreset::UntilSummoned));
        assert!(!rig.menu(MenuAction::SetLook(PetLook::Corgi)).visible);
        assert!(rig.host.backend().last_frame.is_none());
        rig.host.shutdown().unwrap();
        let mut restored = Rig::start(&dir, mock(platform));
        assert_eq!(restored.host.settings().look, Some(PetLook::Corgi));
        assert_eq!(restored.host.settings().pet_seed, seed);
        assert!(!restored.tick(16).visible);
        assert!(restored.menu(MenuAction::SummonPet).visible);
        assert_eq!(
            restored.host.engine_config().species,
            pet_core::PetSpecies::Dog
        );
    }
}

#[test]
fn missing_or_unknown_look_keeps_other_settings() {
    use pet_core::PetSpecies;
    use pet_render::PetLook;
    for platform in [MAC, WINDOWS] {
        let dir = TempDir::new("old-look");
        let store = SettingsStore::new(dir.paths(), platform);
        let mut prefs = AppSettings::for_platform(platform);
        prefs.pet.species = PetSpecies::Rabbit;
        prefs.pet.size_px = 320.0;
        prefs.locale = Locale::En;
        store.save(&prefs).unwrap();
        assert_eq!(store.load().0, prefs);
        let mut json = serde_json::to_value(&prefs).unwrap();
        assert!(json.get("look").is_none());
        for unknown in ["later", "calico"] {
            json["look"] = unknown.into();
            fs::write(dir.paths().settings(), json.to_string()).unwrap();
            let (settings, origin) = store.load();
            assert_eq!(origin, pet_desktop::store::LoadOrigin::Primary);
            assert_eq!(settings, prefs);
            assert_eq!(
                PetLook::resolve(settings.pet.species, settings.look),
                PetLook::Snow
            );
        }
    }
}

#[test]
fn shift_points_out_a_temporary_seat_in_a_window_on_both_hosts() {
    for platform in [MAC, WINDOWS] {
        let dir = TempDir::new("pointed-seat");
        let mut backend = mock(platform);
        let bounds = Rect::new(150., 250., 690., 490.);
        backend.windows = vec![window(73, "Sketch", bounds)];
        backend.cursor.pos = Point::new(490., 520.);
        backend.cursor.shift_down = true;
        let mut rig = Rig::start(&dir, backend);
        rig.send(PlatformEvent::ActiveWindow(Some(bounds)));
        rig.run(880);
        assert_eq!(rig.host.backend().watched, Some(73));
        rig.host.backend_mut().cursor.shift_down = false;
        rig.run(1_200);
        assert_eq!(output(&rig).position.y, 520.);
        assert_eq!(output(&rig).action, ActionKind::Sit);
        rig.host.backend_mut().windows[0].bounds.y += 30.;
        rig.tick(520);
        assert_eq!(output(&rig).position.y, 550.);
        rig.send(PlatformEvent::Pointer(InputEvent::KeyActivity));
        rig.run(1_800);
        assert_eq!(rig.host.backend().watched, None);
        assert_ne!(output(&rig).position.y, 550.);
    }
}

#[test]
fn sampled_clicks_yield_space_without_capturing_an_external_drag() {
    for platform in [MAC, WINDOWS] {
        let dir = TempDir::new("sampled-clicks");
        let mut rig = Rig::start(&dir, mock(platform));
        rig.tick(16);
        let before = output(&rig).position;
        let size = rig.host.engine_config().size_px;
        rig.host.backend_mut().cursor.pos = Point::new(before.x, before.y - size / 2.);
        rig.tick(16);
        rig.host.backend_mut().cursor.primary_down = true;
        rig.run(480);
        assert!(!output(&rig).input_window_enabled);
        assert_eq!(output(&rig).position, before);
        rig.host.backend_mut().cursor.primary_down = false;
        rig.tick(32);
        rig.host.backend_mut().cursor.primary_down = true;
        rig.tick(64);
        rig.host.backend_mut().cursor.primary_down = false;
        rig.run(704);
        assert!((output(&rig).position.x - before.x).abs() >= size);
        assert!(output(&rig).hold.is_none());
    }
}

#[test]
fn an_external_drag_crossing_the_pet_never_counts_as_a_second_click() {
    for platform in [MAC, WINDOWS] {
        let dir = TempDir::new("external-drag");
        let mut rig = Rig::start(&dir, mock(platform));
        rig.tick(16);
        let at = output(&rig).position;
        let middle = Point::new(at.x, at.y - rig.host.engine_config().size_px / 2.);
        rig.host.backend_mut().cursor.primary_down = true;
        rig.tick(16);
        rig.host.backend_mut().cursor.pos = middle;
        rig.host.backend_mut().cursor.shift_down = true;
        rig.run(480);
        assert!(!output(&rig).input_window_enabled);
        rig.host.backend_mut().cursor.shift_down = false;
        rig.host.backend_mut().cursor.primary_down = false;
        rig.tick(16);
        rig.host.backend_mut().cursor.primary_down = true;
        rig.tick(16);
        assert_ne!(output(&rig).action, ActionKind::Walk);
        assert!(output(&rig).hold.is_none());
    }
}

#[test]
fn queued_native_taps_play_a_single_paw_response() {
    for platform in [MAC, WINDOWS] {
        let dir = TempDir::new("double-tap");
        let mut rig = Rig::start(&dir, mock(platform));
        let at = settle(&mut rig);
        rig.host.backend_mut().events = vec![
            PlatformEvent::PointerDown(at),
            PlatformEvent::PointerUp(at),
            PlatformEvent::PointerDown(at),
            PlatformEvent::PointerUp(at),
        ];
        for _ in 0..4 {
            rig.tick(16);
        }
        assert_eq!(output(&rig).action, ActionKind::PawTap);
        assert!(output(&rig).hold.is_none());
    }
}

#[test]
fn native_polling_catches_a_stroke_then_stops_redrawing() {
    use pet_desktop::native::{wait_timeout, RenderGate};
    for platform in [MAC, WINDOWS] {
        let dir = TempDir::new("idle-stroke");
        let mut rig = Rig::start(&dir, mock(platform));
        rig.menu(MenuAction::Sit);
        rig.run(2200);
        let size = rig.host.engine_config().size_px;
        let foot = output(&rig).position;
        let center = Point::new(foot.x, foot.y - size / 2.);
        rig.host.backend_mut().cursor.pos = center;
        rig.run(2600);
        assert_eq!(output(&rig).cursor_poll_hz, 5);
        assert!(output(&rig).input_window_enabled);
        let mut gate = RenderGate::default();
        let start = rig.mono_ms;
        let mut drawing = 0;
        let mut active = None;
        while rig.mono_ms - start < 2000 {
            let out = output(&rig);
            let elapsed = rig.mono_ms - start;
            let drawn = gate.admit(
                out,
                rig.host.backend().last_frame.as_ref().unwrap(),
                size as u32,
            );
            if out.overlay.active {
                active.get_or_insert(elapsed);
                drawing += usize::from(drawn);
            }
            if elapsed > 1600 {
                assert!(!drawn);
                assert!(!out.overlay.active);
            }
            let delay = wait_timeout(
                rig.mono_ms,
                out.next_wake_ms,
                out.cursor_poll_hz,
                None,
                None,
            )
            .unwrap()
            .as_millis() as u64;
            let t = ((elapsed + delay) as f32 / 200.).min(2.);
            rig.host.backend_mut().cursor.pos.x = center.x + size * 0.25 * (1. - (1. - t).abs());
            rig.tick(delay);
        }
        assert!((300..=500).contains(&active.unwrap()));
        assert!(drawing >= 40, "{drawing}");
    }
}

#[test]
fn losing_button_state_during_a_drag_cannot_invent_a_click() {
    for platform in [MAC, WINDOWS] {
        let dir = TempDir::new("lost-button-state");
        let mut rig = Rig::start(&dir, mock(platform));
        rig.tick(16);
        let foot = output(&rig).position;
        rig.host.backend_mut().cursor.pos = Point::new(foot.x, foot.y - 60.);
        rig.host.backend_mut().cursor.primary_down = true;
        rig.tick(32);
        rig.host.backend_mut().cursor.primary_down = false;
        rig.send(PlatformEvent::InputLost);
        for down in [true, false, true, false] {
            rig.host.backend_mut().cursor.primary_down = down;
            rig.tick(32);
        }
        assert_eq!(output(&rig).position, foot);
        assert_ne!(output(&rig).action, ActionKind::Walk);
    }
}

#[test]
fn companion_menu_supports_duplicates_eight_pets_individual_removal_and_persistence() {
    use pet_core::Together;
    use pet_render::PetLook;
    for platform in [MAC, WINDOWS] {
        let dir = TempDir::new("friends");
        let mut rig = Rig::start(&dir, mock(platform));
        for look in [
            PetLook::Capybara,
            PetLook::Capybara,
            PetLook::Panda,
            PetLook::RedFox,
            PetLook::Corgi,
            PetLook::Lop,
            PetLook::Golden,
            PetLook::Dutch,
        ] {
            rig.menu(MenuAction::AddFriend(look));
        }
        assert_eq!(rig.host.backend().pets.len(), pet_core::MAX_PETS);
        for items in [rig.host.context_menu(), rig.host.tray_menu(rig.clock())] {
            let opts = actions(&items);
            assert!(!opts.contains(&MenuAction::AddFriend(PetLook::Lop)));
            assert!(opts.contains(&MenuAction::Together(Together::Sleep)));
            assert!(opts.contains(&MenuAction::Together(Together::FollowTrain)));
            assert!(opts.contains(&MenuAction::RemoveFriendAt(0)));
        }
        rig.menu(MenuAction::Together(Together::Sleep));
        rig.run(3000);
        assert!(rig.host.backend().pets.iter().all(|s| s.asleep));
        rig.menu(MenuAction::TimedHide(HidePreset::UntilSummoned));
        assert!(rig.host.backend().pets.iter().all(|s| !s.visible));
        rig.menu(MenuAction::RemoveFriendAt(1));
        assert_eq!(rig.host.backend().pets.len(), pet_core::MAX_PETS - 1);
        rig.menu(MenuAction::SummonPet);
        assert!(rig.host.backend().pets.iter().all(|s| s.visible));
        rig.menu(MenuAction::SetDirectGrab(true));
        rig.menu(MenuAction::SetHighRefresh(true));
        rig.host.shutdown().unwrap();

        let mut restored = Rig::start(&dir, mock(platform));
        restored.tick(16);
        assert_eq!(restored.host.backend().pets.len(), pet_core::MAX_PETS - 1);
        assert_eq!(
            restored.host.settings().friends.len(),
            pet_core::MAX_PETS - 2
        );
        assert_eq!(restored.host.settings().friends[0], PetLook::Capybara);
        assert_eq!(restored.host.settings().friends[1], PetLook::Panda);
        assert!(restored.host.settings().pet.direct_grab);
        assert!(restored.host.settings().uncapped_high_refresh);
    }
}

#[test]
fn procedural_sound_cues_respect_toggle_hidden_and_group_dedup() {
    use pet_core::SoundCue;
    use pet_render::PetLook;
    for platform in [MAC, WINDOWS] {
        let dir = TempDir::new("sound-cues");
        let mut rig = Rig::start(&dir, mock(platform));
        rig.tick(16);
        rig.menu(MenuAction::SummonPet);
        assert!(
            rig.host.backend().played_sounds.is_empty(),
            "sound is off by default"
        );
        rig.menu(MenuAction::ToggleSound);
        rig.menu(MenuAction::AddFriend(PetLook::Corgi));
        rig.host.backend_mut().played_sounds.clear();
        rig.menu(MenuAction::SummonPet);
        assert_eq!(rig.host.backend().played_sounds, vec![SoundCue::Summon]);
        rig.host.backend_mut().played_sounds.clear();
        rig.menu(MenuAction::TimedHide(HidePreset::UntilSummoned));
        rig.tick(500);
        assert!(
            rig.host.backend().played_sounds.is_empty(),
            "hidden pet must stay silent"
        );
    }
}

#[test]
fn power_saver_and_launch_at_login_sync_real_os_state() {
    use pet_desktop::launch_login::LaunchAtLoginState;
    for platform in [MAC, WINDOWS] {
        let dir = TempDir::new("power-and-login");
        let mut rig = Rig::start(&dir, mock(platform));
        rig.tick(16);
        let normal_ratio = rig.host.engine_config().autonomous_budget_ratio();
        rig.host.backend_mut().environment.power_saver = true;
        rig.tick(16);
        assert!(rig.host.engine_config().power_saver);
        assert!(rig.host.engine_config().is_power_saving());
        assert!(
            (rig.host.engine_config().autonomous_budget_ratio() - normal_ratio * 0.5).abs() < 1e-6
        );

        rig.menu(MenuAction::OpenSettings);
        rig.menu(MenuAction::SetLaunchAtLogin(true));
        assert!(rig.host.settings().launch_at_login);
        assert_eq!(
            rig.host.backend().launch_at_login,
            LaunchAtLoginState::Enabled
        );
        assert!(!rig
            .host
            .notices()
            .iter()
            .any(|n| n.kind == NoticeKind::LaunchAtLoginUnavailable));

        rig.host.backend_mut().launch_at_login_error = Some("dev binary".to_string());
        rig.menu(MenuAction::SetLaunchAtLogin(false));
        assert!(rig
            .host
            .notices()
            .iter()
            .any(|n| n.kind == NoticeKind::LaunchAtLoginUnavailable));
    }
}

#[test]
fn focus_timer_pauses_in_fullscreen_and_silently_completes_when_hidden() {
    use pet_core::SoundCue;
    for platform in [MAC, WINDOWS] {
        let dir = TempDir::new("focus-timer");
        let mut rig = Rig::start(&dir, mock(platform));
        rig.menu(MenuAction::ToggleSound);
        rig.menu(MenuAction::StartFocus(120_000));
        assert!(rig.host.focus_status().is_some());
        let tray = rig.host.tray_menu(rig.clock());
        assert!(actions(&tray).contains(&MenuAction::CancelFocus));

        rig.send(PlatformEvent::Fullscreen(FullscreenSignal::Native(true)));
        rig.tick(16);
        let before = rig.host.focus_status().unwrap();
        assert!(before.paused);
        rig.tick(30_000);
        assert_eq!(
            rig.host.focus_status().unwrap().remaining_ms,
            before.remaining_ms
        );

        rig.send(PlatformEvent::Fullscreen(FullscreenSignal::Native(false)));
        rig.tick(16);
        assert!(!rig.host.focus_status().unwrap().paused);
        rig.host.backend_mut().played_sounds.clear();
        rig.tick(before.remaining_ms + 16);
        assert!(rig.host.focus_status().is_none());
        assert!(rig
            .host
            .backend()
            .played_sounds
            .contains(&SoundCue::FocusDone));

        rig.host.backend_mut().played_sounds.clear();
        rig.menu(MenuAction::StartFocus(60_000));
        rig.menu(MenuAction::TimedHide(HidePreset::Minutes30));
        rig.tick(65_000);
        assert!(rig.host.focus_status().is_none());
        assert!(rig.host.backend().played_sounds.is_empty());
    }
}

#[test]
fn tossing_a_toy_spawns_chases_and_returns_to_idle() {
    for platform in [MAC, WINDOWS] {
        let dir = TempDir::new("toy-toss");
        let mut rig = Rig::start(&dir, mock(platform));
        rig.tick(16);
        assert!(rig.host.backend().last_toy.is_none());
        rig.menu(MenuAction::TossToy);
        assert!(rig.host.backend().last_toy.is_some());
        rig.run(13_000);
        assert!(
            rig.host.backend().last_toy.is_none(),
            "toy must expire cleanly so idle returns to 0fps"
        );
    }
}

#[test]
fn sprite_pack_loads_ignores_scripts_persists_and_handles_broken_packs() {
    use pet_render::encode_rgba_png;
    let pack_dir = TempDir::new("sprite-pack-files");
    let valid_png = encode_rgba_png(16, 16, &vec![220u8; 16 * 16 * 4]);
    for n in [1, 2, 3, 5, 11] {
        fs::write(
            pack_dir.paths().dir().join(format!("shime{n}.png")),
            &valid_png,
        )
        .unwrap();
    }
    fs::write(pack_dir.paths().dir().join("evil.jar"), b"blocked").unwrap();
    fs::write(pack_dir.paths().dir().join("actions.xml"), b"<xml/>").unwrap();

    let broken_dir = TempDir::new("sprite-pack-broken");
    fs::write(broken_dir.paths().dir().join("shime1.png"), b"not-a-png").unwrap();

    for platform in [MAC, WINDOWS] {
        let dir = TempDir::new("sprite-pack-host");
        let mut rig = Rig::start(&dir, mock(platform));
        rig.tick(16);

        let broken_path = broken_dir.paths().dir().to_string_lossy().into_owned();
        rig.menu(MenuAction::LoadSpritePack(broken_path));
        assert!(rig.host.sprite_pack_report().is_none());
        assert!(rig
            .host
            .notices()
            .iter()
            .any(|n| n.kind == NoticeKind::SpritePackFailed));

        let valid_path = pack_dir.paths().dir().to_string_lossy().into_owned();
        rig.host.backend_mut().picked_folder = Some(valid_path.clone());
        rig.menu(MenuAction::ChooseSpritePack);
        let report = rig.host.sprite_pack_report().expect("valid pack loaded");
        assert_eq!(report.frame_count, 5);
        assert_eq!(report.ignored_scripts, 2);
        assert!(rig.host.backend().sprite_pack.is_some());
        assert!(rig
            .host
            .notices()
            .iter()
            .any(|n| n.kind == NoticeKind::SpritePackRights));
        rig.host.shutdown().unwrap();

        let restored = Rig::start(&dir, mock(platform));
        assert_eq!(
            restored.host.settings().sprite_pack_dir.as_deref(),
            Some(valid_path.as_str())
        );
        assert!(restored.host.sprite_pack_report().is_some());
    }
}

#[test]
fn desktop_icons_are_queried_only_on_windows_during_window_refresh() {
    for platform in [MAC, WINDOWS] {
        let dir = TempDir::new("desktop-icon-query");
        let mut backend = mock(platform);
        backend.desktop_icons = vec![Rect::new(400.0, 420.0, 64.0, 72.0)];
        let mut rig = Rig::start(&dir, backend);
        rig.tick(16);
        rig.send(PlatformEvent::SleepResumed);
        rig.run(2_500);
        if platform == WINDOWS {
            assert!(
                rig.host.backend().desktop_icon_queries > 0,
                "Windows queries desktop icons alongside window refresh"
            );
        } else {
            assert_eq!(
                rig.host.backend().desktop_icon_queries,
                0,
                "macOS never queries desktop icons"
            );
        }
    }
}
