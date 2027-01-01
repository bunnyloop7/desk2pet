mod common;

use common::{main_display, window, Sim};
use pet_core::*;

const WINDOW: Rect = Rect::new(300., 270., 640., 460.);
const PANEL: Rect = Rect::new(380., 515., 300., 75.);
const FOCUS: Point = Point::new(510., 545.);

fn interested() -> Sim {
    let mut s = Sim::new(
        11,
        PetConfig {
            size_px: 160.,
            ..Default::default()
        },
    );
    s.input.active_window = Some(WINDOW);
    s.input.pointed_box = Some(PANEL);
    s.input.cursor = FOCUS;
    s.engine.play(ActionKind::Sit);
    s
}

fn invite(s: &mut Sim) {
    s.tick(1);
    assert!(!s
        .tick(619)
        .requests
        .contains(&ShellRequest::QueryWindowList));
    assert!(s.tick(1).requests.contains(&ShellRequest::QueryWindowList));
    s.input.windows = Some(vec![window(9, 0, WINDOW)]);
    s.tick(16);
    assert_eq!(s.out.action, ActionKind::Jump);
    assert!(s.out.requests.contains(&ShellRequest::WatchWindow(9)));
}

#[test]
fn visits_the_real_box_once_and_follows_its_window() {
    let mut s = interested();
    invite(&mut s);
    s.run(1_280);
    assert_eq!(s.out.action, ActionKind::Sit);
    assert_eq!(s.out.position.y, PANEL.y);
    assert_eq!(s.out.overlay.variation, MotionVariant::ReachOver);
    assert_eq!(s.engine.inspection().unwrap().0, FOCUS);
    assert!(s.out.overlay.tracking.eyes.y > 0.6);
    let seat = s.out.position;
    s.input.window_events.push(TrackedWindowEvent::Moved {
        dx: 60.,
        dy: 40.,
        speed_px_s: 250.,
    });
    s.tick(16);
    assert_eq!(s.out.position, Point::new(seat.x + 60., seat.y + 40.));
    assert_eq!(s.engine.inspection().unwrap().0, Point::new(570., 585.));
    s.input
        .window_events
        .push(TrackedWindowEvent::Resized(WINDOW));
    assert!(s.tick(16).requests.contains(&ShellRequest::UnwatchWindow));
    assert!(s.engine.inspection().is_none());
}

#[test]
fn a_visit_has_two_beats_one_pause_and_an_exit() {
    let mut s = interested();
    invite(&mut s);
    let mut arrivals = 0;
    let mut paused = false;
    let mut left = false;
    for _ in 0..510 {
        s.tick(16);
        if s.out.phase == 0.5 && s.engine.inspection().is_some() {
            if !paused {
                assert!(s.out.next_wake_ms.unwrap() > s.input.now_ms + 170);
            }
            paused = true;
            assert!(!s.out.overlay.active);
        }
        arrivals += usize::from(s.out.requests.contains(&ShellRequest::QueryWindowList));
        left |= s.out.requests.contains(&ShellRequest::UnwatchWindow);
    }
    assert!(paused && left);
    assert_eq!(arrivals, 1, "only refresh once on departure");
    assert_eq!(s.out.position.y, 950.);
}

#[test]
fn blocked_or_stale_cues_cannot_take_over() {
    for mode in 0..9 {
        let mut s = interested();
        let mut config = s.engine.config().clone();
        match mode {
            0 => config.reduced_motion = true,
            1 => config.liveliness = Liveliness::Quiet,
            2 => config.on_battery = true,
            3 => s.input.primary_down = true,
            4 => s.input.events.push(InputEvent::KeyActivity),
            5 => s.engine.set_click_through(true),
            6 => {
                s.engine.play(ActionKind::Sleep);
            }
            7 => config.excluded_apps.push("app9".into()),
            _ => {}
        }
        s.engine.set_config(config);
        s.tick(1);
        s.tick(620);
        if mode == 8 {
            s.input.cursor = Point::new(320., 450.);
        }
        s.input.windows = Some(vec![window(9, 0, WINDOW)]);
        assert!(
            !s.tick(16).requests.contains(&ShellRequest::WatchWindow(9)),
            "{mode}"
        );
        assert!(s.engine.inspection().is_none());
    }
}

#[test]
fn typing_or_closing_during_a_leap_cancels_the_visit() {
    for typing in [true, false] {
        let mut s = interested();
        invite(&mut s);
        s.run(160);
        if typing {
            s.input.events.push(InputEvent::KeyActivity);
        } else {
            s.input.window_events.push(TrackedWindowEvent::Closed);
        }
        assert!(s.tick(16).requests.contains(&ShellRequest::UnwatchWindow));
        s.run(2_000);
        assert_eq!(s.out.position.y, 950.);
        assert!(s.engine.inspection().is_none());
    }
}

#[test]
fn a_pointer_on_the_bar_draws_a_short_approach_without_grabbing_clicks() {
    for species in [PetSpecies::Cat, PetSpecies::Dog, PetSpecies::Rabbit] {
        let mut d = main_display();
        d.dock_rect = Some(Rect::new(350., 950., 800., 50.));
        let mut engine = PetEngine::new(
            11,
            PetConfig {
                species,
                size_px: 160.,
                ..Default::default()
            },
            vec![d],
        );
        let mut input = PetInput {
            cursor: Point::new(890., 975.),
            local_hour: 14,
            ..Default::default()
        };
        engine.step(&input);
        input.now_ms = 850;
        assert_eq!(engine.step(&input).action, ActionKind::Walk);
        for _ in 0..150 {
            input.now_ms += 16;
            let out = engine.step(&input);
            assert!(!out.input_window_enabled);
            assert_eq!(out.position.y, 950.);
            assert!(out.position.x <= 890.);
        }
        assert_eq!(engine.inspection().unwrap().0, input.cursor);
    }
}

#[test]
fn the_window_rim_respects_the_button_exclusion_zone() {
    for (x, allowed) in [(310., false), (500., true)] {
        let mut s = interested();
        s.input.cursor = Point::new(x, 283.);
        s.tick(1);
        s.tick(1_200);
        s.input.windows = Some(vec![window(9, 0, WINDOW)]);
        assert_eq!(
            s.tick(1).requests.contains(&ShellRequest::WatchWindow(9)),
            allowed
        );
        if allowed {
            s.run(1_600);
            assert_eq!(s.out.position.y, WINDOW.y);
        }
    }
}

#[test]
fn takeoff_and_landing_timing_depend_on_the_animal() {
    let mut landings = Vec::new();
    for species in [PetSpecies::Cat, PetSpecies::Dog, PetSpecies::Rabbit] {
        let mut sim = interested();
        sim.engine.set_config(PetConfig {
            species,
            size_px: 160.,
            ..Default::default()
        });
        invite(&mut sim);
        let start = sim.out.position;
        let leap = sim.input.now_ms;
        assert_eq!(sim.out.overlay.variation, MotionVariant::Spring);
        assert_eq!(sim.tick(95).position, start);
        for _ in 0..110 {
            sim.tick(10);
            if sim.out.action == ActionKind::Land {
                break;
            }
        }
        assert_eq!(sim.out.position.y, PANEL.top());
        landings.push(sim.input.now_ms - leap);
    }
    assert!(landings[0] > landings[1] && landings[1] > landings[2]);
}

#[test]
fn a_moving_window_carries_the_paws_but_the_body_settles_a_little_later() {
    let mut sim = interested();
    sim.input.cursor = Point::new(1360., 32.);
    sim.engine.perch_on(&window(9, 0, WINDOW));
    let start = sim.tick(16).position;
    sim.input.window_events.push(TrackedWindowEvent::Moved {
        dx: 24.,
        dy: 10.,
        speed_px_s: 350.,
    });
    sim.tick(16);
    let seat = Point::new(start.x + 24., start.y + 10.);
    assert_eq!(sim.out.position, seat);
    let lag = sim.out.overlay.support_lag;
    assert!(lag.x < -0.5 && lag.y < 0.);
    assert_eq!(sim.tick(65).overlay.support_lag.x, lag.x * 0.5);
    assert_eq!(sim.tick(500).overlay.support_lag, Point::default());
    assert_eq!(sim.out.position, seat);
}

#[test]
fn a_nearby_icon_above_the_pet_gets_an_upward_glance_without_a_jump() {
    let mut sim = interested();
    sim.engine.place_at(Point::new(550., 715.));
    sim.tick(1);
    sim.input.pointed_box = None;
    sim.tick(1);
    let seat = sim.out.position;
    sim.tick(1_241);
    assert_eq!(sim.out.overlay.variation, MotionVariant::GlanceUp);
    assert_eq!(sim.out.position, seat);
    assert!(sim.tick(200).overlay.tracking.eyes.y < 0.);
}

#[test]
fn moving_along_the_same_shelf_keeps_one_watch_and_uses_the_feet() {
    let mut sim = interested();
    invite(&mut sim);
    sim.run(3_000);
    sim.input.cursor = Point::new(610., 542.);
    sim.tick(1);
    sim.tick(620);
    sim.input.windows = Some(vec![window(9, 0, WINDOW)]);
    sim.tick(16);
    assert!(matches!(sim.out.action, ActionKind::Walk | ActionKind::Run));
    assert!(!sim.out.requests.contains(&ShellRequest::UnwatchWindow));
    assert_eq!(sim.tick(300).position.y, PANEL.top());
}

#[test]
fn edge_invites_follow_the_window_then_let_go() {
    for (cursor, variant, facing) in [
        (
            Point::new(491., 725.),
            MotionVariant::Traverse,
            Facing::Right,
        ),
        (
            Point::new(800., 725.),
            MotionVariant::Traverse,
            Facing::Left,
        ),
        (Point::new(305., 525.), MotionVariant::Push, Facing::Right),
        (Point::new(935., 525.), MotionVariant::Push, Facing::Left),
    ] {
        let mut s = interested();
        s.input.pointed_box = None;
        s.input.cursor = cursor;
        s.input.shift_down = true;
        invite(&mut s);
        s.run(1056);
        let before = s.out.position;
        assert_eq!(s.out.overlay.variation, variant);
        assert_eq!(s.out.facing, facing);
        assert!(s.out.overlay.active);
        s.run(512);
        assert_eq!(before != s.out.position, variant == MotionVariant::Traverse);
        s.input.window_events.push(TrackedWindowEvent::Moved {
            dx: 17.,
            dy: 11.,
            speed_px_s: 100.,
        });
        s.tick(16);
        assert!((s.out.position.y - before.y - 11.).abs() < 0.1);
        if variant == MotionVariant::Push {
            assert_eq!(s.out.position.x, before.x + 17.);
        }
        s.run(4200);
        assert_eq!(s.out.position.y, 950.);
    }
}

#[test]
fn edge_invites_require_clearance_and_abort_on_resize_or_typing() {
    for mode in 0..3 {
        let mut s = interested();
        s.input.pointed_box = None;
        s.input.cursor = Point::new(500., 725.);
        s.input.shift_down = true;
        if mode == 0 {
            s.input.active_window = Some(Rect::new(300., 270., 640., 640.));
            s.input.cursor.y = 905.;
            s.tick(1);
            s.tick(620);
            s.input.windows = Some(vec![window(9, 0, s.input.active_window.unwrap())]);
            assert!(!s.tick(16).requests.contains(&ShellRequest::WatchWindow(9)));
            continue;
        }
        invite(&mut s);
        s.run(1056);
        if mode == 1 {
            s.input
                .window_events
                .push(TrackedWindowEvent::Resized(WINDOW));
        } else {
            s.input.events.push(InputEvent::KeyActivity);
        }
        assert!(s.tick(16).requests.contains(&ShellRequest::UnwatchWindow));
    }
}
