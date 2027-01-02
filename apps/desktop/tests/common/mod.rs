#![allow(dead_code)]

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use pet_core::{DisplayInfo, PlatformConvention, Rect, WindowSnapshot};
use pet_desktop::backend::{MenuAction, PlatformEvent};
use pet_desktop::host::{DesktopHost, HostClock, HostTick, Startup};
use pet_desktop::instance::InstanceServer;
use pet_desktop::mock::MockBackend;
use pet_desktop::paths::AppPaths;
use pet_desktop::store::{AppSettings, SettingsStore};

pub const UNIX_BASE_MS: u64 = 1_800_000_000_000;
pub const MINUTE_MS: u64 = 60_000;

pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new(label: &str) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "desk2pet-test-{label}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    pub fn paths(&self) -> AppPaths {
        AppPaths::at(self.0.clone())
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn mock(platform: PlatformConvention) -> MockBackend {
    let mut backend = MockBackend::new(platform);
    backend.displays = vec![DisplayInfo {
        display_id: "main".to_string(),
        frame: Rect::new(0.0, 0.0, 1500.0, 1000.0),
        work_area: Rect::new(0.0, 30.0, 1500.0, 920.0),
        dock_rect: None,
        scale_factor: 2.0,
        refresh_hz: 60.0,
        is_primary: true,
        notch_inset_top: 0.0,
    }];
    backend.cursor.pos = pet_core::Point::new(20.0, 60.0);
    backend
}

pub fn window(id: u64, owner: &str, bounds: Rect) -> WindowSnapshot {
    WindowSnapshot {
        id,
        owner_name: owner.to_string(),
        bounds,
        z_order: 0,
        is_visible: true,
        is_minimized: false,
        is_maximized: false,
        is_transparent: false,
        alpha: 1.0,
        is_click_through: false,
        is_on_current_desktop: true,
        is_self: false,
        is_regular_app: true,
        is_cloaked: false,
        is_box: false,
        parent_window_id: None,
    }
}

pub const TEST_SEED: u64 = 11;

pub fn seed_settings(dir: &TempDir, platform: PlatformConvention) {
    if dir.paths().settings().exists() {
        return;
    }
    let mut settings = AppSettings::for_platform(platform);
    settings.pet_seed = TEST_SEED;
    SettingsStore::new(dir.paths(), platform)
        .save(&settings)
        .unwrap();
}

pub struct Rig {
    pub host: Box<DesktopHost<MockBackend>>,
    pub mono_ms: u64,
    pub unix_ms: u64,
}

impl Rig {
    pub fn start(dir: &TempDir, backend: MockBackend) -> Self {
        seed_settings(dir, backend.convention);
        Self::start_at(dir, backend, None, UNIX_BASE_MS)
    }

    pub fn start_at(
        dir: &TempDir,
        backend: MockBackend,
        instance: Option<InstanceServer>,
        unix_ms: u64,
    ) -> Self {
        let clock = HostClock {
            mono_ms: 1_000,
            unix_ms,
            utc_offset_minutes: 540,
        };
        match DesktopHost::start(dir.paths(), backend, instance, false, clock) {
            Startup::Running(host) => Self {
                host,
                mono_ms: 1_000,
                unix_ms,
            },
            Startup::CrashLoopStopped => panic!("unexpected crash loop stop"),
        }
    }

    pub fn clock(&self) -> HostClock {
        HostClock {
            mono_ms: self.mono_ms,
            unix_ms: self.unix_ms,
            utc_offset_minutes: 540,
        }
    }

    pub fn tick(&mut self, ms: u64) -> HostTick {
        self.mono_ms += ms;
        self.unix_ms += ms;
        let clock = self.clock();
        self.host.tick(clock)
    }

    pub fn run(&mut self, total_ms: u64) {
        for _ in 0..total_ms / 16 {
            self.tick(16);
        }
    }

    pub fn send(&mut self, event: PlatformEvent) -> HostTick {
        self.host.backend_mut().events.push(event);
        self.tick(16)
    }

    pub fn menu(&mut self, action: MenuAction) -> HostTick {
        self.send(PlatformEvent::MenuAction(action))
    }
}
