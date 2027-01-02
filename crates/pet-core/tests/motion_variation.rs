mod common;

use common::Sim;
use pet_core::{ActionKind, Liveliness, MotionVariant, PetConfig, PetSpecies, Point};

const ANIMALS: [PetSpecies; 6] = [
    PetSpecies::Cat,
    PetSpecies::Dog,
    PetSpecies::Rabbit,
    PetSpecies::Fox,
    PetSpecies::Bear,
    PetSpecies::Hamster,
];

fn check_rotation(sequence: &[MotionVariant], expected: [MotionVariant; 3]) {
    assert!(sequence.len() >= 6);
    assert!(sequence.windows(2).all(|p| p[0] != p[1]));
    for round in sequence.as_chunks::<3>().0 {
        for item in expected {
            assert!(round.contains(&item), "{item:?} missing from {round:?}");
        }
    }
}

fn trips(species: PetSpecies, action: ActionKind, dt: u64) -> Vec<MotionVariant> {
    let config = PetConfig {
        species,
        size_px: 160.0,
        ..Default::default()
    };
    let mut sim = Sim::new(31, config);
    let mut sequence = Vec::new();
    let origin = Point::new(380.0, 900.0);
    for _ in 0..12 {
        sim.engine.place_at(origin);
        assert!(sim.engine.play(action));
        let style = sim.tick(dt).overlay.variation;
        sequence.push(style);
        let stride = style.stride(species.body_profile(sim.size), action);
        for _ in 0..20 {
            let out = sim.tick(dt);
            assert_eq!(out.action, action);
            assert_eq!(out.overlay.variation, style);
            let phase = (origin.distance_to(out.position) / stride).fract();
            let error = (phase - out.phase).abs();
            assert!(error.min(1.0 - error) < 0.0001, "{style:?}: {error}");
        }
        assert!(sim.engine.play(ActionKind::Sit));
        let interrupted = sim.tick(dt);
        assert_eq!(interrupted.overlay.from_variation, style);
        assert_eq!(interrupted.overlay.variation, MotionVariant::Regular);
        assert_eq!(interrupted.blend.unwrap().from_action, action);
        assert_eq!(sim.tick(175).overlay.from_variation, MotionVariant::Regular);
    }
    sequence
}

#[test]
fn one_performance_per_trip_with_no_repeat_or_frame_rate_bias() {
    for species in ANIMALS {
        for action in [ActionKind::Walk, ActionKind::Run] {
            let sequence = trips(species, action, 16);
            check_rotation(&sequence, MotionVariant::choices(species, action));
            assert_eq!(sequence, trips(species, action, 8));
            assert_eq!(sequence, trips(species, action, 33));
        }
    }
}

#[test]
fn long_rest_bursts_have_whole_gestures_and_keep_the_idle_schedule() {
    for species in ANIMALS {
        for action in [ActionKind::Stand, ActionKind::Sit] {
            let config = PetConfig {
                species,
                liveliness: Liveliness::Quiet,
                ..Default::default()
            };
            let mut sim = Sim::new(25, config.clone());
            let mut quiet = Sim::new(
                25,
                PetConfig {
                    reduced_motion: true,
                    ..config
                },
            );
            let mut sequence = Vec::new();
            for _ in 0..24 {
                let mut active = false;
                assert!(sim.engine.play(action) && quiet.engine.play(action));
                for _ in 0..290 {
                    let out = sim.tick(100);
                    let quiet_out = quiet.tick(100);
                    assert_eq!(out.action, action);
                    assert_eq!(out.next_wake_ms, quiet_out.next_wake_ms);
                    assert_eq!(quiet_out.overlay.variation, MotionVariant::Regular);
                    let style = out.overlay.variation;
                    if !out.overlay.active {
                        assert_eq!(style, MotionVariant::Regular);
                    } else if style != MotionVariant::Regular {
                        if !active {
                            sequence.push(style);
                        }
                        assert_eq!(sequence.last(), Some(&style));
                    }
                    active = out.overlay.active;
                }
            }
            check_rotation(&sequence, MotionVariant::choices(species, action));
        }
    }
}

#[test]
fn changing_species_or_reducing_motion_retires_incompatible_variants() {
    let mut sim = Sim::new(72, PetConfig::default());
    sim.input.local_hour = 7;
    sim.tick(16);
    sim.engine.place_at(Point::new(320.0, 900.0));
    assert!(sim.engine.play(ActionKind::Walk));
    assert_eq!(sim.tick(32).overlay.variation, MotionVariant::Prowl);
    let dog = PetConfig {
        species: PetSpecies::Dog,
        ..Default::default()
    };
    sim.engine.set_config(dog.clone());
    let out = sim.tick(16);
    assert_eq!(out.overlay.variation, MotionVariant::Regular);
    assert_eq!(out.overlay.from_variation, MotionVariant::Regular);
    sim.engine.set_config(PetConfig {
        reduced_motion: true,
        ..dog
    });
    for action in [ActionKind::Run, ActionKind::Walk].repeat(4) {
        assert!(sim.engine.play(action));
        assert_eq!(sim.tick(170).overlay.variation, MotionVariant::Regular);
    }
}

#[test]
fn daytime_walks_leave_room_for_all_three_runs_without_a_lure() {
    for species in ANIMALS {
        let mut full_sessions = 0;
        for seed in 0..12 {
            let mut sim = Sim::new(
                seed,
                PetConfig {
                    species,
                    size_px: 160.0,
                    ..Default::default()
                },
            );
            let mut seen = [false; 9];
            let until = sim.input.now_ms + 15 * 60_000;
            while sim.input.now_ms < until {
                let dt = sim
                    .out
                    .next_wake_ms
                    .unwrap()
                    .saturating_sub(sim.input.now_ms)
                    .clamp(1, 500);
                let out = sim.tick(dt);
                let style = out.overlay.variation;
                let start = match out.action {
                    ActionKind::Walk => 0,
                    ActionKind::Run => 3,
                    ActionKind::Stand | ActionKind::Sit if style != MotionVariant::Regular => 6,
                    _ => continue,
                };
                let index = MotionVariant::choices(species, out.action)
                    .iter()
                    .position(|v| *v == style)
                    .unwrap();
                seen[start + index] = true;
            }
            full_sessions += u8::from(seen.iter().all(|v| *v));
        }
        assert!(
            full_sessions >= 8,
            "{species:?} only {full_sessions}/12 sessions"
        );
    }
}
