use serde_json::Value;

#[cfg(target_os = "macos")]
use crate::macos as platform;
#[cfg(target_os = "windows")]
use crate::windows_probe as platform;

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub use live::{fullscreen_probe, snapshot, Capture};

#[cfg(not(target_os = "windows"))]
fn unsupported(command: &str) -> Value {
    serde_json::json!({
        "command": command,
        "platform": std::env::consts::OS,
        "status": "platform_unsupported",
    })
}

#[cfg(target_os = "windows")]
pub fn windows_m0_check() -> Result<Value, String> {
    platform::m0_check()
}

#[cfg(not(target_os = "windows"))]
pub fn windows_m0_check() -> Result<Value, String> {
    Ok(unsupported("windows-m0-check"))
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn snapshot() -> Result<Value, String> {
    Ok(unsupported("snapshot"))
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn fullscreen_probe(_iterations: usize) -> Result<Value, String> {
    Ok(unsupported("fullscreen-probe"))
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
mod live {
    use std::time::Instant;

    use pet_core::{
        build_perch_surfaces, filter_perch_windows, occludes, DisplayInfo, DockSource,
        FullscreenGuard, PerchConfig, PlatformConvention, WindowSnapshot,
    };
    use serde_json::{json, Value};

    use super::platform;

    const PET_WIDTH: f32 = 128.0;
    const PET_STANDING_HEIGHT: f32 = 128.0;
    const PET_LOAF_HEIGHT: f32 = 72.0;
    const LOOKUP_BUDGET_MS: f64 = 0.5;

    pub struct Capture {
        pub displays: Vec<DisplayInfo>,
        pub windows: Vec<WindowSnapshot>,
        pub dock_source: Option<DockSource>,
        pub menu_bar_visible: bool,
    }

    fn convention() -> PlatformConvention {
        if cfg!(target_os = "windows") {
            PlatformConvention::Windows
        } else {
            PlatformConvention::MacOs
        }
    }

    fn elapsed_ms(start: Instant) -> f64 {
        start.elapsed().as_secs_f64() * 1000.0
    }

    pub fn snapshot() -> Result<Value, String> {
        let start = Instant::now();
        let capture = platform::capture()?;
        let config = PerchConfig::new(
            PET_WIDTH,
            PET_STANDING_HEIGHT,
            PET_LOAF_HEIGHT,
            convention(),
        );
        let surfaces = build_perch_surfaces(&capture.windows, &capture.displays, &[], &config);
        let filtered = filter_perch_windows(&capture.windows, &[]);
        let elapsed = elapsed_ms(start);
        let windows: Vec<Value> = filtered
            .iter()
            .map(|w| {
                json!({
                    "id": w.id,
                    "owner_name": w.owner_name,
                    "bounds": w.bounds,
                    "z_order": w.z_order,
                })
            })
            .collect();
        Ok(json!({
            "command": "snapshot",
            "platform": std::env::consts::OS,
            "status": "ok",
            "elapsed_ms": elapsed,
            "raw_window_count": capture.windows.len(),
            "occluder_count": capture.windows.iter().filter(|w| occludes(w)).count(),
            "filtered_window_count": filtered.len(),
            "surface_count": surfaces.len(),
            "dock_rect": capture.displays.iter().find_map(|d| d.dock_rect),
            "dock_source": capture.dock_source,
            "menu_bar_visible": capture.menu_bar_visible,
            "displays": capture.displays,
            "windows": windows,
            "surfaces": surfaces,
        }))
    }

    fn benchmark(window: &WindowSnapshot, iterations: usize) -> Value {
        let mut samples = Vec::with_capacity(iterations);
        let mut missed = 0;
        for _ in 0..iterations {
            let start = Instant::now();
            let bounds = platform::window_bounds(window.id);
            samples.push(elapsed_ms(start));
            missed += usize::from(bounds.is_none());
        }
        samples.sort_by(f64::total_cmp);
        let middle = samples.len() / 2;
        let median = if samples.len().is_multiple_of(2) {
            (samples[middle - 1] + samples[middle]) / 2.0
        } else {
            samples[middle]
        };
        let p95 = samples[(samples.len() * 95).div_ceil(100) - 1];
        json!({
            "window_id": window.id,
            "owner_name": window.owner_name,
            "iterations": iterations,
            "median_ms": median,
            "p95_ms": p95,
            "max_ms": samples[samples.len() - 1],
            "missed_lookups": missed,
            "budget_ms": LOOKUP_BUDGET_MS,
            "within_budget": p95 < LOOKUP_BUDGET_MS,
        })
    }

    pub fn fullscreen_probe(iterations: usize) -> Result<Value, String> {
        let start = Instant::now();
        let capture = platform::capture()?;
        let mut guard = FullscreenGuard::new();
        #[cfg(target_os = "macos")]
        let (actions, notification_state) = (
            guard.evaluate_borderless_fullscreen(
                &capture.windows,
                &capture.displays,
                capture.menu_bar_visible,
            ),
            None::<i32>,
        );
        #[cfg(target_os = "windows")]
        let (actions, notification_state) = {
            let state = platform::notification_state()?;
            let signal = pet_core::WindowsFullscreenSignal::NotificationState(state);
            (guard.on_windows_fullscreen_signal(signal), Some(state))
        };
        let evaluation = elapsed_ms(start);
        let target = capture
            .windows
            .iter()
            .find(|w| occludes(w) && w.is_regular_app)
            .or_else(|| capture.windows.iter().find(|w| w.is_visible));
        Ok(json!({
            "command": "fullscreen-probe",
            "platform": std::env::consts::OS,
            "status": "ok",
            "evaluation_ms": evaluation,
            "hidden": guard.is_hidden(),
            "menu_bar_visible": capture.menu_bar_visible,
            "notification_state": notification_state,
            "actions": actions,
            "benchmark": target.map(|w| benchmark(w, iterations)),
        }))
    }
}
