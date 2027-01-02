use serde::{Deserialize, Serialize};

use crate::geometry::{DisplayInfo, Rect};
use crate::windows::{occludes, WindowSnapshot};

const COVER_TOLERANCE: f32 = 2.0;
const BUSY_NOTIFICATION_STATES: std::ops::RangeInclusive<i32> = 1..=4;

pub const POLL_INTERVAL_MS: u32 = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum FullscreenAction {
    Hide,
    Show,
    PollSingleWindow { window_id: u64, interval_ms: u32 },
    StopPolling,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowsFullscreenSignal {
    AppBarFullscreen(bool),
    NotificationState(i32),
}

#[derive(Clone, Copy, Debug)]
struct TimedHide {
    until_ms: Option<u64>,
}

#[derive(Clone, Debug, Default)]
pub struct FullscreenGuard {
    native: bool,
    windows_signal: bool,
    borderless: Vec<u64>,
    menu_bar_visible: bool,
    timed_hide: Option<TimedHide>,
    hidden: bool,
    polling: Option<u64>,
}

fn covers_display(bounds: &Rect, displays: &[DisplayInfo], menu_bar_visible: bool) -> bool {
    displays.iter().any(|display| {
        let frame = display.frame;
        let top_limit = if menu_bar_visible {
            frame.top()
        } else {
            frame.top() + display.notch_inset_top
        };
        bounds.top() <= top_limit + COVER_TOLERANCE
            && bounds.left() <= frame.left() + COVER_TOLERANCE
            && bounds.right() >= frame.right() - COVER_TOLERANCE
            && bounds.bottom() >= frame.bottom() - COVER_TOLERANCE
    })
}

impl FullscreenGuard {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_hidden(&self) -> bool {
        self.hidden
    }

    pub fn is_fullscreen_active(&self) -> bool {
        self.native || self.windows_signal || !self.borderless.is_empty()
    }

    pub fn timed_hide_until(&self) -> Option<u64> {
        self.timed_hide.and_then(|hide| hide.until_ms)
    }

    pub fn on_native_fullscreen_changed(&mut self, active: bool) -> Vec<FullscreenAction> {
        self.native = active;
        self.reconcile()
    }

    pub fn on_windows_fullscreen_signal(
        &mut self,
        signal: WindowsFullscreenSignal,
    ) -> Vec<FullscreenAction> {
        self.windows_signal = match signal {
            WindowsFullscreenSignal::AppBarFullscreen(active) => active,
            WindowsFullscreenSignal::NotificationState(state) => {
                BUSY_NOTIFICATION_STATES.contains(&state)
            }
        };
        self.reconcile()
    }

    pub fn evaluate_borderless_fullscreen(
        &mut self,
        windows: &[WindowSnapshot],
        displays: &[DisplayInfo],
        menu_bar_visible: bool,
    ) -> Vec<FullscreenAction> {
        self.menu_bar_visible = menu_bar_visible;
        self.borderless = windows
            .iter()
            .filter(|w| occludes(w) && w.is_regular_app)
            .filter(|w| covers_display(&w.bounds, displays, menu_bar_visible))
            .map(|w| w.id)
            .collect();
        self.reconcile()
    }

    pub fn on_single_window_geometry(
        &mut self,
        window_id: u64,
        bounds: Option<Rect>,
        displays: &[DisplayInfo],
    ) -> Vec<FullscreenAction> {
        let still_covering =
            bounds.is_some_and(|b| covers_display(&b, displays, self.menu_bar_visible));
        if self.polling != Some(window_id) || still_covering {
            return Vec::new();
        }
        self.borderless.retain(|&id| id != window_id);
        self.reconcile()
    }

    pub fn start_timed_hide(&mut self, until_ms: Option<u64>) -> Vec<FullscreenAction> {
        self.timed_hide = Some(TimedHide { until_ms });
        self.reconcile()
    }

    pub fn end_timed_hide(&mut self) -> Vec<FullscreenAction> {
        self.timed_hide = None;
        self.reconcile()
    }

    pub fn on_clock(&mut self, now_ms: u64) -> Vec<FullscreenAction> {
        let expired = self
            .timed_hide
            .and_then(|hide| hide.until_ms)
            .is_some_and(|until| now_ms >= until);
        if expired {
            self.timed_hide = None;
        }
        self.reconcile()
    }

    fn reconcile(&mut self) -> Vec<FullscreenAction> {
        let notified = self.native || self.windows_signal || self.timed_hide.is_some();
        let hidden = notified || !self.borderless.is_empty();
        let polling = self
            .borderless
            .first()
            .copied()
            .filter(|_| !notified && self.menu_bar_visible);
        let mut actions = Vec::new();
        if hidden != self.hidden {
            actions.push(if hidden {
                FullscreenAction::Hide
            } else {
                FullscreenAction::Show
            });
        }
        if polling != self.polling {
            actions.push(match polling {
                Some(window_id) => FullscreenAction::PollSingleWindow {
                    window_id,
                    interval_ms: POLL_INTERVAL_MS,
                },
                None => FullscreenAction::StopPolling,
            });
        }
        self.hidden = hidden;
        self.polling = polling;
        actions
    }
}
