mod common;
use common::main_display;
use pet_core::*;

fn group() -> (PetGroup, PetInput) {
    let mut g = PetGroup::new(
        7,
        PetConfig {
            size_px: 120.,
            ..Default::default()
        },
        vec![main_display()],
    );
    let input = PetInput {
        now_ms: 1000,
        local_hour: 14,
        cursor: Point::new(10., 40.),
        ..Default::default()
    };
    for species in [
        PetSpecies::Dog,
        PetSpecies::Rabbit,
        PetSpecies::Cat,
        PetSpecies::Dog,
    ] {
        assert!(g.add(species));
    }
    assert!(!g.add(PetSpecies::Rabbit));
    (g, input)
}

#[test]
fn explicit_groups_share_a_floor_and_keep_their_species() {
    let (mut g, mut i) = group();
    let initial = g.step(&i);
    assert_eq!(initial.pets.len(), 5);
    for (n, p) in initial.pets.iter().enumerate() {
        assert!(initial.pets[..n]
            .iter()
            .all(|q| q.position.distance_to(p.position) > 100.));
    }
    let mut config = g.config().clone();
    config.size_px = 136.;
    g.set_config(config);
    assert_eq!(g.pets()[2].config().species, PetSpecies::Rabbit);
    for (kind, act) in [
        (Together::Sit, ActionKind::Sit),
        (Together::Look, ActionKind::LookAt),
        (Together::Sleep, ActionKind::Sleep),
    ] {
        g.gather(kind);
        for _ in 0..155 {
            i.now_ms += 16;
            g.step(&i);
        }
        let out = g.step(&i).pets;
        assert!((out[2].position.x - 750.).abs() < 0.1);
        assert!(out.iter().all(|s| s.action == act && s.position.y == 950.));
        for pair in out.windows(2) {
            let gap = pair[1].position.x - pair[0].position.x;
            assert!((gap - 136. * if kind == Together::Sleep { 0.6 } else { 0.9 }).abs() < 0.1);
        }
        if kind == Together::Look {
            assert_eq!(
                (out[0].facing, out[1].facing),
                (Facing::Right, Facing::Left)
            );
        }
    }
    i.hide = true;
    assert!(g.step(&i).pets.iter().all(|s| !s.visible));
    g.remove_last();
    g.add(PetSpecies::Cat);
    i.hide = false;
    assert!(g.step(&i).pets.iter().all(|s| !s.visible));
    i.summon = true;
    assert!(g.step(&i).pets.iter().all(|s| s.visible));
}

#[test]
fn only_the_grabbed_pet_crosses_the_group_and_removal_clears_capture() {
    for remove in [false, true] {
        let (mut g, mut i) = group();
        let out = g.step(&i);
        let pos = out.pets[4].position;
        i.cursor = Point::new(pos.x, pos.y - 60.);
        i.shift_down = true;
        i.now_ms += 16;
        i.events.push(InputEvent::PrimaryDown);
        i.primary_down = true;
        assert_eq!(g.step(&i).focus, 4);
        i.events.clear();
        i.cursor = Point::new(750., 890.);
        for _ in 0..8 {
            i.now_ms += 16;
            let out = g.step(&i);
            assert_eq!(out.focus, 4);
            assert!(out.pets[..4]
                .iter()
                .all(|p| p.hold.is_none() && !p.input_window_enabled));
        }
        assert!(g.step(&i).pets[4].hold.is_some());
        if remove {
            g.remove_last();
        } else {
            i.input_lost = true;
        }
        i.now_ms += 16;
        let out = g.step(&i);
        assert!(out.pets.iter().all(|p| p.hold.is_none()));
        if remove {
            assert!(out.pets[out.focus]
                .requests
                .contains(&ShellRequest::ClearStuckHold));
        }
    }
}

#[test]
fn autonomous_travel_is_bounded_over_a_simulated_hour() {
    let (mut g, mut i) = group();
    let mut peak = 0;
    for _ in 0..36000 {
        i.now_ms += 100;
        let out = g.step(&i);
        let count = out
            .pets
            .iter()
            .filter(|s| s.priority == InterruptPriority::Autonomous && s.action.is_movement())
            .count();
        peak = peak.max(count);
        assert!(count <= 2);
    }
    assert_eq!(peak, 2);
}

#[test]
fn a_single_query_and_watch_survive_pointer_focus_changes() {
    let (mut g, mut i) = group();
    let bounds = Rect::new(300., 260., 680., 460.);
    i.active_window = Some(bounds);
    i.shift_down = true;
    i.cursor = Point::new(510., 715.);
    let initial = g.step(&i);
    let actor = initial.focus;
    i.now_ms += 620;
    assert_eq!(
        g.step(&i).pets[actor].requests,
        [ShellRequest::QueryWindowList]
    );
    i.now_ms += 16;
    i.windows = Some(vec![common::window(8, 0, bounds)]);
    let jump = g.step(&i);
    assert_eq!(jump.pets[actor].requests, [ShellRequest::WatchWindow(8)]);
    assert!(g
        .pets()
        .iter()
        .all(|pet| std::ptr::eq(pet.surfaces(), g.pets()[0].surfaces())));
    i.windows = None;
    i.shift_down = false;
    i.cursor = Point::new(1200., 900.);
    i.now_ms += 800;
    let out = g.step(&i);
    assert_ne!(out.focus, actor);
    assert_eq!(out.pets[actor].overlay.variation, MotionVariant::Traverse);
    assert_eq!(out.pets[out.focus].next_wake_ms, Some(i.now_ms + FRAME_MS));
    i.window_events.push(TrackedWindowEvent::Closed);
    i.now_ms += 16;
    let out = g.step(&i);
    assert_eq!(
        out.pets[out.focus].requests,
        [ShellRequest::UnwatchWindow, ShellRequest::QueryWindowList]
    );
    assert_eq!(
        out.pets
            .iter()
            .filter(|p| p.action == ActionKind::Startle)
            .count(),
        1
    );
}

#[test]
fn autonomous_walks_leave_room_for_resting_neighbors() {
    let (mut g, mut i) = group();
    let mut travel = 0;
    let mut crowded = 0;
    for _ in 0..36_000 {
        let pets = g.step(&i).pets;
        i.now_ms += 100;
        travel += pets.iter().filter(|p| p.action.is_movement()).count();
        if pets.iter().enumerate().any(|(j, p)| {
            p.action.is_rest()
                && pets[..j]
                    .iter()
                    .any(|q| q.action.is_rest() && q.position.distance_to(p.position) < 120. * 0.60)
        }) {
            crowded += 1;
        }
    }
    assert!(travel > 1_000);
    assert_eq!(crowded, 0);
}

#[test]
fn growing_a_row_keeps_its_center_order_and_sleep_spacing() {
    for kind in [Together::Sit, Together::Look, Together::Sleep] {
        let (mut g, mut i) = group();
        let mut config = g.config().clone();
        config.size_px = 85.;
        config.reduced_motion = true;
        g.set_config(config.clone());
        g.gather(kind);
        let before = g.step(&i);
        for size in [160., 320.] {
            config.size_px = size;
            g.set_config(config.clone());
            i.now_ms += 16;
            let out = g.step(&i);
            let gap = size * if kind == Together::Sleep { 0.6 } else { 0.9 };
            for (index, pet) in out.pets.iter().enumerate() {
                let x = before.pets[2].position.x + (index as f32 - 2.) * gap;
                assert!((pet.position.x - x).abs() < 0.01, "{kind:?} {size} {index}");
                assert_eq!(pet.action, before.pets[index].action);
                assert_eq!(pet.facing, before.pets[index].facing);
            }
        }
    }
}

#[test]
fn growing_at_the_edge_uses_available_width_without_swapping_friends() {
    let (mut g, mut i) = group();
    let mut config = g.config().clone();
    config.reduced_motion = true;
    g.set_config(config.clone());
    i.summon = true;
    g.step(&i);
    i.summon = false;
    config.size_px = 240.;
    g.set_config(config);
    i.now_ms += 16;
    let out = g.step(&i);
    for (index, pet) in out.pets.iter().enumerate() {
        assert!((pet.position.x - (120. + index as f32 * 216.)).abs() < 0.01);
    }
}

#[test]
fn crowded_desktops_still_allow_independent_walks() {
    for width in [1024., 1280., 1500.] {
        let (mut g, mut i) = group();
        let mut config = g.config().clone();
        config.size_px = 320.;
        g.set_config(config);
        let area = Rect::new(0., 0., width, 950.);
        i.displays_changed = Some(vec![common::display("main", area, area)]);
        i.summon = true;
        g.step(&i);
        i.displays_changed = None;
        i.summon = false;
        let mut walkers = [false; MAX_PETS];
        for _ in 0..6_000 {
            i.now_ms += 100;
            for (moved, p) in walkers.iter_mut().zip(g.step(&i).pets) {
                assert!((160.0..=width - 160.).contains(&p.position.x));
                *moved |= p.priority == InterruptPriority::Autonomous
                    && matches!(p.action, ActionKind::Walk | ActionKind::Run);
            }
        }
        assert!(walkers.into_iter().all(|v| v), "{width}: {walkers:?}");
    }
}

#[test]
fn resizing_while_holding_or_running_clears_obsolete_motion() {
    for grabbed in [true, false] {
        let (mut g, mut i) = group();
        let mut out = g.step(&i);
        if grabbed {
            let point = out.pets[0].position;
            i.cursor = Point::new(point.x, point.y - 60.);
            i.shift_down = true;
            i.primary_down = true;
            i.events.push(InputEvent::PrimaryDown);
            i.now_ms += 16;
            g.step(&i);
            i.events.clear();
            i.cursor.x += 20.;
            i.now_ms += 100;
            out = g.step(&i);
            assert!(out.pets[out.focus].hold.is_some());
        } else {
            i.summon = true;
            i.now_ms += 16;
            out = g.step(&i);
            assert!(out.pets.iter().any(|p| p.action == ActionKind::Run));
            i.summon = false;
        }
        let mut config = g.config().clone();
        config.size_px = 240.;
        g.set_config(config);
        i.now_ms += 16;
        let after = g.step(&i);
        if grabbed {
            assert!(after.pets[after.focus]
                .requests
                .contains(&ShellRequest::ClearStuckHold));
        }
        assert!(after
            .pets
            .iter()
            .all(|p| p.hold.is_none() && p.action != ActionKind::Run));
    }
}
