#![cfg_attr(
    all(windows, feature = "desktop-bundle"),
    windows_subsystem = "windows"
)]

use std::process::ExitCode;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use pet_core::{DisplayInfo, Rect};
use pet_desktop::backend::host_convention;
use pet_desktop::host::{DesktopHost, HostClock, Startup};
use pet_desktop::instance::{AcquireResult, InstanceGuard};
use pet_desktop::mock::MockBackend;
use pet_desktop::paths::AppPaths;
use pet_desktop::store::SettingsStore;

const HELP: &str = "pet-desktop: desk2pet desktop host

Usage: pet-desktop <OPTION>

  --help          Show this help
  --version       Show the version
  --print-paths   Show where local data is stored
  --check-config  Load the settings without changing them
  --smoke-mock    Run the host against an in-memory backend in a temporary folder
  --smoke-native [SECONDS]
                  Run the native window host in a temporary folder, then exit (default 2)
  --run           Show the pet (also the default without an option)
  --autostart     Start silently at login (suppresses onboarding & settings popup)

The native window mode is available on macOS and Windows.";

const DEFAULT_SMOKE_SECONDS: u64 = 2;
const MAX_SMOKE_SECONDS: u64 = 3_600;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["--help"] => {
            println!("{HELP}");
            Ok(())
        }
        ["--version"] => {
            println!("pet-desktop {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        ["--print-paths"] => data_paths().map(|paths| print_paths(&paths)),
        ["--check-config"] => data_paths().map(|paths| check_config(&paths)),
        ["--smoke-mock"] => smoke_mock(),
        ["--smoke-native"] => native::smoke(Duration::from_secs(DEFAULT_SMOKE_SECONDS)),
        ["--smoke-native", seconds] => match smoke_duration(seconds) {
            Some(duration) => native::smoke(duration),
            None => return usage(),
        },
        [] | ["--run"] => native::run(false),
        ["--autostart"] => native::run(true),
        _ => return usage(),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn usage() -> ExitCode {
    eprintln!("{HELP}");
    ExitCode::from(2)
}

fn smoke_duration(seconds: &str) -> Option<Duration> {
    let seconds = seconds.parse().ok()?;
    (1..=MAX_SMOKE_SECONDS)
        .contains(&seconds)
        .then(|| Duration::from_secs(seconds))
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
mod native {
    use std::time::Duration;

    use pet_desktop::native;
    #[cfg(target_os = "macos")]
    use pet_desktop::platform_macos::MacBackend as Backend;
    #[cfg(target_os = "windows")]
    use pet_desktop::platform_windows::WindowsBackend as Backend;

    pub fn run(autostart: bool) -> Result<(), String> {
        native::run_with_mode(Backend::new, super::data_paths()?, autostart)
    }

    pub fn smoke(duration: Duration) -> Result<(), String> {
        let report = native::smoke(Backend::new, duration)?;
        if report.pet_buttons != pet_render::PetLook::ALL.len() {
            return Err("the pet picker was unavailable".into());
        }
        let json = serde_json::to_string(&report).map_err(|error| error.to_string())?;
        println!("{json}");
        Ok(())
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod native {
    use std::time::Duration;

    const UNSUPPORTED: &str =
        "the native window mode is available on macOS and Windows only; try --smoke-mock";

    pub fn run(_autostart: bool) -> Result<(), String> {
        println!("{UNSUPPORTED}");
        Ok(())
    }

    pub fn smoke(_duration: Duration) -> Result<(), String> {
        Err(UNSUPPORTED.to_string())
    }
}

fn data_paths() -> Result<AppPaths, String> {
    AppPaths::from_env().ok_or_else(|| "no local data folder; set DESK2PET_DATA_DIR".to_string())
}

fn print_paths(paths: &AppPaths) {
    for (name, path) in [
        ("data", paths.dir().to_path_buf()),
        ("settings", paths.settings()),
        ("settings backup", paths.settings_backup()),
        ("crash state", paths.crashes()),
        ("instance lock", paths.instance_lock()),
        ("instance endpoint", paths.instance_endpoint()),
    ] {
        println!("{name}: {}", path.display());
    }
}

fn check_config(paths: &AppPaths) {
    let (settings, origin) = SettingsStore::new(paths.clone(), host_convention()).load();
    println!("origin: {origin:?}");
    println!("locale: {:?}", settings.locale);
    println!("size_px: {}", settings.pet.size_px);
    println!("summon_shortcut: {:?}", settings.summon_shortcut);
    println!("hide_shortcut: {:?}", settings.hide_shortcut);
    println!(
        "timed_hide_until_unix_ms: {:?}",
        settings.timed_hide_until_unix_ms
    );
}

fn smoke_mock() -> Result<(), String> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("desk2pet-smoke-{}-{nanos}", std::process::id()));
    let result = run_smoke(AppPaths::at(dir.clone()), (nanos / 1_000_000) as u64);
    let removed = std::fs::remove_dir_all(&dir).map_err(|error| error.to_string());
    result.and(removed)
}

fn run_smoke(paths: AppPaths, unix_ms: u64) -> Result<(), String> {
    let fail = |error: std::io::Error| error.to_string();
    let AcquireResult::Primary(server) = InstanceGuard::acquire(paths.dir()).map_err(fail)? else {
        return Err("a fresh folder already had a running instance".to_string());
    };
    let mut backend = MockBackend::new(host_convention());
    backend.displays = vec![DisplayInfo {
        display_id: "smoke".to_string(),
        frame: Rect::new(0.0, 0.0, 1500.0, 1000.0),
        work_area: Rect::new(0.0, 30.0, 1500.0, 920.0),
        dock_rect: None,
        scale_factor: 2.0,
        refresh_hz: 60.0,
        is_primary: true,
        notch_inset_top: 0.0,
    }];
    let mut clock = HostClock {
        mono_ms: 1_000,
        unix_ms,
        utc_offset_minutes: 0,
    };
    let Startup::Running(mut host) =
        DesktopHost::start(paths.clone(), backend, Some(server), false, clock)
    else {
        return Err("a fresh folder reported a crash loop".to_string());
    };
    let mut ticks = 0;
    while clock.mono_ms < 61_000 {
        let tick = host.tick(clock);
        ticks += 1;
        let next = tick.next_wake_ms.ok_or("the host stopped scheduling")?;
        let elapsed = next.saturating_sub(clock.mono_ms).max(1);
        clock.mono_ms += elapsed;
        clock.unix_ms += elapsed;
    }
    let second = InstanceGuard::acquire(paths.dir()).map_err(fail)?;
    if !matches!(second, AcquireResult::SignaledExisting) {
        return Err("a second launch created another instance".to_string());
    }
    let tick = host.tick(clock);
    if !tick.visible || host.backend().settings_opened != 1 {
        return Err("a second launch did not summon the pet".to_string());
    }
    let parts = host
        .backend()
        .last_frame
        .as_ref()
        .map_or(0, |frame| frame.parts.len());
    if parts == 0 {
        return Err("no frame was drawn".to_string());
    }
    host.shutdown().map_err(fail)?;
    println!("smoke-mock ok: {ticks} wakes in 60 s simulated, {parts} parts, relaunch summoned");
    Ok(())
}
