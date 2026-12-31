mod common;

use std::collections::BTreeMap;

use common::{main_display, window, Sim};
use pet_core::{
    circadian_bias, ActionKind, GrabZone, InputEvent, InterruptPriority, Liveliness, PetCommand,
    PetConfig, PetEngine, PetInput, Point, Rect, Rng64, ShellRequest, TrackedWindowEvent, BLEND_MS,
};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Interrupt {
    Hide,
    Hold,
    Summon,
    Startle,
}

fn is_hold_kind(action: ActionKind) -> bool {
    use ActionKind::*;
    matches!(
        action,
        GrabStart | HoldScruff | HoldArmpits | HoldBelly | HoldBottom | Squirm | Fly
    )
}

#[test]
fn action_set_and_priorities_are_complete() {
    let mut unique = ActionKind::ALL.to_vec();
    unique.dedup();
    assert_eq!(unique.len(), 25);
    use InterruptPriority::*;
    assert!(Hide > Hold && Hold > FallStartle && FallStartle > Summon);
    assert!(Summon > Lure && Lure > Autonomous);
}

#[test]
fn every_action_survives_every_interrupt() {
    let mut checked = 0;
    for action in ActionKind::ALL {
        for interrupt in [
            Interrupt::Hide,
            Interrupt::Hold,
            Interrupt::Summon,
            Interrupt::Startle,
        ] {
            let mut sim = Sim::new(21, PetConfig::default());
            sim.engine
                .perch_on(&window(5, 0, Rect::new(300.0, 500.0, 800.0, 300.0)));
            sim.run(400);
            if is_hold_kind(action) && action != ActionKind::Fly {
                sim.input.primary_down = true;
            }
            assert!(sim.engine.play(action), "{action:?}");
            sim.run(48);
            assert_eq!(sim.out.action, action, "{interrupt:?}");
            let priority = sim.out.priority;
            let held = sim.out.hold.is_some();
            let mut before_lift = action;
            match interrupt {
                Interrupt::Hide => {
                    sim.input.hide = true;
                    sim.tick(16);
                }
                Interrupt::Hold if held => {
                    sim.input.events.push(InputEvent::PrimaryDown);
                    sim.tick(16);
                }
                Interrupt::Hold => {
                    let at = sim.zone_point(GrabZone::Bottom);
                    sim.press(at);
                    before_lift = sim.out.action;
                    sim.input.cursor = Point::new(at.x + 10.0, at.y - 2.0);
                    sim.tick(16);
                }
                Interrupt::Summon => {
                    sim.input.summon = true;
                    sim.input.cursor = Point::new(100.0, 500.0);
                    sim.tick(16);
                }
                Interrupt::Startle => {
                    sim.input.window_events.push(TrackedWindowEvent::Closed);
                    sim.tick(16);
                }
            }
            let out = &sim.out;
            let label = format!("{action:?} by {interrupt:?} -> {:?}", out.action);
            assert!(
                out.position.x.is_finite() && out.position.y.is_finite(),
                "{label}"
            );
            let blends_from_interrupted = out.blend.is_some_and(|b| {
                b.from_action == action
                    && b.to_action == out.action
                    && b.duration_ms == BLEND_MS
                    && (0.0..=1.0).contains(&b.weight())
                    && (0.0..=1.0).contains(&b.from_phase)
            });
            match interrupt {
                Interrupt::Hide => {
                    assert!(!out.visible && !out.input_window_enabled, "{label}");
                    assert_eq!(out.priority, InterruptPriority::Hide, "{label}");
                    assert_eq!(out.next_wake_ms, None, "{label}");
                    assert!(out.hold.is_none() && blends_from_interrupted, "{label}");
                }
                Interrupt::Hold if !held => {
                    assert_eq!(out.action, ActionKind::GrabStart, "{label}");
                    assert_eq!(out.priority, InterruptPriority::Hold, "{label}");
                    let blend = out.blend.expect("blend");
                    assert_eq!(blend.from_action, before_lift, "{label}");
                    assert_eq!(blend.to_action, ActionKind::GrabStart, "{label}");
                    assert_eq!(blend.duration_ms, BLEND_MS, "{label}");
                }
                Interrupt::Hold => {
                    assert_eq!(out.action, action, "{label}");
                    assert_eq!(out.priority, InterruptPriority::Hold, "{label}");
                }
                Interrupt::Summon if priority > InterruptPriority::Summon => {
                    assert_eq!(out.action, action, "{label}");
                    assert_eq!(out.priority, priority, "{label}");
                }
                Interrupt::Summon => {
                    assert_eq!(out.action, ActionKind::Run, "{label}");
                    assert_eq!(out.priority, InterruptPriority::Summon, "{label}");
                    assert!(blends_from_interrupted, "{label}");
                }
                Interrupt::Startle if priority > InterruptPriority::FallStartle => {
                    assert_eq!(out.action, action, "{label}");
                }
                Interrupt::Startle => {
                    assert_eq!(out.action, ActionKind::Startle, "{label}");
                    assert_eq!(out.priority, InterruptPriority::FallStartle, "{label}");
                    assert!(blends_from_interrupted, "{label}");
                }
            }
            sim.input.primary_down = false;
            sim.input.shift_down = false;
            if interrupt == Interrupt::Hide {
                sim.input.summon = true;
                sim.tick(16);
                assert!(sim.out.visible, "{label}");
            }
            sim.run(6_000);
            assert!(sim.out.hold.is_none(), "{label}");
            assert!((0.0..=1500.0).contains(&sim.out.position.x), "{label}");
            assert!((0.0..=1000.0).contains(&sim.out.position.y), "{label}");
            checked += 1;
        }
    }
    println!("interrupt cases: {checked}");
    assert_eq!(checked, 100);
}

#[test]
fn blend_weight_runs_over_150ms() {
    let mut sim = Sim::new(3, PetConfig::default());
    sim.engine.play(ActionKind::Loaf);
    sim.tick(16);
    let start = sim.out.blend.unwrap();
    sim.tick(75);
    let middle = sim.out.blend.unwrap();
    assert!(start.weight() < middle.weight() && middle.weight() < 1.0);
    sim.tick(80);
    assert!(sim.out.blend.is_none());
}

#[derive(Default)]
struct Week {
    decisions: BTreeMap<(u8, ActionKind), u32>,
    time_ms: BTreeMap<(u8, ActionKind), u64>,
    duplicates: u32,
    worst_move: f64,
    worst_micro: f64,
    bursts: Vec<u64>,
    total_decisions: u32,
    moved_ms: u64,
}

const HOUR: u64 = 3_600_000;

fn worst_hour(intervals: &[(u64, u64)]) -> f64 {
    let mut worst = 0;
    let mut first = 0;
    let mut sum = 0;
    for &(start, end) in intervals {
        sum += end - start;
        let window_start = end.saturating_sub(HOUR);
        while intervals[first].1 <= window_start {
            sum -= intervals[first].1 - intervals[first].0;
            first += 1;
        }
        worst = worst.max(sum - window_start.saturating_sub(intervals[first].0));
    }
    worst as f64 / HOUR as f64
}

fn is_movement(action: ActionKind) -> bool {
    use ActionKind::*;
    matches!(action, Walk | Run | Jump | Land | Climb | Splat)
}

fn simulate_week(seed: u64, config: PetConfig) -> Week {
    let mut engine = PetEngine::new(seed, config, vec![main_display()]);
    let windows = vec![window(8, 0, Rect::new(200.0, 420.0, 900.0, 300.0))];
    let mut input = PetInput {
        cursor: Point::new(-5_000.0, -5_000.0),
        ..PetInput::default()
    };
    let mut week = Week::default();
    let (mut moves, mut micros) = (Vec::new(), Vec::new());
    let mut last_decision = None;
    let mut burst_start = None;
    while input.now_ms < 168 * HOUR {
        input.local_hour = (input.now_ms / HOUR % 24) as u8;
        let out = engine.step(&input);
        input.windows = None;
        let wake = out.next_wake_ms.expect("visible pet schedules a wake");
        assert!(wake > input.now_ms);
        if let Some(choice) = out.decision {
            week.total_decisions += 1;
            *week
                .decisions
                .entry((input.local_hour, choice))
                .or_default() += 1;
            let repeatable = matches!(choice, ActionKind::Sleep | ActionKind::Sit);
            week.duplicates += u32::from(last_decision == Some(choice) && !repeatable);
            last_decision = Some(choice);
        }
        let span = wake - input.now_ms;
        *week
            .time_ms
            .entry((input.local_hour, out.action))
            .or_default() += span;
        if is_movement(out.action) && out.priority == InterruptPriority::Autonomous {
            moves.push((input.now_ms, wake));
            week.moved_ms += span;
        }
        match (out.overlay.active, burst_start) {
            (true, None) => burst_start = Some(input.now_ms),
            (false, Some(start)) => {
                week.bursts.push(input.now_ms - start);
                burst_start = None;
            }
            _ => {}
        }
        if out.overlay.active || out.action == ActionKind::Stretch {
            micros.push((input.now_ms, wake));
        }
        if out.requests.contains(&ShellRequest::QueryWindowList) {
            input.windows = Some(windows.clone());
        }
        input.now_ms = wake;
    }
    week.worst_move = worst_hour(&moves);
    week.worst_micro = worst_hour(&micros);
    week
}

fn share(week: &Week, hours: &[u8], actions: &[ActionKind]) -> f64 {
    let (mut part, mut all) = (0, 0);
    for (&(hour, action), &ms) in &week.time_ms {
        if hours.contains(&hour) {
            all += ms;
            part += if actions.contains(&action) { ms } else { 0 };
        }
    }
    part as f64 / all as f64
}

fn choice_share(week: &Week, hours: &[u8], actions: &[ActionKind]) -> f64 {
    let (mut part, mut all) = (0, 0);
    for (&(hour, action), &count) in &week.decisions {
        if hours.contains(&hour) {
            all += count;
            part += if actions.contains(&action) { count } else { 0 };
        }
    }
    f64::from(part) / f64::from(all)
}

const NIGHT: [u8; 7] = [23, 0, 1, 2, 3, 4, 5];
const DAY: [u8; 9] = [9, 10, 11, 12, 13, 14, 15, 16, 17];
const EVENING: [u8; 3] = [18, 19, 20];
const PLAYFUL: [ActionKind; 3] = [ActionKind::Run, ActionKind::Jump, ActionKind::DangleLegs];

fn check_week(liveliness: Liveliness, on_battery: bool, reduced_motion: bool, limit: f64) {
    let week = simulate_week(
        100,
        PetConfig {
            liveliness,
            on_battery,
            reduced_motion,
            ..PetConfig::default()
        },
    );
    let night_sleep = share(&week, &NIGHT, &[ActionKind::Sleep]);
    let evening_sleep = share(&week, &EVENING, &[ActionKind::Sleep]);
    let night_play = choice_share(&week, &NIGHT, &PLAYFUL);
    let evening_play = choice_share(&week, &EVENING, &PLAYFUL);
    println!(
        "{liveliness:?} battery={on_battery} reduced={reduced_motion}: decisions {}, worst hour move {:.4} micro {:.4} (limit {limit:.3}), sleep night {night_sleep:.3} evening {evening_sleep:.3}, play night {night_play:.3} evening {evening_play:.3}",
        week.total_decisions, week.worst_move, week.worst_micro
    );
    assert_eq!(week.duplicates, 0);
    assert!(week.worst_move <= limit && week.worst_micro <= limit);
    assert!(week.worst_move > limit * 0.3 && week.worst_micro > limit * 0.2);
    assert!(night_sleep > evening_sleep + 0.2);
    assert!(evening_play > night_play);
    assert!(week.bursts.iter().all(|&ms| (200..=1_016).contains(&ms)));
}

#[test]
fn week_quiet_budget() {
    check_week(Liveliness::Quiet, false, false, 0.04);
}

#[test]
fn week_normal_budget() {
    check_week(Liveliness::Normal, false, false, 0.07);
}

#[test]
fn week_active_budget() {
    check_week(Liveliness::Active, false, false, 0.10);
}

#[test]
fn week_battery_budget() {
    check_week(Liveliness::Active, true, false, 0.05);
}

#[test]
fn week_reduced_motion_is_quiet() {
    check_week(Liveliness::Active, false, true, 0.04);
}

#[test]
fn seeds_give_different_personalities() {
    let baseline = |seed| {
        PetEngine::new(seed, PetConfig::default(), vec![main_display()])
            .stats()
            .baseline
    };
    for seed in 0..30u64 {
        let base = baseline(seed);
        for value in [base.energy, base.curiosity, base.playfulness, base.comfort] {
            assert!((0.35..=0.65).contains(&value), "{seed} {value}");
        }
    }
    let by_energy = |a: &u64, b: &u64| baseline(*a).energy.total_cmp(&baseline(*b).energy);
    let drowsy = (0..30u64).min_by(by_energy).expect("seed");
    let lively = (0..30u64).max_by(by_energy).expect("seed");
    assert_ne!(baseline(drowsy), baseline(lively));
    assert!(baseline(lively).energy - baseline(drowsy).energy > 0.15);
    let a = simulate_week(drowsy, PetConfig::default());
    let b = simulate_week(lively, PetConfig::default());
    assert_ne!(a.decisions, b.decisions);
    let drowsy_nap = share(&a, &DAY, &[ActionKind::Sleep]);
    let lively_nap = share(&b, &DAY, &[ActionKind::Sleep]);
    println!(
        "daytime sleep share: seed {drowsy} (energy {:.3}) {drowsy_nap:.3}, seed {lively} (energy {:.3}) {lively_nap:.3}",
        baseline(drowsy).energy,
        baseline(lively).energy
    );
    assert!(drowsy_nap > lively_nap * 1.3);
}

#[test]
fn circadian_windows() {
    for hour in 0..24u8 {
        let bias = circadian_bias(hour);
        assert_eq!(bias.sleepy > 0.0, !(6..23).contains(&hour), "{hour}");
        assert_eq!(bias.stretch > 0.0, (6..9).contains(&hour), "{hour}");
        assert_eq!(bias.slow_walk > 0.0, (6..9).contains(&hour), "{hour}");
        assert_eq!(bias.playful > 0.0, (18..21).contains(&hour), "{hour}");
    }
}

fn trace(seed: u64) -> Vec<String> {
    let mut sim = Sim::new(seed, PetConfig::default());
    let mut rng = Rng64::new(555);
    let mut lines = Vec::new();
    for step in 0..500u64 {
        let center = sim.center();
        match step % 100 {
            10..=30 => {
                sim.input.cursor = Point::new(
                    center.x + 150.0 + 60.0 * ((step % 4) as f32 - 1.5),
                    center.y,
                )
            }
            40 => sim.input.commands.push(PetCommand::ComeHere),
            50 => sim.input.summon = true,
            60 => {
                sim.input.cursor = center;
                sim.input.shift_down = true;
            }
            62 => {
                sim.input.primary_down = true;
                sim.input.events.push(InputEvent::PrimaryDown);
            }
            63..=75 => sim.input.cursor.x += rng.range_f32(-40.0, 40.0),
            76 => {
                sim.input.primary_down = false;
                sim.input.shift_down = false;
                sim.input.events.push(InputEvent::PrimaryUp);
            }
            _ => sim.input.cursor = Point::new(rng.range_f32(0.0, 1500.0), 60.0),
        }
        let out = sim.tick(16 + rng.next_u64() % 400);
        lines.push(serde_json::to_string(out).expect("serialize"));
    }
    lines
}

#[test]
fn same_seed_and_inputs_are_bit_identical() {
    assert_eq!(trace(42), trace(42));
    assert_ne!(trace(42), trace(43));
}

#[test]
fn idle_wakes_are_sparse_and_hidden_never_wakes() {
    for action in [ActionKind::Sit, ActionKind::Sleep] {
        let mut sim = Sim::new(6, PetConfig::default());
        sim.engine.play(action);
        sim.run(200);
        let mut idle = 0;
        let until = sim.input.now_ms + 60_000;
        while sim.input.now_ms < until && sim.out.action == action {
            let now = sim.input.now_ms;
            let wake = sim.out.next_wake_ms.unwrap();
            if !sim.out.overlay.active && sim.out.blend.is_none() {
                assert!(wake > now + 100, "{action:?} {} {}", wake, now);
                idle += 1;
            }
            sim.tick(wake - now);
        }
        assert!(idle >= 3);
    }
    let mut sim = Sim::new(6, PetConfig::default());
    sim.input.hide = true;
    sim.tick(16);
    assert_eq!(sim.out.next_wake_ms, None);
    sim.input.summon = true;
    sim.tick(60_000);
    assert!(sim.out.visible && sim.out.next_wake_ms.is_some());
}

#[test]
fn timed_hide_returns_by_itself() {
    let mut sim = Sim::new(6, PetConfig::default());
    sim.input.commands.push(PetCommand::HideFor(Some(30_000)));
    sim.tick(16);
    assert!(!sim.out.visible);
    let until = sim.input.now_ms + 30_000;
    assert_eq!(sim.out.next_wake_ms, Some(until));
    sim.tick(30_000);
    assert!(sim.out.visible);
}

#[test]
fn commands_are_obeyed_with_occasional_hesitation() {
    for (command, expected) in [
        (PetCommand::Sit, ActionKind::Sit),
        (PetCommand::Sleep, ActionKind::Sleep),
        (PetCommand::ComeHere, ActionKind::Run),
    ] {
        let (mut hesitated, mut direct) = (0, 0);
        for seed in 0..60 {
            let mut sim = Sim::new(seed, PetConfig::default());
            sim.input.cursor = Point::new(200.0, 900.0);
            sim.input.commands.push(command.clone());
            sim.tick(16);
            if sim.out.action == ActionKind::LookAt {
                hesitated += 1;
                sim.run(1_300);
            } else {
                direct += 1;
            }
            assert_eq!(sim.out.action, expected, "{command:?} seed {seed}");
        }
        assert!(hesitated > 0 && direct > hesitated, "{hesitated} {direct}");
    }
}

fn perched(kind_window: Rect) -> Sim {
    let mut sim = Sim::new(14, PetConfig::default());
    sim.engine.perch_on(&window(5, 0, kind_window));
    sim.engine.play(ActionKind::Sit);
    sim.tick(16);
    assert!(sim.out.requests.contains(&ShellRequest::WatchWindow(5)));
    sim.run(400);
    sim
}

const WINDOW: Rect = Rect::new(300.0, 500.0, 800.0, 300.0);

#[test]
fn slow_move_rides_and_fast_shake_drops() {
    let mut sim = perched(WINDOW);
    let before = sim.out.position;
    sim.input.window_events.push(TrackedWindowEvent::Moved {
        dx: 20.0,
        dy: -10.0,
        speed_px_s: 200.0,
    });
    sim.tick(100);
    assert_eq!(
        sim.out.position,
        Point::new(before.x + 20.0, before.y - 10.0)
    );
    for turn in 0..4 {
        let dx = if turn % 2 == 0 { 60.0 } else { -60.0 };
        sim.input.window_events.push(TrackedWindowEvent::Moved {
            dx,
            dy: 0.0,
            speed_px_s: 1_500.0,
        });
        sim.tick(60);
    }
    assert_eq!(sim.out.priority, InterruptPriority::FallStartle);
    assert!(
        sim.out.requests.contains(&ShellRequest::UnwatchWindow)
            || sim.out.action != ActionKind::Sit
    );
    sim.run(4_000);
    assert!((sim.out.position.y - 950.0).abs() < 1.0);
}

#[test]
fn closing_minimizing_maximizing_and_shrinking_drop_the_pet() {
    for event in [
        TrackedWindowEvent::Closed,
        TrackedWindowEvent::Minimized,
        TrackedWindowEvent::Maximized,
        TrackedWindowEvent::Resized(Rect::new(300.0, 500.0, 40.0, 300.0)),
        TrackedWindowEvent::Occluded,
    ] {
        let mut sim = perched(WINDOW);
        sim.input.window_events.push(event);
        sim.tick(16);
        assert!(
            sim.out.requests.contains(&ShellRequest::UnwatchWindow),
            "{event:?}"
        );
        sim.run(5_000);
        assert!((sim.out.position.y - 950.0).abs() < 1.0, "{event:?}");
    }
    let mut sim = perched(WINDOW);
    sim.input
        .window_events
        .push(TrackedWindowEvent::Resized(Rect::new(
            700.0, 450.0, 400.0, 300.0,
        )));
    sim.tick(16);
    assert_eq!(sim.out.position.y, 450.0);
    assert!((760.0..=1_040.0).contains(&sim.out.position.x));
}

#[test]
fn excluding_the_app_leaves_its_window() {
    let mut sim = perched(WINDOW);
    sim.input
        .commands
        .push(PetCommand::ExcludeApp("App5".to_string()));
    sim.tick(16);
    assert!(sim.out.requests.contains(&ShellRequest::UnwatchWindow));
    assert_eq!(sim.engine.config().excluded_apps, ["App5"]);
}

#[test]
fn pinned_display_keeps_the_pet_home() {
    let side = common::display(
        "side",
        Rect::new(1_500.0, 0.0, 1_000.0, 800.0),
        Rect::new(1_500.0, 0.0, 1_000.0, 760.0),
    );
    let config = PetConfig {
        pinned_display_id: Some("side".to_string()),
        ..PetConfig::default()
    };
    let mut engine = PetEngine::new(17, config, vec![main_display(), side.clone()]);
    let mut input = PetInput {
        now_ms: 1_000,
        local_hour: 12,
        cursor: Point::new(300.0, 500.0),
        ..PetInput::default()
    };
    assert_eq!(engine.step(&input).display_id, "side");
    input.summon = true;
    let summoned = engine.step(&input);
    assert_eq!(summoned.action, ActionKind::Run);
    assert_eq!(summoned.priority, InterruptPriority::Summon);
    input.summon = false;
    for _ in 0..300 {
        input.now_ms += 16;
        let out = engine.step(&input);
        assert_eq!(out.display_id, "side");
        assert!((1_620.0..=2_380.0).contains(&out.position.x));
    }
    input.displays_changed = Some(vec![main_display()]);
    input.now_ms += 16;
    assert_eq!(engine.step(&input).display_id, "main");
    input.displays_changed = Some(vec![main_display(), side]);
    input.now_ms += 16;
    assert_eq!(engine.step(&input).display_id, "side");
}

#[test]
fn display_change_resume_and_summon_keep_the_pet_visible() {
    let mut sim = Sim::new(15, PetConfig::default());
    sim.engine.place_at(Point::new(1_300.0, 900.0));
    let small = common::display(
        "main",
        Rect::new(0.0, 0.0, 800.0, 600.0),
        Rect::new(0.0, 30.0, 800.0, 540.0),
    );
    sim.input.displays_changed = Some(vec![small]);
    sim.tick(16);
    assert!(sim.out.position.x <= 680.0 && sim.out.position.y <= 570.0);

    sim.engine.place_at(Point::new(3_000.0, 3_000.0));
    sim.input.resumed_from_sleep = true;
    sim.tick(16);
    let resumed = sim.input.now_ms;
    sim.tick(1_900);
    assert_eq!(sim.out.position, Point::new(3_000.0, 3_000.0));
    assert_eq!(sim.out.next_wake_ms, Some(resumed + 2_000));
    sim.tick(100);
    assert!(sim.out.position.x <= 680.0 && sim.out.position.y <= 570.0);

    sim.input.cursor = Point::new(100.0, 300.0);
    sim.input.summon = true;
    sim.tick(16);
    sim.run(5_000);
    assert!(sim.out.position.distance_to(Point::new(100.0, 300.0)) < 300.0);
}

#[test]
fn fullscreen_hides_and_polls() {
    use pet_core::FullscreenSignal;
    let mut sim = Sim::new(16, PetConfig::default());
    let cover = window(77, 0, Rect::new(0.0, 0.0, 1500.0, 1000.0));
    sim.input.fullscreen = Some(FullscreenSignal::Borderless {
        windows: vec![cover],
        menu_bar_visible: true,
    });
    sim.tick(16);
    assert!(!sim.out.visible);
    assert!(sim
        .out
        .requests
        .contains(&ShellRequest::PollFullscreenWindow {
            window_id: 77,
            interval_ms: 1000
        }));
    sim.input.fullscreen = Some(FullscreenSignal::SingleWindow {
        window_id: 77,
        bounds: None,
    });
    sim.tick(16);
    assert!(sim.out.visible);
    assert!(sim.out.requests.contains(&ShellRequest::StopFullscreenPoll));
}

#[test]
fn changing_the_pinned_monitor_cancels_the_old_path_and_perch() {
    for moving in [false, true] {
        let side = common::display(
            "side",
            Rect::new(1500., 0., 900., 800.),
            Rect::new(1500., 0., 900., 760.),
        );
        let mut sim = Sim::new(17, PetConfig::default());
        sim.input.displays_changed = Some(vec![main_display(), side]);
        sim.tick(16);
        if moving {
            assert!(sim.engine.play(ActionKind::Walk));
        } else {
            sim.engine.perch_on(&window(5, 0, WINDOW));
        }
        sim.tick(100);
        sim.engine.set_config(PetConfig {
            pinned_display_id: Some("side".into()),
            ..PetConfig::default()
        });
        sim.tick(16);
        assert_eq!(sim.out.display_id, "side");
        if !moving {
            assert!(sim.out.requests.contains(&ShellRequest::UnwatchWindow));
        }
        for _ in 0..200 {
            sim.tick(16);
            assert!((1620.0..=2280.0).contains(&sim.out.position.x));
        }
    }
}

#[test]
fn moving_or_resizing_the_perch_out_of_view_does_not_take_the_pet_with_it() {
    for event in [
        TrackedWindowEvent::Moved {
            dx: -2000.0,
            dy: 0.0,
            speed_px_s: 500.0,
        },
        TrackedWindowEvent::Resized(Rect::new(10., 35., 800., 400.)),
        TrackedWindowEvent::Resized(Rect::new(1490., 500., 400., 400.)),
    ] {
        let mut sim = perched(WINDOW);
        sim.input.window_events.push(event);
        sim.tick(16);
        assert!(
            sim.out.requests.contains(&ShellRequest::UnwatchWindow),
            "{event:?}"
        );
        assert!((120.0..=1380.0).contains(&sim.out.position.x));
        assert!((270.0..=950.0).contains(&sim.out.position.y));
    }
}

#[test]
fn low_perches_require_a_loaf_and_recheck_after_growing() {
    let mut sim = perched(WINDOW);
    sim.input
        .window_events
        .push(TrackedWindowEvent::Resized(Rect::new(
            300., 170., 600., 400.,
        )));
    sim.tick(16);
    assert_eq!(sim.out.position.y, 170.0);
    assert_eq!(sim.out.action, ActionKind::Loaf);
    sim.run(22_000);
    assert_eq!(sim.out.action, ActionKind::Loaf);
    sim.engine.set_config(PetConfig {
        size_px: 320.,
        ..PetConfig::default()
    });
    sim.tick(16);
    assert!(sim.out.requests.contains(&ShellRequest::UnwatchWindow));
    assert!(sim.out.position.y >= 350.0);
}
