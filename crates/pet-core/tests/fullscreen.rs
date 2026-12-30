mod common;

use common::{main_display, window};
use pet_core::{
    DisplayInfo, FullscreenAction, FullscreenGuard, Rect, WindowSnapshot, WindowsFullscreenSignal,
};
use FullscreenAction::{Hide, PollSingleWindow, Show, StopPolling};

const FULL: Rect = Rect::new(0.0, 0.0, 1500.0, 1000.0);
const BELOW_NOTCH: Rect = Rect::new(0.0, 32.0, 1500.0, 968.0);
const SMALL: Rect = Rect::new(100.0, 100.0, 800.0, 600.0);

fn notched() -> Vec<DisplayInfo> {
    let mut display = main_display();
    display.notch_inset_top = 32.0;
    vec![display]
}

fn app(id: u64, bounds: Rect) -> WindowSnapshot {
    window(id, 0, bounds)
}

fn poll(id: u64) -> FullscreenAction {
    PollSingleWindow {
        window_id: id,
        interval_ms: 1000,
    }
}

#[test]
fn native_fullscreen_hides_once_and_shows_once() {
    let mut guard = FullscreenGuard::new();
    assert!(!guard.is_hidden());
    assert_eq!(guard.on_native_fullscreen_changed(true), vec![Hide]);
    assert_eq!(guard.on_native_fullscreen_changed(true), vec![]);
    assert!(guard.is_hidden());
    assert_eq!(guard.on_native_fullscreen_changed(false), vec![Show]);
}

#[test]
fn windows_signals_use_the_latest_state() {
    let mut guard = FullscreenGuard::new();
    use WindowsFullscreenSignal::{AppBarFullscreen, NotificationState};
    assert_eq!(
        guard.on_windows_fullscreen_signal(AppBarFullscreen(true)),
        vec![Hide]
    );
    assert_eq!(
        guard.on_windows_fullscreen_signal(NotificationState(5)),
        vec![Show]
    );
    for busy in [1, 2, 3, 4] {
        assert_eq!(
            guard.on_windows_fullscreen_signal(NotificationState(busy)),
            vec![Hide],
            "state {busy}"
        );
        assert_eq!(
            guard.on_windows_fullscreen_signal(AppBarFullscreen(false)),
            vec![Show]
        );
    }
    for idle in [5, 6, 7] {
        assert_eq!(
            guard.on_windows_fullscreen_signal(NotificationState(idle)),
            vec![],
            "state {idle}"
        );
    }
}

#[test]
fn hidden_menu_bar_borderless_below_notch_hides_without_polling() {
    let mut guard = FullscreenGuard::new();
    assert_eq!(
        guard.evaluate_borderless_fullscreen(&[app(9, BELOW_NOTCH)], &notched(), false),
        vec![Hide]
    );
    assert_eq!(
        guard.evaluate_borderless_fullscreen(&[app(9, SMALL)], &notched(), true),
        vec![Show]
    );
}

#[test]
fn maximized_window_under_a_visible_menu_bar_is_not_fullscreen() {
    let mut guard = FullscreenGuard::new();
    assert_eq!(
        guard.evaluate_borderless_fullscreen(&[app(9, BELOW_NOTCH)], &notched(), true),
        vec![]
    );
}

#[test]
fn invisible_or_helper_windows_never_trigger_fullscreen() {
    let mut guard = FullscreenGuard::new();
    let mut helper = app(1, FULL);
    helper.is_regular_app = false;
    let mut ghost = app(2, FULL);
    ghost.alpha = 0.0;
    let mut me = app(3, FULL);
    me.is_self = true;
    let mut gone = app(4, FULL);
    gone.is_visible = false;
    assert_eq!(
        guard.evaluate_borderless_fullscreen(&[helper, ghost, me, gone], &notched(), false),
        vec![]
    );
}

#[test]
fn same_app_exit_is_recovered_by_polling_one_window() {
    let mut guard = FullscreenGuard::new();
    assert_eq!(
        guard.evaluate_borderless_fullscreen(&[app(9, FULL)], &notched(), true),
        vec![Hide, poll(9)]
    );
    assert_eq!(
        guard.on_single_window_geometry(9, Some(FULL), &notched()),
        vec![]
    );
    assert_eq!(guard.on_single_window_geometry(8, None, &notched()), vec![]);
    assert_eq!(
        guard.on_single_window_geometry(9, Some(SMALL), &notched()),
        vec![Show, StopPolling]
    );
    assert!(!guard.is_hidden());
}

#[test]
fn vanished_window_also_ends_polling() {
    let mut guard = FullscreenGuard::new();
    guard.evaluate_borderless_fullscreen(&[app(9, FULL)], &notched(), true);
    assert_eq!(
        guard.on_single_window_geometry(9, None, &notched()),
        vec![Show, StopPolling]
    );
}

#[test]
fn a_second_covering_window_is_polled_next() {
    let mut guard = FullscreenGuard::new();
    guard.evaluate_borderless_fullscreen(&[app(9, FULL), app(10, FULL)], &notched(), true);
    assert_eq!(
        guard.on_single_window_geometry(9, None, &notched()),
        vec![poll(10)]
    );
    assert!(guard.is_hidden());
}

#[test]
fn a_notified_cause_suspends_polling() {
    let mut guard = FullscreenGuard::new();
    guard.evaluate_borderless_fullscreen(&[app(9, FULL)], &notched(), true);
    assert_eq!(guard.on_native_fullscreen_changed(true), vec![StopPolling]);
    assert_eq!(guard.on_native_fullscreen_changed(false), vec![poll(9)]);
}

#[test]
fn timed_hide_ending_during_fullscreen_stays_hidden() {
    let mut guard = FullscreenGuard::new();
    assert_eq!(guard.start_timed_hide(Some(5_000)), vec![Hide]);
    assert_eq!(guard.on_native_fullscreen_changed(true), vec![]);
    assert_eq!(guard.on_clock(5_000), vec![]);
    assert!(guard.is_hidden());
    assert_eq!(guard.on_native_fullscreen_changed(false), vec![Show]);
}

#[test]
fn timed_hide_expires_on_time_and_open_ended_hide_waits_for_summon() {
    let mut guard = FullscreenGuard::new();
    guard.start_timed_hide(Some(5_000));
    assert_eq!(guard.on_clock(4_999), vec![]);
    assert_eq!(guard.on_clock(5_000), vec![Show]);
    assert_eq!(guard.start_timed_hide(None), vec![Hide]);
    assert_eq!(guard.on_clock(u64::MAX), vec![]);
    assert_eq!(guard.end_timed_hide(), vec![Show]);
}

#[test]
fn polling_starts_only_once_the_timed_hide_is_over() {
    let mut guard = FullscreenGuard::new();
    guard.start_timed_hide(Some(5_000));
    assert_eq!(
        guard.evaluate_borderless_fullscreen(&[app(9, FULL)], &notched(), true),
        vec![]
    );
    assert_eq!(guard.on_clock(6_000), vec![poll(9)]);
}
