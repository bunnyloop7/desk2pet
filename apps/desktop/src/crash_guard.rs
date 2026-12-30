use std::fs;
use std::io;

use serde::{Deserialize, Serialize};

use crate::fsio;
use crate::paths::AppPaths;

pub const CRASH_WINDOW_MS: u64 = 600_000;
pub const CRASH_LIMIT: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CrashState {
    pub clean_exit: bool,
    pub recent_abnormal_exits_ms: Vec<u64>,
    pub stopped_due_to_loop: bool,
}

impl Default for CrashState {
    fn default() -> Self {
        Self {
            clean_exit: true,
            recent_abnormal_exits_ms: Vec::new(),
            stopped_due_to_loop: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartupDecision {
    Run {
        suppress_onboarding: bool,
        suppress_settings_window: bool,
        show_crash_loop_notice: bool,
    },
    AbortCrashLoopCleanly,
}

#[derive(Debug)]
pub struct CrashGuard {
    paths: AppPaths,
    state: CrashState,
    save_failed: bool,
}

impl CrashGuard {
    pub fn new(paths: AppPaths) -> Self {
        let state = fs::read(paths.crashes())
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self {
            paths,
            state,
            save_failed: false,
        }
    }

    pub fn save_failed(&self) -> bool {
        self.save_failed
    }

    pub fn on_startup(
        &mut self,
        now_unix_ms: u64,
        launched_automatically: bool,
    ) -> StartupDecision {
        let exits = &mut self.state.recent_abnormal_exits_ms;
        exits.retain(|&at| {
            now_unix_ms
                .checked_sub(at)
                .is_some_and(|age| age <= CRASH_WINDOW_MS)
        });
        if !self.state.clean_exit {
            exits.push(now_unix_ms);
        }
        let looping = exits.len() >= CRASH_LIMIT;
        if looping && launched_automatically {
            self.state.stopped_due_to_loop = true;
            self.state.clean_exit = true;
            self.save_failed = self.save().is_err();
            return StartupDecision::AbortCrashLoopCleanly;
        }
        let show_crash_loop_notice = looping || self.state.stopped_due_to_loop;
        if show_crash_loop_notice {
            self.state.recent_abnormal_exits_ms.clear();
            self.state.stopped_due_to_loop = false;
        }
        self.state.clean_exit = false;
        self.save_failed = self.save().is_err();
        StartupDecision::Run {
            suppress_onboarding: launched_automatically,
            suppress_settings_window: launched_automatically,
            show_crash_loop_notice,
        }
    }

    pub fn on_clean_shutdown(&mut self) -> io::Result<()> {
        self.state = CrashState::default();
        self.save()
    }

    fn save(&self) -> io::Result<()> {
        fs::create_dir_all(self.paths.dir())?;
        let target = self.paths.crashes();
        let temp = target.with_extension("json.tmp");
        fsio::write_synced(&temp, &serde_json::to_vec(&self.state)?)?;
        fsio::replace(&temp, &target)
    }
}
