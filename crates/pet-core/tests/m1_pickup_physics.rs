mod common;

use common::{main_display, window, Sim};
use pet_core::{
    hit_test_grab_zone, hold_milestone, ActionKind, Facing, Footprint, GrabZone, HoldMilestone,
    HoldPhysics, PetConfig, PetSpecies, Point, Rect, Rng64, ShellRequest, TrackedWindowEvent,
};

const SPECIES: [(PetSpecies, f32); 6] = [
    (PetSpecies::Cat, 1.6),
    (PetSpecies::Dog, 1.1),
    (PetSpecies::Rabbit, 1.2),
    (PetSpecies::Fox, 1.38),
    (PetSpecies::Bear, 1.15),
    (PetSpecies::Hamster, 1.24),
];
const ZONES: [GrabZone; 5] = [
    GrabZone::Scruff,
    GrabZone::Armpits,
    GrabZone::Belly,
    GrabZone::Bottom,
    GrabZone::Tail,
];

#[test]
fn profiles_match_species_traits() {
    let cat = PetSpecies::Cat.body_profile(240.0);
    assert_eq!((cat.max_stretch, cat.sag, cat.stride_px), (1.6, 0.85, 44.0));
    assert_eq!(cat.ungrabbable, [GrabZone::Tail]);
    assert_eq!(PetSpecies::Cat.body_profile(120.0).stride_px, 22.0);
    let dog = PetSpecies::Dog.body_profile(240.0);
    assert_eq!((dog.max_stretch, dog.sag), (1.1, 0.25));
    assert_eq!(dog.ungrabbable, [GrabZone::Tail, GrabZone::Scruff]);
    let rabbit = PetSpecies::Rabbit.body_profile(240.0);
    assert_eq!((rabbit.max_stretch, rabbit.sag), (1.2, 0.55));
    let fox = PetSpecies::Fox.body_profile(240.0);
    assert_eq!((fox.max_stretch, fox.sag), (1.38, 0.58));
    assert_eq!(fox.ungrabbable, [GrabZone::Tail]);
    let bear = PetSpecies::Bear.body_profile(240.0);
    assert_eq!((bear.max_stretch, bear.sag), (1.15, 0.42));
    assert_eq!(bear.ungrabbable, [GrabZone::Tail, GrabZone::Scruff]);
    let hamster = PetSpecies::Hamster.body_profile(240.0);
    assert_eq!((hamster.max_stretch, hamster.sag), (1.24, 0.62));
    assert_eq!(hamster.ungrabbable, [GrabZone::Tail, GrabZone::Scruff]);
}

#[test]
fn thousand_hertz_shake_stays_bounded() {
    for (species, max_stretch) in SPECIES {
        let profile = species.body_profile(240.0);
        let mut rng = Rng64::new(3);
        let start = Point::new(700.0, 500.0);
        let offset = Point::new(-30.0, 90.0);
        let mut physics = HoldPhysics::new(
            GrabZone::Armpits,
            &profile,
            0,
            start,
            Point::new(start.x + offset.x, start.y + offset.y),
        );
        let mut previous = physics.update(0, start);
        let (mut peak, mut spikes) = (1.0f32, 0);
        for now in 1..=10_000u64 {
            let cursor = Point::new(
                700.0 + 300.0 * (now as f32 * 0.05).sin() + rng.range_f32(-80.0, 80.0),
                500.0 + 200.0 * (now as f32 * 0.037).cos() + rng.range_f32(-80.0, 80.0),
            );
            let pose = physics.update(now, cursor);
            assert!(pose.stretch.is_finite() && pose.swing_angle.is_finite());
            assert!(pose.limb_lag.is_finite() && pose.width_ratio.is_finite());
            assert!(
                (1.0..=max_stretch).contains(&pose.stretch),
                "{}",
                pose.stretch
            );
            assert!((pose.width_ratio - 1.0 / pose.stretch.sqrt()).abs() < 1e-5);
            assert!((pose.position.x - cursor.x - offset.x).abs() < 0.01);
            assert!((pose.position.y - cursor.y - offset.y).abs() < 0.01);
            spikes += u32::from(
                (pose.swing_angle - previous.swing_angle).abs() > 0.15
                    || (pose.stretch - previous.stretch).abs() > 0.1,
            );
            peak = peak.max(pose.stretch);
            previous = pose;
        }
        println!("{species:?} 1000Hz: peak stretch {peak:.3}, spikes {spikes}");
        assert_eq!(spikes, 0);
    }
}

#[test]
fn thousand_hertz_shake_through_the_engine_uses_the_latest_sample_per_frame() {
    for (species, max_stretch) in SPECIES {
        let mut sim = Sim::new(
            3,
            PetConfig {
                species,
                ..PetConfig::default()
            },
        );
        sim.grab(GrabZone::Armpits);
        let anchor = sim.input.cursor;
        let offset = Point::new(sim.out.position.x - anchor.x, sim.out.position.y - anchor.y);
        let mut rng = Rng64::new(9);
        let mut previous = sim.out.hold.expect("held");
        let (mut samples, mut frames, mut spikes, mut peak) = (0u32, 0u32, 0u32, 1.0f32);
        for ms in 1..=10_000u64 {
            sim.input.cursor = Point::new(
                anchor.x + 300.0 * (ms as f32 * 0.05).sin() + rng.range_f32(-80.0, 80.0),
                anchor.y + 200.0 * (ms as f32 * 0.037).cos() + rng.range_f32(-80.0, 80.0),
            );
            samples += 1;
            if ms % 16 != 0 {
                continue;
            }
            sim.tick(16);
            frames += 1;
            let pose = sim.out.hold.expect("still held");
            let cursor = sim.input.cursor;
            assert!(pose.stretch.is_finite() && pose.swing_angle.is_finite());
            assert!(pose.limb_lag.is_finite() && pose.width_ratio.is_finite());
            assert!(
                (1.0..=max_stretch).contains(&pose.stretch),
                "{}",
                pose.stretch
            );
            assert!((pose.position.x - cursor.x - offset.x).abs() < 0.01);
            assert!((pose.position.y - cursor.y - offset.y).abs() < 0.01);
            assert_eq!(sim.out.position, pose.position);
            spikes += u32::from(
                (pose.swing_angle - previous.swing_angle).abs() > 0.15
                    || (pose.stretch - previous.stretch).abs() > 0.1,
            );
            peak = peak.max(pose.stretch);
            previous = pose;
        }
        println!("{species:?} engine 1000Hz: {samples} samples, {frames} frames, peak stretch {peak:.3}, spikes {spikes}");
        assert_eq!((samples, frames, spikes), (10_000, 625, 0));
    }
}

#[test]
fn half_second_stall_does_not_explode() {
    for (species, max_stretch) in SPECIES {
        let profile = species.body_profile(240.0);
        let start = Point::new(700.0, 500.0);
        let mut physics = HoldPhysics::new(GrabZone::Scruff, &profile, 0, start, start);
        let mut before = physics.update(0, start);
        for frame in 1..60u64 {
            before = physics.update(frame * 16, Point::new(700.0 + frame as f32 * 9.0, 500.0));
        }
        let resumed = 59 * 16 + 500;
        let after = physics.update(resumed, Point::new(100.0, 90.0));
        assert!((after.swing_angle - before.swing_angle).abs() < 0.5);
        assert!((1.0..=max_stretch).contains(&after.stretch));
        for frame in 1..200u64 {
            let pose = physics.update(resumed + frame * 16, Point::new(100.0, 90.0));
            assert!((1.0..=max_stretch).contains(&pose.stretch));
            assert!(pose.swing_angle.is_finite() && pose.swing_angle.abs() <= 1.2);
        }
        assert_eq!(physics.release_velocity(), Point::default());

        let mut sim = Sim::new(
            8,
            PetConfig {
                species,
                ..PetConfig::default()
            },
        );
        sim.grab(GrabZone::Belly);
        for _ in 0..30 {
            sim.input.cursor.x += 9.0;
            sim.tick(16);
        }
        let before = sim.out.hold.expect("held");
        let offset = Point::new(
            before.position.x - sim.input.cursor.x,
            before.position.y - sim.input.cursor.y,
        );
        sim.input.cursor = Point::new(100.0, 90.0);
        sim.tick(500);
        let after = sim.out.hold.expect("still held after the stall");
        assert!((after.swing_angle - before.swing_angle).abs() < 0.5);
        assert!((1.0..=max_stretch).contains(&after.stretch));
        assert!((after.position.x - 100.0 - offset.x).abs() < 0.01);
        assert!((after.position.y - 90.0 - offset.y).abs() < 0.01);
        for _ in 0..100 {
            sim.tick(16);
            let pose = sim.out.hold.expect("held");
            assert!((1.0..=max_stretch).contains(&pose.stretch));
            assert!(pose.swing_angle.is_finite() && pose.swing_angle.abs() <= 1.2);
        }
    }
}

#[test]
fn every_zone_offers_a_24px_target() {
    for size in [48.0, 64.0, 96.0, 128.0, 160.0, 240.0, 320.0] {
        for facing in [Facing::Left, Facing::Right] {
            for (species, _) in SPECIES {
                let profile = species.body_profile(size);
                for zone in ZONES {
                    if zone == GrabZone::Scruff
                        && !matches!(species, PetSpecies::Cat | PetSpecies::Fox)
                    {
                        continue;
                    }
                    // Every lift must fit in the real input window. The tail
                    // only startles the pet and cannot initiate a lift.
                    let padding = if size >= 64.0 && zone != GrabZone::Tail {
                        0
                    } else {
                        48
                    };
                    let low = -padding;
                    let high = size as i32 + padding;
                    let mut runs = vec![0u32; (high - low) as usize];
                    let mut square = false;
                    for y in low..high {
                        let mut width = 0;
                        for x in low..high {
                            let point = Point::new(x as f32 + 0.5, y as f32 + 0.5);
                            let index = (x - low) as usize;
                            let hit = hit_test_grab_zone(point, size, facing, &profile) == zone;
                            runs[index] = if hit { runs[index] + 1 } else { 0 };
                            width = if runs[index] >= 24 { width + 1 } else { 0 };
                            square |= width >= 24;
                        }
                    }
                    assert!(square, "{species:?} {size} {facing:?} {zone:?}");
                }
            }
        }
    }
}

#[test]
fn ambiguous_hits_resolve_to_bottom_and_blocked_zones_redirect() {
    let cat = PetSpecies::Cat.body_profile(240.0);
    for point in [Point::new(-500.0, -500.0), Point::new(150.0, 10.0)] {
        assert_eq!(
            hit_test_grab_zone(point, 240.0, Facing::Right, &cat),
            GrabZone::Bottom
        );
    }
    let scruff = Point::new(220.0, 40.0);
    assert_eq!(
        hit_test_grab_zone(scruff, 240.0, Facing::Right, &cat),
        GrabZone::Scruff
    );
    assert_eq!(
        hit_test_grab_zone(Point::new(20.0, 40.0), 240.0, Facing::Left, &cat),
        GrabZone::Scruff
    );
    for species in [
        PetSpecies::Dog,
        PetSpecies::Rabbit,
        PetSpecies::Bear,
        PetSpecies::Hamster,
    ] {
        let profile = species.body_profile(240.0);
        assert_eq!(
            hit_test_grab_zone(scruff, 240.0, Facing::Right, &profile),
            GrabZone::Armpits
        );
    }
}

#[test]
fn hold_milestones() {
    use GrabZone::{Armpits, Belly, Bottom, Scruff};
    use HoldMilestone::{Asleep, Calm, Escape, Kick, Purr, Squirm, Wiggle};
    for (zone, held_ms, expected) in [
        (Scruff, 2_999, Calm),
        (Scruff, 3_000, Squirm),
        (Scruff, 6_000, Escape),
        (Armpits, 7_999, Calm),
        (Armpits, 8_000, Kick),
        (Belly, 8_000, Wiggle),
        (Bottom, 0, Purr),
        (Bottom, 20_000, Asleep),
    ] {
        assert_eq!(
            hold_milestone(zone, held_ms),
            expected,
            "{zone:?} {held_ms}"
        );
    }
}

#[test]
fn tail_grab_never_lifts() {
    for (species, _) in SPECIES {
        let mut sim = Sim::new(
            1,
            PetConfig {
                species,
                ..PetConfig::default()
            },
        );
        sim.engine.play(ActionKind::Sit);
        sim.run(400);
        let before = sim.out.position;
        sim.grab(GrabZone::Tail);
        sim.input.cursor.y -= 200.0;
        sim.run(200);
        assert!(sim.out.hold.is_none());
        assert_eq!(sim.out.action, ActionKind::Startle);
        assert_eq!(sim.out.position, before);
    }
}

#[test]
fn sleeping_pet_held_by_bottom_stays_asleep() {
    let mut sim = Sim::new(2, PetConfig::default());
    sim.engine.play(ActionKind::Sleep);
    sim.run(400);
    sim.grab(GrabZone::Bottom);
    sim.run(2_000);
    assert_eq!(sim.out.action, ActionKind::HoldBottom);
    assert!(sim.out.asleep);
    sim.release();
    sim.run(2_000);
    assert_eq!(sim.out.action, ActionKind::Sleep);

    sim.engine.play(ActionKind::Sleep);
    sim.run(400);
    sim.grab(GrabZone::Armpits);
    sim.run(400);
    assert!(!sim.out.asleep);
}

#[test]
fn bottom_hold_purrs_then_sleeps() {
    let mut sim = Sim::new(2, PetConfig::default());
    sim.grab(GrabZone::Bottom);
    sim.run(1_000);
    assert_eq!(sim.out.milestone, Some(HoldMilestone::Purr));
    assert!(!sim.out.asleep);
    sim.run(20_000);
    assert!(sim.out.asleep);
}

#[test]
fn scruff_squirms_at_three_seconds_and_escapes_at_six() {
    let mut sim = Sim::new(4, PetConfig::default());
    sim.grab(GrabZone::Scruff);
    let grabbed = sim.input.now_ms;
    let (mut squirm, mut escape) = (None, None);
    while sim.input.now_ms < grabbed + 8_000 {
        sim.tick(16);
        if squirm.is_none() && sim.out.action == ActionKind::Squirm {
            squirm = Some(sim.input.now_ms - grabbed);
        }
        if escape.is_none() && sim.out.hold.is_none() {
            escape = Some(sim.input.now_ms - grabbed);
        }
    }
    let (squirm, escape) = (squirm.unwrap(), escape.unwrap());
    assert!((3_000..3_050).contains(&squirm), "{squirm}");
    assert!((6_000..6_050).contains(&escape), "{escape}");
}

#[test]
fn repeated_scruff_makes_the_pet_avoid_the_cursor_for_one_to_two_minutes() {
    let mut sim = Sim::new(4, PetConfig::default());
    let mut released = 0;
    for _ in 0..2 {
        sim.engine.play(ActionKind::Sit);
        sim.run(400);
        sim.grab(GrabZone::Scruff);
        sim.run(500);
        sim.release();
        released = sim.input.now_ms;
        sim.run(3_000);
    }
    let approach = |sim: &mut Sim| {
        sim.engine.play(ActionKind::Sit);
        sim.run(400);
        let cursor = Point::new(sim.center().x + 60.0, sim.center().y);
        sim.input.cursor = cursor;
        sim.run(3_000);
        let gap = sim.center().distance_to(cursor);
        sim.input.cursor = Point::new(10.0, 40.0);
        gap
    };
    let wait_until = |sim: &mut Sim, at: u64| {
        while sim.input.now_ms < at {
            sim.tick(16);
        }
    };
    assert!(approach(&mut sim) >= 180.0);
    wait_until(&mut sim, released + 56_000);
    assert!(approach(&mut sim) >= 180.0);
    wait_until(&mut sim, released + 121_000);
    assert!(approach(&mut sim) < 100.0);
}

#[test]
fn throw_is_capped_and_lands_inside_displays() {
    let display = main_display();
    let profile = PetSpecies::Cat.body_profile(240.0);
    let footprint = Footprint {
        half_width: 120.0,
        height: 240.0,
    };
    for (vx, vy) in [
        (20_000.0, 0.0),
        (-20_000.0, -9_000.0),
        (1_000.0, 400.0),
        (0.0, 9_000.0),
    ] {
        for x in [130.0, 750.0, 1_370.0] {
            let start = Point::new(x, 600.0);
            let mut physics = HoldPhysics::new(GrabZone::Belly, &profile, 0, start, start);
            let mut cursor = start;
            for frame in 1..=12u64 {
                cursor = Point::new(
                    x + vx * frame as f32 * 0.016,
                    600.0 + vy * frame as f32 * 0.016,
                );
                physics.update(frame * 16, cursor);
            }
            let release = physics.release(std::slice::from_ref(&display), footprint);
            assert!(
                (release.landing.x - release.from.x).abs() <= 400.0,
                "{cursor:?}"
            );
            assert!((120.0..=1_380.0).contains(&release.landing.x));
            assert!((270.0..=950.0).contains(&release.landing.y));
            assert_eq!(release.thrown, f32::hypot(vx, vy) > 600.0);
        }
    }
}

#[test]
fn flinging_the_engine_pet_flies_and_lands_on_screen() {
    let mut sim = Sim::new(9, PetConfig::default());
    sim.grab(GrabZone::Bottom);
    sim.run(300);
    for _ in 0..8 {
        sim.input.cursor.x += 60.0;
        sim.input.cursor.y -= 20.0;
        sim.tick(16);
    }
    let from = sim.out.position;
    sim.release();
    assert_eq!(sim.out.action, ActionKind::Fly);
    sim.run(1_500);
    assert!(sim.out.position.x - from.x > 0.0 && sim.out.position.x - from.x <= 400.0);
    assert!((120.0..=1_380.0).contains(&sim.out.position.x));
    assert!(sim.out.position.y <= 950.0);
}

#[test]
fn releasing_above_a_window_perches_on_it_and_rides_along() {
    let mut sim = Sim::new(10, PetConfig::default());
    sim.input.windows = Some(vec![window(6, 0, Rect::new(400.0, 600.0, 700.0, 300.0))]);
    sim.tick(16);
    sim.grab(GrabZone::Bottom);
    for _ in 0..30 {
        sim.input.cursor.y -= 15.0;
        sim.tick(16);
    }
    sim.run(300);
    assert!(sim.out.position.y < 560.0, "{:?}", sim.out.position);
    sim.release();
    assert!(sim.out.requests.contains(&ShellRequest::WatchWindow(6)));
    sim.run(1_500);
    assert!(
        (sim.out.position.y - 600.0).abs() < 1.0,
        "{:?}",
        sim.out.position
    );
    let before = sim.out.position;
    sim.input.window_events.push(TrackedWindowEvent::Moved {
        dx: 30.0,
        dy: -20.0,
        speed_px_s: 150.0,
    });
    sim.tick(16);
    assert_eq!(
        sim.out.position,
        Point::new(before.x + 30.0, before.y - 20.0)
    );
}

#[test]
fn lost_button_up_releases_cleanly() {
    for lost_flag in [false, true] {
        let mut sim = Sim::new(5, PetConfig::default());
        sim.grab(GrabZone::Belly);
        sim.run(500);
        if lost_flag {
            sim.input.input_lost = true;
        } else {
            sim.input.primary_down = false;
        }
        sim.tick(16);
        assert!(sim.out.hold.is_none());
        assert!(sim.out.requests.contains(&ShellRequest::ClearStuckHold));
        assert_ne!(sim.out.action, ActionKind::Fly);
        sim.input.primary_down = false;
        sim.input.shift_down = false;
        sim.run(3_000);
        assert!(sim.out.hold.is_none());
        assert!(
            (sim.out.position.y - 950.0).abs() < 1.0,
            "{:?}",
            sim.out.position
        );
    }
}

#[test]
fn lifting_during_a_turn_uses_the_side_that_was_pressed() {
    let mut sim = Sim::new(42, PetConfig::default());
    sim.input.cursor = Point::new(sim.center().x - 360.0, sim.center().y);
    sim.input.summon = true;
    sim.tick(16);
    assert_eq!(sim.out.facing, Facing::Right);
    let scruff = sim.zone_point(GrabZone::Scruff);
    sim.press(scruff);
    sim.run(96);
    assert_eq!(sim.out.facing, Facing::Left);
    sim.input.cursor.x += 12.0;
    sim.tick(16);
    assert_eq!(sim.engine.held_zone(), Some(GrabZone::Scruff));
}

#[test]
fn changing_species_drops_the_previous_grip_without_a_throw() {
    for species in [
        PetSpecies::Dog,
        PetSpecies::Rabbit,
        PetSpecies::Bear,
        PetSpecies::Hamster,
    ] {
        let mut sim = Sim::new(42, PetConfig::default());
        sim.grab(GrabZone::Scruff);
        sim.run(200);
        assert_eq!(sim.engine.held_zone(), Some(GrabZone::Scruff));
        sim.engine.set_config(PetConfig {
            species,
            ..Default::default()
        });
        let out = sim.tick(16);
        assert!(out.hold.is_none());
        assert!(out.requests.contains(&ShellRequest::ClearStuckHold));
        assert_ne!(out.action, ActionKind::Fly);
        sim.release();
        sim.run(500);
        let side = if sim.out.facing == Facing::Right {
            1.0
        } else {
            -1.0
        };
        sim.press(Point::new(
            sim.out.position.x + side * 100.0,
            sim.out.position.y - 200.0,
        ));
        sim.input.cursor.x += 10.0;
        sim.tick(16);
        assert_eq!(sim.engine.held_zone(), Some(GrabZone::Armpits));
    }
}

#[test]
fn multi_segment_hold_stabilizes_head_lags_lower_body_and_reaches_for_ledge() {
    let mut sim = Sim::new(19, PetConfig::default());
    sim.input.windows = Some(vec![window(12, 0, Rect::new(350.0, 560.0, 700.0, 300.0))]);
    sim.tick(16);
    sim.grab(GrabZone::Armpits);
    let mut saw_counter_tilt = false;
    let mut saw_hand_tilt = false;
    for _ in 0..14 {
        sim.input.cursor.x += 22.0;
        sim.input.cursor.y -= 18.0;
        sim.tick(16);
        let hold = sim.out.hold.expect("held");
        if hold.swing_angle.abs() > 0.05 && hold.head_tilt * hold.swing_angle < 0.0 {
            saw_counter_tilt = true;
        }
        if hold.hand_tilt.abs() > 0.02 {
            saw_hand_tilt = true;
        }
    }
    assert!(saw_counter_tilt, "head should counter-tilt against swing");
    assert!(saw_hand_tilt, "hand should tilt naturally with motion");

    // Bring paws within 30px above the window top at y = 560.
    let offset_y = sim.out.position.y - sim.input.cursor.y;
    let target_cursor_y = 540.0 - offset_y;
    for _ in 0..25 {
        sim.input.cursor.x = 620.0;
        sim.input.cursor.y += (target_cursor_y - sim.input.cursor.y) * 0.25;
        sim.tick(16);
    }
    let hold = sim.out.hold.expect("still held");
    assert!(
        hold.approach_ledge > 0.4,
        "expected paw reach near ledge, got {}",
        hold.approach_ledge
    );
}

#[test]
fn forgiving_drop_snaps_onto_box_slightly_above_paws_and_clings_to_window_side() {
    let mut sim = Sim::new(
        21,
        PetConfig {
            size_px: 120.0,
            ..PetConfig::default()
        },
    );
    let mut card = window(42, 0, Rect::new(400.0, 500.0, 220.0, 140.0));
    card.is_box = true;
    card.parent_window_id = Some(9);
    let parent = window(9, 0, Rect::new(200.0, 200.0, 900.0, 650.0));
    sim.input.windows = Some(vec![parent, card]);
    sim.tick(16);

    sim.grab(GrabZone::Bottom);
    let offset_y = sim.out.position.y - sim.input.cursor.y;
    let offset_x = sim.out.position.x - sim.input.cursor.x;
    // Lower paws 18px BELOW the box top (y=500 -> y=518) and release gently.
    for _ in 0..30 {
        sim.input.cursor.x += (510.0 - offset_x - sim.input.cursor.x) * 0.25;
        sim.input.cursor.y += (518.0 - offset_y - sim.input.cursor.y) * 0.25;
        sim.tick(16);
    }
    sim.run(200);
    sim.release();
    assert!(sim.out.requests.contains(&ShellRequest::WatchWindow(9)));
    sim.run(1_000);
    assert!(
        (sim.out.position.y - 500.0).abs() < 1.5,
        "expected snap onto box top y=500, got {:?}",
        sim.out.position
    );
    // Moving parent window 9 carries the pet perched on its interior box!
    let before = sim.out.position;
    sim.input.targeted_window_events.push((
        9,
        TrackedWindowEvent::Moved {
            dx: 24.0,
            dy: -10.0,
            speed_px_s: 120.0,
        },
    ));
    sim.tick(16);
    assert_eq!(
        sim.out.position,
        Point::new(before.x + 24.0, before.y - 10.0)
    );
}
