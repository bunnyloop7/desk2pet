use serde::{Deserialize, Serialize};

pub const FOCUS_25_MIN_MS: u64 = 25 * 60_000;
pub const FOCUS_50_MIN_MS: u64 = 50 * 60_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FocusCommand {
    Start(u64),
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FocusStatus {
    pub remaining_ms: u64,
    pub total_ms: u64,
    pub paused: bool,
}

#[derive(Clone, Copy, Debug)]
struct ActiveFocus {
    remaining_ms: u64,
    total_ms: u64,
    last_mono_ms: u64,
    paused: bool,
}

#[derive(Clone, Debug, Default)]
pub struct FocusTimer {
    active: Option<ActiveFocus>,
}

impl FocusTimer {
    pub fn start(&mut self, duration_ms: u64, now_ms: u64) {
        if duration_ms == 0 {
            self.active = None;
            return;
        }
        self.active = Some(ActiveFocus {
            remaining_ms: duration_ms,
            total_ms: duration_ms,
            last_mono_ms: now_ms,
            paused: false,
        });
    }

    pub fn cancel(&mut self) {
        self.active = None;
    }

    pub fn status(&self) -> Option<FocusStatus> {
        self.active.map(|f| FocusStatus {
            remaining_ms: f.remaining_ms,
            total_ms: f.total_ms,
            paused: f.paused,
        })
    }

    pub fn next_wake_ms(&self, now_ms: u64) -> Option<u64> {
        let active = self.active?;
        (!active.paused).then(|| now_ms.saturating_add(active.remaining_ms))
    }

    pub fn tick(
        &mut self,
        now_ms: u64,
        paused_by_fullscreen: bool,
        resumed_from_sleep: bool,
    ) -> bool {
        let Some(active) = self.active.as_mut() else {
            return false;
        };
        if resumed_from_sleep {
            active.last_mono_ms = now_ms;
            active.paused = paused_by_fullscreen;
            return false;
        }
        if paused_by_fullscreen {
            active.last_mono_ms = now_ms;
            active.paused = true;
            return false;
        }
        active.paused = false;
        let elapsed = now_ms.saturating_sub(active.last_mono_ms);
        active.last_mono_ms = now_ms;
        active.remaining_ms = active.remaining_ms.saturating_sub(elapsed);
        if active.remaining_ms == 0 {
            self.active = None;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_timer_pauses_on_sleep_and_fullscreen_and_completes_once() {
        let mut timer = FocusTimer::default();
        timer.start(60_000, 1_000);
        assert_eq!(timer.next_wake_ms(1_000), Some(61_000));
        assert!(!timer.tick(21_000, false, false));
        assert_eq!(timer.status().unwrap().remaining_ms, 40_000);

        // Sleep jump of 5 minutes must NOT drain remaining focus time.
        assert!(!timer.tick(321_000, false, true));
        assert_eq!(timer.status().unwrap().remaining_ms, 40_000);

        // Fullscreen pauses countdown cleanly.
        assert!(!timer.tick(341_000, true, false));
        assert!(timer.status().unwrap().paused);
        assert_eq!(timer.status().unwrap().remaining_ms, 40_000);
        assert_eq!(timer.next_wake_ms(341_000), None);

        // Resuming from fullscreen continues from remaining 40s.
        assert!(!timer.tick(361_000, false, false));
        assert!(!timer.status().unwrap().paused);
        assert_eq!(timer.status().unwrap().remaining_ms, 20_000);
        assert!(timer.tick(381_000, false, false));
        assert!(timer.status().is_none());
        assert!(!timer.tick(390_000, false, false));
    }
}
