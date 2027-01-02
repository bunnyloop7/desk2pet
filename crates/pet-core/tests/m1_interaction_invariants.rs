mod common;

use common::{main_display, Sim};
use pet_core::{
    classify_gesture, foot_slide_error_px, stride_phase_for_distance, ActionKind, ActivityRange,
    CursorShape, FullscreenSignal, Gesture, GrabZone, InputEvent, PetConfig, PetSpecies, Point,
    Rect, ShellRequest,
};

fn click(sim: &mut Sim, ms: u64) -> bool {
    sim.input.cursor = sim.center();
    sim.input.primary_down = true;
    sim.input.events.push(InputEvent::PrimaryDown);
    sim.tick(ms);
    let intercepted = sim.out.input_window_enabled;
    sim.input.primary_down = false;
    sim.input.events.push(InputEvent::PrimaryUp);
    sim.tick(16);
    intercepted
}

#[test]
fn hundred_clicks_while_working_are_never_intercepted() {
    let mut sim = Sim::new(31, PetConfig::default());
    sim.input.events.push(InputEvent::KeyActivity);
    sim.tick(16);
    let intercepted = (0..100).filter(|_| click(&mut sim, 500)).count();
    assert_eq!(intercepted, 0);
    assert!(sim.out.hold.is_none());
}

fn hovering() -> Sim {
    let mut sim = Sim::new(32, PetConfig::default());
    sim.engine.play(ActionKind::Sit);
    sim.tick(16);
    sim.input.cursor = sim.center();
    sim.tick(16);
    sim
}

#[test]
fn hover_dwell_enables_after_400ms() {
    let mut sim = hovering();
    sim.tick(380);
    assert!(!sim.out.input_window_enabled);
    sim.tick(20);
    assert!(sim.out.input_window_enabled);
    assert_eq!(sim.out.cursor_shape, CursorShape::Hand);
}

#[test]
fn input_window_never_sticks() {
    let shift_over_pet = || {
        let mut sim = hovering();
        sim.input.events.push(InputEvent::KeyActivity);
        sim.tick(16);
        assert!(!sim.out.input_window_enabled);
        sim.input.shift_down = true;
        sim.tick(16);
        assert!(sim.out.input_window_enabled);
        sim
    };

    let mut sim = shift_over_pet();
    sim.input.shift_down = false;
    sim.tick(16);
    assert!(!sim.out.input_window_enabled);

    let mut sim = shift_over_pet();
    sim.input.cursor = Point::new(10.0, 40.0);
    sim.tick(16);
    assert!(!sim.out.input_window_enabled);

    let mut sim = shift_over_pet();
    let mut gone = main_display();
    gone.display_id = "other".to_string();
    gone.work_area = Rect::new(0.0, 30.0, 900.0, 600.0);
    sim.input.displays_changed = Some(vec![gone]);
    sim.tick(16);
    assert!(!sim.out.input_window_enabled);

    let mut sim = shift_over_pet();
    sim.input.fullscreen = Some(FullscreenSignal::Native(true));
    sim.tick(16);
    assert!(!sim.out.input_window_enabled && !sim.out.visible);

    let mut sim = shift_over_pet();
    sim.input.hide = true;
    sim.tick(16);
    assert!(!sim.out.input_window_enabled);

    let mut sim = hovering();
    sim.tick(500);
    assert!(sim.out.input_window_enabled);
    sim.input.events.push(InputEvent::KeyActivity);
    sim.tick(16);
    assert!(!sim.out.input_window_enabled);
    assert_eq!(sim.out.cursor_shape, CursorShape::Default);

    let mut sim = Sim::new(32, PetConfig::default());
    sim.grab(GrabZone::Belly);
    sim.run(200);
    assert!(sim.out.input_window_enabled && sim.out.hold.is_some());
    sim.input.displays_changed = Some(vec![main_display()]);
    sim.tick(16);
    assert!(!sim.out.input_window_enabled);
    assert!(sim.out.hold.is_none());
    assert!(sim.out.requests.contains(&ShellRequest::ClearStuckHold));
    sim.run(1_000);
    assert!(sim.out.hold.is_none());
}

#[test]
fn disabled_modifier_override_does_not_bypass_working_state() {
    let mut sim = Sim::new(
        32,
        PetConfig {
            modifier_override_enabled: false,
            ..PetConfig::default()
        },
    );
    sim.input.events.push(InputEvent::KeyActivity);
    sim.input.cursor = sim.center();
    sim.input.shift_down = true;
    sim.tick(16);
    assert!(!sim.out.input_window_enabled);
}

#[test]
fn two_pass_through_clicks_nudge_the_pet_away() {
    for x in [130.0, 750.0, 1_370.0] {
        let mut sim = Sim::new(33, PetConfig::default());
        sim.engine.place_at(Point::new(x, 950.0));
        sim.engine.play(ActionKind::Sit);
        sim.input.events.push(InputEvent::KeyActivity);
        sim.tick(16);
        let before = sim.out.position;
        click(&mut sim, 200);
        sim.tick(2_000);
        assert_eq!(sim.out.position, before);
        click(&mut sim, 200);
        sim.run(1_000);
        let moved = (sim.out.position.x - before.x).abs();
        assert!(moved >= 240.0, "from {x}: {moved}");
    }
}

#[test]
fn typing_vacates_the_active_window_within_two_seconds() {
    let active = Rect::new(100.0, 100.0, 1_300.0, 800.0);
    for start in [
        Point::new(750.0, 500.0),
        Point::new(150.0, 880.0),
        Point::new(1_300.0, 320.0),
    ] {
        let mut sim = Sim::new(
            34,
            PetConfig {
                activity_range: ActivityRange::Free,
                ..PetConfig::default()
            },
        );
        sim.engine.place_at(start);
        sim.input.active_window = Some(active);
        let began = sim.input.now_ms;
        let mut vacated = None;
        while sim.input.now_ms < began + 30_000 {
            sim.input.events.push(InputEvent::KeyActivity);
            sim.tick(16);
            let p = sim.out.position;
            let inside = p.x > active.left() + 1.0
                && p.x < active.right() - 1.0
                && p.y > active.top() + 1.0
                && p.y < active.bottom() - 1.0;
            if !inside {
                vacated.get_or_insert(sim.input.now_ms - began);
            } else {
                assert!(vacated.is_none(), "re-entered at {p:?}");
            }
        }
        assert!(
            vacated.is_some_and(|ms| ms <= 2_000),
            "{start:?} {vacated:?}"
        );
    }
}

#[test]
fn gestures() {
    assert_eq!(classify_gesture(false, false, 40.0), Gesture::Pet);
    assert_eq!(classify_gesture(true, true, 5.0), Gesture::Poke);
    assert_eq!(classify_gesture(true, false, 5.0), Gesture::Pending);
    assert_eq!(classify_gesture(true, false, 6.5), Gesture::Lift);
}

#[test]
fn stride_phase_and_slide_metric_detect_unlocked_animation() {
    assert_eq!(stride_phase_for_distance(0.0, 44.0), 0.0);
    assert!((stride_phase_for_distance(66.0, 44.0) - 0.5).abs() < 1e-6);
    let locked: Vec<(f32, f32)> = (0..500)
        .map(|i| {
            (
                i as f32 * 1.7,
                stride_phase_for_distance(i as f32 * 1.7, 44.0),
            )
        })
        .collect();
    assert!(foot_slide_error_px(&locked, 44.0) <= 0.01);
    let drifting: Vec<(f32, f32)> = (0..500)
        .map(|i| {
            (
                i as f32 * 1.7,
                stride_phase_for_distance(i as f32 * 1.4, 44.0),
            )
        })
        .collect();
    assert!(foot_slide_error_px(&drifting, 44.0) > 2.0);
}

#[test]
fn walking_running_climbing_keep_feet_planted() {
    let (mut worst, mut cases) = (0.0f32, 0);
    for species in [
        PetSpecies::Cat,
        PetSpecies::Dog,
        PetSpecies::Rabbit,
        PetSpecies::Fox,
        PetSpecies::Bear,
        PetSpecies::Hamster,
    ] {
        for size in [120.0, 240.0, 320.0] {
            for action in [ActionKind::Walk, ActionKind::Run, ActionKind::Climb] {
                for frame in [8, 16, 33] {
                    let mut sim = Sim::new(
                        35,
                        PetConfig {
                            species,
                            size_px: size,
                            ..PetConfig::default()
                        },
                    );
                    sim.engine.place_at(Point::new(400.0, 900.0));
                    assert!(sim.engine.play(action));
                    sim.tick(frame);
                    let mut distance = 0.0;
                    let mut previous = sim.out.position;
                    let mut samples = Vec::new();
                    for _ in 0..(2_000 / frame) {
                        sim.tick(frame);
                        if sim.out.action != action {
                            break;
                        }
                        distance += sim.out.position.distance_to(previous);
                        previous = sim.out.position;
                        samples.push((distance, sim.out.stride_phase));
                    }
                    let profile = species.body_profile(size);
                    let stride = profile.stride_for(action);
                    let expected = match (species, action) {
                        (PetSpecies::Cat, ActionKind::Walk) => 84.0,
                        (PetSpecies::Cat, ActionKind::Run) => 132.0,
                        (PetSpecies::Dog, ActionKind::Walk) => 62.0,
                        (PetSpecies::Dog, ActionKind::Run) => 110.0,
                        (PetSpecies::Rabbit, ActionKind::Walk) => 75.0,
                        (PetSpecies::Rabbit, ActionKind::Run) => 120.0,
                        (PetSpecies::Fox, ActionKind::Walk) => 78.0,
                        (PetSpecies::Fox, ActionKind::Run) => 126.0,
                        (PetSpecies::Bear, ActionKind::Walk) => 66.0,
                        (PetSpecies::Bear, ActionKind::Run) => 104.0,
                        (PetSpecies::Hamster, ActionKind::Walk) => 54.0,
                        (PetSpecies::Hamster, ActionKind::Run) => 92.0,
                        _ => 44.0,
                    };
                    assert!((stride - size * expected / 240.0).abs() < 0.0001);
                    let error = foot_slide_error_px(&samples, stride);
                    assert!(distance > stride * 2.0, "{action:?} {distance}");
                    assert!(error <= 2.0, "{species:?} {size} {action:?}: {error}");
                    worst = worst.max(error);
                    cases += 1;
                }
            }
        }
    }
    println!("foot slide: worst {worst:.4}px over {cases} cases");
    assert_eq!(cases, 162);
}

#[test]
fn hidden_time_never_completes_hover_or_pairs_pass_through_clicks() {
    let mut sim = hovering();
    sim.tick(320);
    sim.input.hide = true;
    sim.tick(16);
    sim.input.summon = true;
    assert!(!sim.tick(800).input_window_enabled);

    let mut sim = hovering();
    sim.input.events.push(InputEvent::KeyActivity);
    click(&mut sim, 16);
    sim.input.fullscreen = Some(FullscreenSignal::Native(true));
    sim.tick(16);
    sim.input.fullscreen = Some(FullscreenSignal::Native(false));
    sim.tick(16);
    click(&mut sim, 100);
    assert_ne!(sim.out.action, ActionKind::Walk);
}

fn stroke_pet(mut config: PetConfig, dx: f32) -> Sim {
    config.activity_range = ActivityRange::Quiet;
    let mut sim = Sim::new(42, config);
    sim.engine.play(ActionKind::Sit);
    sim.input.cursor = sim.center();
    sim.tick(16);
    sim.tick(410);
    let center = sim.center();
    for factor in [-0.5, 0.0, 0.5, 0.0, -0.5] {
        sim.input.cursor.x = center.x + factor * dx * sim.size;
        sim.tick(65);
    }
    sim
}

#[test]
fn petting_responds_once_per_stroke_and_returns_to_rest() {
    for species in [
        PetSpecies::Cat,
        PetSpecies::Dog,
        PetSpecies::Rabbit,
        PetSpecies::Fox,
        PetSpecies::Bear,
        PetSpecies::Hamster,
    ] {
        for size_px in [64., 160., 320.] {
            let mut sim = stroke_pet(
                PetConfig {
                    species,
                    size_px,
                    ..Default::default()
                },
                0.25,
            );
            let comfort = sim.engine.stats().comfort;
            assert_eq!(comfort, sim.engine.stats().baseline.comfort + 0.025);
            sim.tick(0);
            let at = sim.out.position;
            assert!(sim.out.overlay.active);
            sim.tick(304);
            assert!(sim.out.overlay.blink_amount > 0.5);
            match species {
                PetSpecies::Cat => assert!(sim.out.overlay.head_yaw.abs() > 0.25),
                PetSpecies::Dog => assert!(sim.out.overlay.tail_flick.abs() > 0.25),
                PetSpecies::Rabbit | PetSpecies::Fox | PetSpecies::Bear | PetSpecies::Hamster => {
                    assert!(sim.out.overlay.ear_twitch.abs() > 0.25)
                }
            }
            sim.run(800);
            assert_eq!(sim.out.position, at);
            assert_eq!(sim.engine.stats().comfort, comfort);
            assert!(!sim.out.overlay.active);
            assert!(sim.out.next_wake_ms.unwrap() > sim.input.now_ms + 32);
        }
    }
}

#[test]
fn petting_ignores_jitter_and_stops_on_interrupts() {
    let jitter = stroke_pet(PetConfig::default(), 0.035);
    assert_eq!(
        jitter.engine.stats().comfort,
        jitter.engine.stats().baseline.comfort
    );
    assert!(!jitter.out.overlay.active);
    let quiet = stroke_pet(
        PetConfig {
            reduced_motion: true,
            ..Default::default()
        },
        0.25,
    );
    assert!(!quiet.out.overlay.active);
    for interrupt in 0..6 {
        let mut sim = stroke_pet(PetConfig::default(), 0.25);
        assert!(sim.out.overlay.active);
        match interrupt {
            0 => sim.engine.set_click_through(true),
            1 => sim.input.events.push(InputEvent::KeyActivity),
            2 => sim.input.primary_down = true,
            4 => sim.engine.set_config(PetConfig {
                reduced_motion: true,
                ..Default::default()
            }),
            3 => sim.engine.set_config(PetConfig {
                size_px: 64.,
                ..Default::default()
            }),
            _ => sim.input.hide = true,
        }
        assert!(!sim.tick(32).overlay.active);
    }
}

#[test]
fn two_nearby_taps_answer_with_a_paw_without_delaying_the_first_look() {
    for species in [
        PetSpecies::Cat,
        PetSpecies::Dog,
        PetSpecies::Rabbit,
        PetSpecies::Fox,
        PetSpecies::Bear,
        PetSpecies::Hamster,
    ] {
        let mut sim = Sim::new(
            35,
            PetConfig {
                species,
                ..Default::default()
            },
        );
        sim.engine.play(ActionKind::Sit);
        sim.input.shift_down = true;
        let at = sim.out.position;
        assert!(click(&mut sim, 16));
        assert_eq!(sim.out.action, ActionKind::LookAt);
        assert!(click(&mut sim, 200));
        assert_eq!(sim.out.action, ActionKind::PawTap);
        sim.run(400);
        assert_eq!(sim.out.action, ActionKind::PawTap);
        assert_eq!(sim.out.position, at);
        assert!(sim.out.hold.is_none());
        sim.grab(GrabZone::Belly);
        assert!(sim.out.hold.is_some());
    }
}

#[test]
fn taps_do_not_pair_across_distance_time_or_interrupted_input() {
    for gap in 0..8 {
        let mut sim = hovering();
        sim.input.shift_down = true;
        click(&mut sim, 16);
        match gap {
            0 => {
                sim.tick(500);
            }
            1 => {
                sim.input.input_lost = true;
                sim.tick(16);
            }
            2 => {
                sim.input.events.push(InputEvent::KeyActivity);
                sim.tick(16);
            }
            3 => {
                sim.engine.set_click_through(true);
                sim.engine.set_click_through(false);
            }
            4 => {
                sim.input.events.push(InputEvent::SecondaryDown);
                sim.tick(16);
            }
            5 => {
                sim.input.cursor.x += 40.;
            }
            6 => {
                sim.engine.set_config(PetConfig {
                    reduced_motion: true,
                    ..Default::default()
                });
            }
            _ => {}
        }
        sim.input.primary_down = true;
        sim.input.events.push(InputEvent::PrimaryDown);
        sim.tick(16);
        sim.input.primary_down = false;
        if gap != 7 {
            sim.input.events.push(InputEvent::PrimaryUp);
        }
        sim.tick(16);
        assert_ne!(sim.out.action, ActionKind::PawTap, "case {gap}");
    }
}

#[test]
fn direct_grab_arms_immediately_except_while_typing() {
    let mut sim = Sim::new(
        40,
        PetConfig {
            direct_grab: true,
            ..PetConfig::default()
        },
    );
    sim.engine.play(ActionKind::Sit);
    sim.tick(16);
    sim.input.cursor = sim.center();
    sim.tick(16);
    assert!(sim.out.input_window_enabled);
    assert_eq!(sim.out.cursor_shape, CursorShape::Hand);

    sim.input.events.push(InputEvent::KeyActivity);
    sim.tick(16);
    assert!(!sim.out.input_window_enabled);
}

#[test]
fn secondary_dynamics_bounces_on_landing_and_settles_to_zero() {
    let mut sim = Sim::new(41, PetConfig::default());
    assert!(sim.engine.play(ActionKind::Land));
    let mut peak_squash = 0.0_f32;
    for _ in 0..20 {
        sim.tick(16);
        peak_squash = peak_squash.max(sim.out.overlay.secondary.squash.abs());
    }
    assert!(peak_squash > 0.04, "expected landing squash: {peak_squash}");
    sim.engine.play(ActionKind::Sit);
    sim.run(2_500);
    assert_eq!(sim.out.overlay.secondary.squash, 0.0);
    assert_eq!(sim.out.overlay.secondary.ear_bounce, 0.0);
    assert_eq!(sim.out.overlay.secondary.tail_follow, 0.0);
}
