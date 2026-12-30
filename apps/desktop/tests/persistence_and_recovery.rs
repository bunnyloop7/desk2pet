mod common;

use std::ffi::OsString;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

use common::TempDir;
use pet_core::PlatformConvention;
use pet_desktop::crash_guard::{CrashGuard, CrashState, StartupDecision};
use pet_desktop::instance::{AcquireResult, InstanceCommand, InstanceGuard, InstanceServer};
use pet_desktop::paths::{resolve_data_dir, Os};
use pet_desktop::store::{AppSettings, LoadOrigin, Locale, SettingsStore};

const MAC: PlatformConvention = PlatformConvention::MacOs;

fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
    move |name| {
        pairs
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| OsString::from(value))
    }
}

#[test]
fn data_dir_follows_each_os_and_the_override() {
    let home = [("HOME", "/Users/a")];
    assert_eq!(
        resolve_data_dir(Os::MacOs, env(&home)),
        Some(PathBuf::from("/Users/a").join("Library/Application Support/desk2pet"))
    );
    let windows = [
        ("LOCALAPPDATA", "C:\\Local"),
        ("APPDATA", "C:\\Roaming"),
        ("HOME", "/Users/a"),
    ];
    assert_eq!(
        resolve_data_dir(Os::Windows, env(&windows)),
        Some(PathBuf::from("C:\\Local").join("desk2pet"))
    );
    let roaming = [("LOCALAPPDATA", ""), ("APPDATA", "C:\\Roaming")];
    assert_eq!(
        resolve_data_dir(Os::Windows, env(&roaming)),
        Some(PathBuf::from("C:\\Roaming").join("desk2pet"))
    );
    assert_eq!(
        resolve_data_dir(
            Os::Other,
            env(&[("XDG_DATA_HOME", "/data"), ("HOME", "/h")])
        ),
        Some(PathBuf::from("/data/desk2pet"))
    );
    assert_eq!(
        resolve_data_dir(Os::Other, env(&[("HOME", "/h")])),
        Some(PathBuf::from("/h/.local/share/desk2pet"))
    );
    for os in [Os::MacOs, Os::Windows, Os::Other] {
        let over = [("DESK2PET_DATA_DIR", "/tmp/portable"), ("HOME", "/h")];
        assert_eq!(
            resolve_data_dir(os, env(&over)),
            Some(PathBuf::from("/tmp/portable"))
        );
        assert_eq!(resolve_data_dir(os, env(&[])), None);
    }
}

#[test]
fn every_state_file_lives_in_the_data_dir() {
    let dir = TempDir::new("paths");
    let paths = dir.paths();
    for (path, name) in [
        (paths.settings(), "settings.json"),
        (paths.settings_backup(), "settings.json.bak"),
        (paths.settings_temp(), "settings.json.tmp"),
        (paths.crashes(), "crashes.json"),
        (paths.instance_lock(), "instance.lock"),
        (paths.instance_endpoint(), "instance.endpoint"),
    ] {
        assert_eq!(path, dir.0.join(name));
    }
}

#[test]
fn defaults_match_the_design() {
    let mac = AppSettings::for_platform(MAC);
    assert_eq!(mac.schema_version, 1);
    assert_eq!(mac.locale, Locale::Ko);
    assert_eq!(mac.timed_hide_until_unix_ms, None);
    assert!(!mac.launch_at_login && !mac.exclude_from_capture && !mac.uncapped_high_refresh);
    assert!(!mac.onboarding_completed && !mac.notify_crash_stopped);
    assert_eq!(mac.summon_shortcut.as_deref(), Some("Ctrl+Option+P"));
    assert_eq!(mac.hide_shortcut.as_deref(), Some("Ctrl+Option+H"));
    let windows = AppSettings::for_platform(PlatformConvention::Windows);
    assert_eq!(windows.summon_shortcut.as_deref(), Some("Ctrl+Alt+P"));
    assert_eq!(windows.hide_shortcut.as_deref(), Some("Ctrl+Alt+H"));
    assert_eq!(windows.pet.convention, PlatformConvention::Windows);
}

#[test]
fn save_round_trips_and_keeps_one_previous_file() {
    let dir = TempDir::new("store");
    let nested = pet_desktop::paths::AppPaths::at(dir.0.join("a/b"));
    let store = SettingsStore::new(nested.clone(), MAC);
    let mut first = AppSettings::for_platform(MAC);
    first.pet_seed = 1;
    store.save(&first).unwrap();
    assert!(!nested.settings_backup().exists());
    let mut second = first.clone();
    second.pet_seed = 2;
    second.locale = Locale::En;
    second.summon_shortcut = None;
    second.timed_hide_until_unix_ms = Some(u64::MAX);
    store.save(&second).unwrap();
    assert_eq!(store.load(), (second, LoadOrigin::Primary));
    let backup = fs::read_to_string(nested.settings_backup()).unwrap();
    assert_eq!(serde_json::from_str::<AppSettings>(&backup).unwrap(), first);
    assert!(!nested.settings_temp().exists());
}

#[test]
fn damaged_files_fall_back_without_panicking() {
    let dir = TempDir::new("corrupt");
    let paths = dir.paths();
    let store = SettingsStore::new(paths.clone(), MAC);
    let defaults = AppSettings::for_platform(MAC);
    assert_eq!(
        store.load(),
        (defaults.clone(), LoadOrigin::DefaultFallback)
    );

    let mut good = defaults.clone();
    good.pet_seed = 7;
    store.save(&good).unwrap();
    let mut newer = good.clone();
    newer.pet_seed = 8;
    store.save(&newer).unwrap();

    for damage in [
        "{ truncated",
        "",
        "[]",
        "{}",
        "{\"schema_version\":99}",
        "{\"schema_version\":1,\"pet\":{\"size_px\":-5}}",
        "{\"schema_version\":1,\"locale\":\"xx\"}",
    ] {
        fs::write(paths.settings(), damage).unwrap();
        assert_eq!(
            store.load(),
            (good.clone(), LoadOrigin::BackupFallback),
            "{damage}"
        );
    }
    fs::remove_file(paths.settings()).unwrap();
    assert_eq!(store.load(), (good.clone(), LoadOrigin::BackupFallback));

    fs::write(paths.settings(), [0xff, 0xfe, 0x00]).unwrap();
    fs::write(paths.settings_backup(), "also broken").unwrap();
    assert_eq!(store.load(), (defaults, LoadOrigin::DefaultFallback));
}

#[test]
fn saving_over_a_damaged_primary_keeps_the_good_backup() {
    let dir = TempDir::new("keepbak");
    let paths = dir.paths();
    let store = SettingsStore::new(paths.clone(), MAC);
    let mut good = AppSettings::for_platform(MAC);
    good.pet_seed = 3;
    store.save(&good).unwrap();
    store.save(&good).unwrap();
    fs::write(paths.settings(), "broken").unwrap();
    store.save(&good).unwrap();
    let backup = fs::read_to_string(paths.settings_backup()).unwrap();
    assert_eq!(serde_json::from_str::<AppSettings>(&backup).unwrap(), good);
}

#[test]
fn partial_files_take_platform_defaults() {
    let dir = TempDir::new("partial");
    let paths = dir.paths();
    fs::write(
        paths.settings(),
        "{\"schema_version\":1,\"locale\":\"en\",\"hide_shortcut\":null}",
    )
    .unwrap();
    let (loaded, origin) = SettingsStore::new(paths, PlatformConvention::Windows).load();
    assert_eq!(origin, LoadOrigin::Primary);
    assert_eq!(loaded.locale, Locale::En);
    assert_eq!(loaded.summon_shortcut.as_deref(), Some("Ctrl+Alt+P"));
    assert_eq!(loaded.hide_shortcut, None);
    assert_eq!(loaded.pet.convention, PlatformConvention::Windows);
}

fn run(suppress_auto: bool, notice: bool) -> StartupDecision {
    StartupDecision::Run {
        suppress_onboarding: suppress_auto,
        suppress_settings_window: suppress_auto,
        show_crash_loop_notice: notice,
    }
}

fn state(dir: &TempDir) -> CrashState {
    serde_json::from_str(&fs::read_to_string(dir.paths().crashes()).unwrap()).unwrap()
}

fn launch(dir: &TempDir, now: u64, auto: bool) -> StartupDecision {
    CrashGuard::new(dir.paths()).on_startup(now, auto)
}

#[test]
fn third_abnormal_exit_stops_the_automatic_restart() {
    let dir = TempDir::new("loop");
    assert_eq!(launch(&dir, 1_000_000, true), run(true, false));
    assert!(!state(&dir).clean_exit);
    assert_eq!(launch(&dir, 1_010_000, true), run(true, false));
    assert_eq!(launch(&dir, 1_020_000, true), run(true, false));
    assert_eq!(
        launch(&dir, 1_030_000, true),
        StartupDecision::AbortCrashLoopCleanly
    );
    let stopped = state(&dir);
    assert!(stopped.clean_exit && stopped.stopped_due_to_loop);

    assert_eq!(launch(&dir, 1_040_000, false), run(false, true));
    let cleared = state(&dir);
    assert!(!cleared.clean_exit && !cleared.stopped_due_to_loop);
    assert!(cleared.recent_abnormal_exits_ms.is_empty());
}

#[test]
fn a_stopped_loop_is_still_reported_after_the_window_passes() {
    let dir = TempDir::new("late");
    for at in [0, 10, 20, 30] {
        launch(&dir, 1_000_000 + at, true);
    }
    assert!(state(&dir).stopped_due_to_loop);
    assert_eq!(launch(&dir, 9_000_000, false), run(false, true));
}

#[test]
fn clean_shutdown_resets_and_old_exits_are_pruned() {
    let dir = TempDir::new("clean");
    launch(&dir, 1_000_000, false);
    launch(&dir, 1_000_001, false);
    let mut guard = CrashGuard::new(dir.paths());
    assert_eq!(guard.on_startup(1_000_002, false), run(false, false));
    guard.on_clean_shutdown().unwrap();
    let after = state(&dir);
    assert!(after.clean_exit && !after.stopped_due_to_loop);
    assert!(after.recent_abnormal_exits_ms.is_empty());

    let dir = TempDir::new("prune");
    launch(&dir, 1_000_000, true);
    launch(&dir, 1_000_100, true);
    launch(&dir, 1_000_200, true);
    assert_eq!(launch(&dir, 1_700_000, true), run(true, false));
    assert_eq!(state(&dir).recent_abnormal_exits_ms, vec![1_700_000]);
}

#[test]
fn damaged_crash_state_counts_as_a_fresh_start() {
    let dir = TempDir::new("badcrash");
    fs::write(dir.paths().crashes(), "nonsense").unwrap();
    assert_eq!(launch(&dir, 5_000, false), run(false, false));
    assert!(state(&dir).recent_abnormal_exits_ms.is_empty());
}

fn primary(dir: &TempDir) -> InstanceServer {
    match InstanceGuard::acquire(&dir.0).unwrap() {
        AcquireResult::Primary(server) => server,
        AcquireResult::SignaledExisting => panic!("expected to become primary"),
    }
}

#[test]
fn a_second_launch_signals_the_first_even_while_it_sleeps() {
    let dir = TempDir::new("single");
    let server = primary(&dir);
    assert_eq!(server.try_recv(), None);
    let woken = Arc::new(AtomicU32::new(0));
    let counter = Arc::clone(&woken);
    server.set_waker(Box::new(move || {
        counter.fetch_add(1, Ordering::SeqCst);
    }));
    assert!(matches!(
        InstanceGuard::acquire(&dir.0).unwrap(),
        AcquireResult::SignaledExisting
    ));
    assert_eq!(
        server.try_recv(),
        Some(InstanceCommand::OpenSettingsAndSummon)
    );
    assert_eq!(server.try_recv(), None);
    assert_eq!(woken.load(Ordering::SeqCst), 1);
}

#[test]
fn a_wrong_token_is_ignored() {
    let dir = TempDir::new("token");
    let server = primary(&dir);
    let endpoint = fs::read_to_string(dir.paths().instance_endpoint()).unwrap();
    let port: u16 = endpoint.split_whitespace().next().unwrap().parse().unwrap();
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    stream.write_all(b"OPEN_SETTINGS_AND_SUMMON 0\n").unwrap();
    let mut reply = String::new();
    let _ = stream.read_to_string(&mut reply);
    assert_eq!(reply, "");
    assert_eq!(server.try_recv(), None);
}

#[test]
fn stale_endpoints_recover_and_clean_drop_removes_the_file() {
    let dir = TempDir::new("stale");
    fs::write(dir.paths().instance_endpoint(), "9 1234\n").unwrap();
    let server = primary(&dir);
    assert_ne!(
        fs::read_to_string(dir.paths().instance_endpoint()).unwrap(),
        "9 1234\n"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(dir.paths().instance_endpoint())
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    drop(server);
    assert!(!dir.paths().instance_endpoint().exists());
    drop(primary(&dir));
}
