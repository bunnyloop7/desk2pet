mod common;

use common::Sim;
use pet_core::{
    recommended_cursor_poll_hz, wiggle_stroke_threshold, ActionKind, InterestBand, InterestTracker,
    LureMood, LureSample, PetConfig, Point, Rng64,
};

const DISPLAYS: [(f32, f32); 3] = [(1440.0, 900.0), (1920.0, 1080.0), (3840.0, 2160.0)];
const FREQUENCIES: [f32; 4] = [2.0, 3.0, 4.0, 5.0];
const NEUTRAL: LureMood = LureMood {
    sleepiness: 0.0,
    boredom: 0.0,
};

fn sample(now_ms: u64, cursor: Point, pet: Point, diagonal: f32) -> LureSample {
    LureSample {
        now_ms,
        cursor,
        pet,
        display_diagonal: diagonal,
        primary_down: false,
        working: false,
        ms_since_click_or_key: None,
    }
}

fn wiggle_at(start: u64, now: u64, base: Point, amplitude: f32, frequency: f32) -> Point {
    let t = (now - start) as f32 / 1000.0;
    Point::new(
        base.x + amplitude * (std::f32::consts::TAU * frequency * t).sin(),
        base.y,
    )
}

struct Trial {
    detected_ms: Option<u64>,
    first_look_ms: u64,
}

fn trial(
    display: (f32, f32),
    frequency: f32,
    stroke_factor: f32,
    phase: u64,
    action: ActionKind,
    approach_from_far: bool,
) -> Trial {
    let diagonal = display.0.hypot(display.1);
    let pet = Point::new(display.0 / 2.0, display.1 / 2.0);
    let amplitude = stroke_factor * wiggle_stroke_threshold(diagonal) / 2.0;
    let base = Point::new(pet.x + 120.0, pet.y);
    let rest = if approach_from_far {
        Point::new(pet.x + 700.0, pet.y)
    } else {
        base
    };
    let start = 10_000 + phase * 53;
    let mood = if action == ActionKind::Sleep {
        LureMood {
            sleepiness: 1.0,
            boredom: 0.0,
        }
    } else {
        NEUTRAL
    };
    let mut tracker = InterestTracker::default();
    let mut now = 0;
    let mut first_look_ms = None;
    let mut detected_ms = None;
    while now <= start + 2000 {
        let (cursor, idle) = if now < start {
            (rest, now)
        } else {
            (wiggle_at(start, now, base, amplitude, frequency), 0)
        };
        let event = tracker.observe(&sample(now, cursor, pet, diagonal), mood);
        if now >= start {
            first_look_ms.get_or_insert(now - start);
            if event.wiggle {
                detected_ms.get_or_insert(now - start);
            }
        }
        let hz = recommended_cursor_poll_hz(false, action, cursor.distance_to(pet), idle);
        now += 1000 / u64::from(hz);
    }
    Trial {
        detected_ms,
        first_look_ms: first_look_ms.unwrap_or(u64::MAX),
    }
}

#[test]
fn deliberate_wiggles_are_detected_awake_and_asleep() {
    let mut hits = [0u32; 2];
    let mut first_look = [0u64; 2];
    let (mut total, mut paired, mut worst_lag) = (0u32, 0u32, i64::MIN);
    for display in DISPLAYS {
        for frequency in FREQUENCIES {
            for factor in [1.6, 2.5, 4.0] {
                for phase in 0..10 {
                    for approach in [true, false] {
                        let [awake, asleep] = [ActionKind::Sit, ActionKind::Sleep].map(|action| {
                            trial(display, frequency, factor, phase, action, approach)
                        });
                        total += 1;
                        for (slot, result) in [&awake, &asleep].into_iter().enumerate() {
                            hits[slot] += u32::from(result.detected_ms.is_some());
                            first_look[slot] = first_look[slot].max(result.first_look_ms);
                        }
                        if let (Some(a), Some(s)) = (awake.detected_ms, asleep.detected_ms) {
                            paired += 1;
                            worst_lag = worst_lag.max(s as i64 - a as i64);
                        }
                    }
                }
            }
        }
    }
    for (slot, label) in ["awake", "asleep"].into_iter().enumerate() {
        let rate = hits[slot] as f32 / total as f32;
        println!(
            "wiggle {label}: {}/{total} = {rate:.4}, first look <= {}ms",
            hits[slot], first_look[slot]
        );
        assert!(rate >= 0.95, "{label} rate {rate}");
        assert!(
            first_look[slot] <= 500,
            "{label} first look {}",
            first_look[slot]
        );
    }
    println!("asleep detection lags awake by <= {worst_lag}ms over {paired} paired trials");
    assert!(paired as f32 >= total as f32 * 0.95);
    assert!(worst_lag <= 500, "asleep lag {worst_lag}");
}

#[test]
fn stroke_threshold_follows_display_diagonal() {
    assert_eq!(wiggle_stroke_threshold(500.0), 12.0);
    assert!((wiggle_stroke_threshold(2000.0) - 28.0).abs() < 1e-4);
    assert_eq!(wiggle_stroke_threshold(5000.0), 44.0);
}

#[test]
fn micro_jitter_never_lures() {
    let mut rng = Rng64::new(7);
    let mut false_triggers = 0;
    for run in 0..300u64 {
        let display = DISPLAYS[run as usize % 3];
        let diagonal = display.0.hypot(display.1);
        let pet = Point::new(display.0 / 2.0, display.1 / 2.0);
        let base = Point::new(pet.x + 40.0 + (run % 200) as f32, pet.y);
        let mut tracker = InterestTracker::default();
        let mut triggered = false;
        for tick in 0..300u64 {
            let cursor = Point::new(
                base.x + rng.range_f32(-4.9, 4.9),
                base.y + rng.range_f32(-4.9, 4.9),
            );
            let event = tracker.observe(&sample(tick * 33, cursor, pet, diagonal), NEUTRAL);
            triggered |= event.wiggle || tracker.interest >= 0.2;
        }
        false_triggers += u32::from(triggered);
    }
    assert_eq!(false_triggers, 0);
}

#[test]
fn fast_flyby_never_lures() {
    let mut false_triggers = 0;
    for run in 0..300u64 {
        let display = DISPLAYS[run as usize % 3];
        let diagonal = display.0.hypot(display.1);
        let pet = Point::new(display.0 / 2.0, display.1 / 2.0);
        let speed = 1600.0 + (run % 50) as f32 * 90.0;
        let height = (run % 7) as f32 * 40.0 - 120.0;
        let interval = [16, 33, 100][run as usize % 3];
        let mut tracker = InterestTracker::default();
        let mut triggered = false;
        let mut now = 0;
        loop {
            let x = pet.x - 600.0 + speed * now as f32 / 1000.0;
            let cursor = Point::new(x, pet.y + height);
            let event = tracker.observe(&sample(now, cursor, pet, diagonal), NEUTRAL);
            triggered |= event.wiggle || tracker.interest > 0.0;
            if x > pet.x + 600.0 {
                break;
            }
            now += interval;
        }
        false_triggers += u32::from(triggered);
    }
    assert_eq!(false_triggers, 0);
}

fn wiggle_for(
    tracker: &mut InterestTracker,
    from_ms: u64,
    edit: impl Fn(u64, &mut LureSample),
) -> u32 {
    let pet = Point::new(700.0, 500.0);
    let base = Point::new(820.0, 500.0);
    let mut hits = 0;
    for tick in 0..30u64 {
        let now = from_ms + tick * 33;
        let cursor = wiggle_at(from_ms, now, base, 60.0, 3.0);
        let mut frame = sample(now, cursor, pet, 1700.0);
        edit(now, &mut frame);
        hits += u32::from(tracker.observe(&frame, NEUTRAL).wiggle);
    }
    hits
}

#[test]
fn working_state_suppresses_gain_until_one_second_after_input() {
    let mut tracker = InterestTracker::default();
    let recent = wiggle_for(&mut tracker, 0, |_, frame| {
        frame.working = true;
        frame.ms_since_click_or_key = Some(999);
    });
    assert_eq!((recent, tracker.interest), (0, 0.0));
    let resumed = wiggle_for(&mut tracker, 2_000, |_, frame| {
        frame.working = true;
        frame.ms_since_click_or_key = Some(1_000);
    });
    assert!(resumed >= 1 && tracker.interest >= 0.4);

    let mut pressed = InterestTracker::default();
    let hits = wiggle_for(&mut pressed, 0, |_, frame| frame.primary_down = true);
    assert_eq!((hits, pressed.interest), (0, 0.0));

    let mut dwelling = InterestTracker::default();
    for tick in 0..100 {
        let mut frame = sample(
            tick * 33,
            Point::new(800.0, 500.0),
            Point::new(700.0, 500.0),
            1700.0,
        );
        frame.working = true;
        frame.ms_since_click_or_key = Some(1_500);
        dwelling.observe(&frame, NEUTRAL);
    }
    assert_eq!(dwelling.interest, 0.0);
}

#[test]
fn dwell_approach_decay_bands_and_mood() {
    let pet = Point::new(700.0, 500.0);
    let mut dwell = InterestTracker::default();
    for tick in 0..40 {
        dwell.observe(
            &sample(tick * 33, Point::new(800.0, 500.0), pet, 1700.0),
            NEUTRAL,
        );
    }
    assert!(
        (0.12..=0.151).contains(&dwell.interest),
        "{}",
        dwell.interest
    );

    let mut approach = InterestTracker::default();
    for tick in 0..34 {
        let cursor = Point::new(970.0 - tick as f32 * 5.0, 500.0);
        approach.observe(&sample(tick * 33, cursor, pet, 1700.0), NEUTRAL);
    }
    assert!(
        (0.05..=0.12).contains(&approach.interest),
        "{}",
        approach.interest
    );

    let mut decay = InterestTracker::with_interest(0.8);
    let far = Point::new(3000.0, 500.0);
    decay.observe(&sample(0, far, pet, 1700.0), NEUTRAL);
    decay.observe(&sample(4_000, far, pet, 1700.0), NEUTRAL);
    assert!((decay.interest - 0.4).abs() < 1e-3);

    for (interest, band) in [
        (0.0, InterestBand::Ignore),
        (0.2, InterestBand::Glance),
        (0.4, InterestBand::Look),
        (0.6, InterestBand::Stalk),
        (0.8, InterestBand::Follow),
    ] {
        assert_eq!(InterestBand::of(interest), band);
    }

    let gain = |mood: LureMood| {
        let mut tracker = InterestTracker::default();
        for tick in 0..40 {
            tracker.observe(
                &sample(tick * 33, Point::new(800.0, 500.0), pet, 1700.0),
                mood,
            );
        }
        tracker.interest
    };
    let sleepy = gain(LureMood {
        sleepiness: 1.0,
        boredom: 0.0,
    });
    let bored = gain(LureMood {
        sleepiness: 0.0,
        boredom: 1.0,
    });
    assert!(sleepy < gain(NEUTRAL) && gain(NEUTRAL) < bored);
}

#[test]
fn catch_starts_a_cooldown_that_blocks_gain() {
    let mut tracker = InterestTracker::default();
    wiggle_for(&mut tracker, 0, |_, _| {});
    tracker.on_caught(1_000, 20_000);
    assert_eq!(tracker.interest, 0.0);
    assert_eq!(wiggle_for(&mut tracker, 2_000, |_, _| {}), 0);
    assert!(wiggle_for(&mut tracker, 22_000, |_, _| {}) >= 1);
}

#[test]
fn poll_rate_table() {
    let far = |action| recommended_cursor_poll_hz(false, action, 900.0, 0);
    assert_eq!(
        recommended_cursor_poll_hz(true, ActionKind::Walk, 10.0, 0),
        0
    );
    assert_eq!(far(ActionKind::Sleep), 2);
    assert_eq!(far(ActionKind::Sit), 5);
    assert_eq!(far(ActionKind::Loaf), 5);
    assert_eq!(far(ActionKind::LookAt), 15);
    assert_eq!(far(ActionKind::Walk), 10);
    assert_eq!(far(ActionKind::Jump), 10);
    assert_eq!(far(ActionKind::Climb), 10);
    assert_eq!(far(ActionKind::Stalk), 60);
    assert_eq!(far(ActionKind::HoldBelly), 60);
    assert_eq!(
        recommended_cursor_poll_hz(false, ActionKind::Sleep, 399.0, 1999),
        30
    );
    assert_eq!(
        recommended_cursor_poll_hz(false, ActionKind::Sleep, 399.0, 2001),
        2
    );
    assert_eq!(
        recommended_cursor_poll_hz(false, ActionKind::Stalk, 10.0, 0),
        60
    );
}

fn engine_wiggle(sim: &mut Sim, ms: u64) {
    let center = sim.center();
    let base = Point::new(center.x + 150.0, center.y);
    let start = sim.input.now_ms;
    while sim.input.now_ms < start + ms {
        sim.input.cursor = wiggle_at(start, sim.input.now_ms + 33, base, 50.0, 3.0);
        sim.tick(33);
    }
}

#[test]
fn wiggle_wakes_a_sleeping_engine_pet_which_follows_catches_and_loses_interest() {
    let mut sim = Sim::new(11, PetConfig::default());
    sim.engine.play(ActionKind::Sleep);
    sim.run(500);
    assert!(sim.out.asleep);
    engine_wiggle(&mut sim, 700);
    assert!(!sim.out.asleep);
    engine_wiggle(&mut sim, 1_500);
    assert!(sim.out.interest >= 0.8, "{}", sim.out.interest);
    let mut caught = false;
    let rest = Point::new(sim.center().x + 250.0, sim.center().y);
    sim.input.cursor = rest;
    for _ in 0..300 {
        sim.tick(16);
        if sim.out.action == ActionKind::PawTap {
            caught = true;
            let gap = sim.center().distance_to(rest);
            assert!((60.0..=90.0).contains(&gap), "gap {gap}");
            break;
        }
    }
    assert!(caught);
    assert_eq!(sim.out.interest, 0.0);
    sim.run(1_500);
    engine_wiggle(&mut sim, 2_000);
    assert_eq!(sim.out.interest, 0.0);
}

#[test]
fn follow_is_abandoned_when_the_cursor_leaves() {
    let mut sim = Sim::new(12, PetConfig::default());
    sim.engine.play(ActionKind::Sit);
    sim.run(500);
    engine_wiggle(&mut sim, 2_000);
    assert!(sim.out.interest >= 0.8);
    sim.input.cursor = Point::new(sim.center().x - 1_000.0, 40.0);
    sim.tick(16);
    sim.tick(16);
    assert_eq!(sim.out.action, ActionKind::Sit);
    assert_eq!(sim.out.interest, 0.0);

    let mut sim = Sim::new(12, PetConfig::default());
    sim.engine.play(ActionKind::Sit);
    sim.run(500);
    engine_wiggle(&mut sim, 2_000);
    assert!(sim.out.interest >= 0.8);
    let center = sim.center();
    for step in 0..=10 {
        sim.input.cursor = Point::new(center.x - 400.0 + step as f32 * 80.0, center.y);
        sim.tick(16);
    }
    assert!(sim.center().distance_to(sim.input.cursor) < 900.0);
    assert_eq!(sim.out.action, ActionKind::Sit);
    assert_eq!(sim.out.interest, 0.0);
}

#[test]
fn turning_stops_on_hide_and_respects_reduced_motion() {
    for reduced_motion in [false, true] {
        let mut sim = Sim::new(
            14,
            PetConfig {
                reduced_motion,
                ..PetConfig::default()
            },
        );
        sim.input.cursor = Point::new(sim.center().x - 330.0, sim.center().y);
        sim.input.summon = true;
        let out = sim.tick(16);
        assert_eq!(out.overlay.tracking.turn.is_some(), !reduced_motion);
        sim.input.hide = true;
        let out = sim.tick(16);
        assert!(!out.visible && out.next_wake_ms.is_none());
        assert_eq!(out.overlay.tracking, Default::default());
        sim.input.summon = true;
        let out = sim.tick(16);
        assert!(out.visible && out.overlay.tracking.turn.is_none());
    }
}

#[test]
fn a_close_glance_settles_without_a_chase_or_continuous_redraw() {
    let mut sim = Sim::new(13, PetConfig::default());
    assert!(sim.engine.play(ActionKind::Sit));
    sim.run(300);
    let center = sim.center();
    sim.input.cursor = Point::new(center.x + 108.0, center.y - 36.0);
    let glance = sim.tick(16);
    assert!(glance.overlay.tracking.eyes.x > glance.overlay.tracking.head.x);
    assert!(glance.overlay.tracking.eyes.y < 0.0);
    assert_eq!(sim.out.next_wake_ms, Some(sim.input.now_ms + 16));
    sim.run(600);
    assert_eq!(sim.center(), center);
    assert_eq!(sim.out.action, ActionKind::Sit);
    assert!(sim.out.next_wake_ms.unwrap() > sim.input.now_ms + 100);
    let still = sim.out.overlay;
    assert_eq!(sim.tick(64).overlay, still);
    assert_eq!(sim.out.phase, 0.0);
    sim.engine.set_click_through(true);
    sim.run(600);
    assert_eq!(sim.out.overlay.tracking, Default::default());
}

#[test]
fn a_cursor_inside_the_follow_band_lets_a_bound_land_before_the_next_chase() {
    let mut sim = Sim::new(
        11,
        PetConfig {
            species: pet_core::PetSpecies::Rabbit,
            ..Default::default()
        },
    );
    sim.engine.play(ActionKind::Sit);
    sim.run(500);
    engine_wiggle(&mut sim, 2000);
    assert!(sim.out.interest >= 0.8);
    // A pointer that keeps moving within reach does not trigger a catch.
    for i in 0..32 {
        let p = sim.center();
        sim.input.cursor = Point::new(p.x + 74.0 + (i % 2) as f32 * 2.0, p.y);
        sim.tick(16);
    }
    assert_eq!(sim.out.action, ActionKind::Stand);
    assert!(sim.out.blend.is_none());
    let x = sim.out.position.x;
    sim.input.cursor = Point::new(sim.center().x + 200.0, sim.center().y);
    sim.run(190);
    assert!(sim.out.position.x > x);
    assert!(sim.out.action.is_stride_locked());
}
