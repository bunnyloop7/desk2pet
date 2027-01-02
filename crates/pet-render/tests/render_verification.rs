use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use pet_core::{
    foot_slide_error_px, ActionKind, BlendState, CursorShape, Facing, HoldPose, InterruptPriority,
    MotionVariant, MovementMode, OverlayMicroMotion, PetConfig, Point, StepOutput,
};
use pet_render::{
    build_frame, raster_side_px, rasterize_frame, CatAppearance, FrameBudgetTracker, PartKind,
    PartTransform, PetVisualFrame, RenderStrategy, RgbaBuffer, ShapePrimitive, CACHE_CAP_BYTES,
};

struct Counting;

thread_local! {
    static LIVE: Cell<isize> = const { Cell::new(0) };
}

fn track(delta: isize) {
    let _ = LIVE.try_with(|live| live.set(live.get() + delta));
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        track(layout.size() as isize);
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        track(-(layout.size() as isize));
        System.dealloc(ptr, layout)
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

const HOLDS: [ActionKind; 4] = [
    ActionKind::HoldScruff,
    ActionKind::HoldArmpits,
    ActionKind::HoldBelly,
    ActionKind::HoldBottom,
];

fn step(action: ActionKind, phase: f32) -> StepOutput {
    StepOutput {
        position: Point::new(500.0, 900.0),
        display_id: "main".to_string(),
        facing: Facing::Right,
        mode: MovementMode::Perch,
        action,
        priority: InterruptPriority::Autonomous,
        phase,
        stride_phase: phase,
        asleep: action == ActionKind::Sleep,
        visible: true,
        blend: None,
        overlay: OverlayMicroMotion::default(),
        hold: None,
        milestone: None,
        input_window_enabled: false,
        cursor_shape: CursorShape::default(),
        interest: 0.0,
        cursor_poll_hz: 0,
        decision: None,
        sound_cue: None,
        requests: Vec::new(),
        next_wake_ms: None,
    }
}

fn held(action: ActionKind, stretch: f32) -> StepOutput {
    let mut out = step(action, 0.25);
    out.hold = Some(HoldPose {
        position: out.position,
        swing_angle: 0.0,
        stretch,
        width_ratio: 1.0 / stretch.sqrt(),
        limb_lag: 0.0,
        ..HoldPose::default()
    });
    out
}

fn frame(out: &StepOutput) -> PetVisualFrame {
    build_frame(out, &PetConfig::default(), &CatAppearance::default())
}

fn part(frame: &PetVisualFrame, kind: PartKind) -> &PartTransform {
    frame
        .parts
        .iter()
        .find(|p| p.kind == kind)
        .unwrap_or_else(|| panic!("missing {kind:?} in {:?}", frame.action))
}

fn coverage(image: &RgbaBuffer) -> f32 {
    let opaque = image
        .data
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[3] > 0)
        .count();
    opaque as f32 / (image.width * image.height) as f32
}

fn assert_sound(frame: &PetVisualFrame) {
    let size = frame.size_px;
    assert!(frame.parts.windows(2).all(|p| p[0].z_index <= p[1].z_index));
    for p in &frame.parts {
        for value in [p.x, p.y, p.rotation_rad, p.scale_x, p.scale_y, p.alpha] {
            assert!(value.is_finite(), "{:?} {:?}", frame.action, p.kind);
        }
    }
    for p in &frame.parts {
        let shapes = serde_json::to_string(&p.shapes).expect("serializable");
        for key in [
            "\"cx\":null",
            "\"cy\":null",
            "\"x1\":null",
            "\"y2\":null",
            "[null",
            ",null]",
        ] {
            assert!(!shapes.contains(key), "{:?} {:?}", frame.action, p.kind);
        }
    }
    let b = frame.bounding_box;
    assert!(
        b.width > 0.0 && b.height > 0.0 && b.x >= -0.02 * size && b.y >= -0.02 * size,
        "{:?} {b:?}",
        frame.action
    );
    assert!(
        b.right() <= 1.02 * size && b.bottom() <= 1.02 * size,
        "{:?} {b:?}",
        frame.action
    );
}

#[test]
fn every_action_renders_finite_visible_cat() {
    assert_eq!(ActionKind::ALL.len(), 25);
    let mut images = Vec::new();
    for action in ActionKind::ALL {
        for facing in [Facing::Right, Facing::Left] {
            for phase in [0.0, 0.3, 0.7, 1.0] {
                let mut out = step(action, phase);
                out.facing = facing;
                assert_sound(&frame(&out));
            }
        }
        let built = frame(&step(action, 0.3));
        assert!(built.parts.len() >= 14, "{action:?}");
        let image = rasterize_frame(&built, 160, 160);
        assert_eq!(image.data.len(), 160 * 160 * 4);
        assert!(coverage(&image) > 0.01, "{action:?}");
        images.push((action, image));
    }
    for (index, (a, left)) in images.iter().enumerate() {
        for (b, right) in &images[index + 1..] {
            assert_ne!(left.data, right.data, "{a:?} and {b:?} look identical");
        }
    }
}

#[test]
fn hold_zones_have_distinct_silhouettes() {
    let images: Vec<_> = HOLDS
        .iter()
        .map(|&a| rasterize_frame(&frame(&held(a, 1.4)), 160, 160))
        .collect();
    for i in 0..4 {
        for j in i + 1..4 {
            let (mut differ, mut union) = (0usize, 0usize);
            for (a, b) in images[i]
                .data
                .as_chunks::<4>()
                .0
                .iter()
                .zip(images[j].data.as_chunks::<4>().0)
            {
                let (a, b) = (a[3] > 127, b[3] > 127);
                differ += usize::from(a != b);
                union += usize::from(a || b);
            }
            let ratio = differ as f32 / union as f32;
            println!("silhouette {:?}/{:?} {ratio:.3}", HOLDS[i], HOLDS[j]);
            assert!(ratio > 0.2, "{:?}/{:?} {ratio}", HOLDS[i], HOLDS[j]);
        }
    }
}

#[test]
fn armpit_stretch_preserves_volume() {
    for stretch in [1.0, 1.2, 1.4, 1.6] {
        let built = frame(&held(ActionKind::HoldArmpits, stretch));
        assert_sound(&built);
        let torso = part(&built, PartKind::Torso);
        assert!((torso.scale_y - stretch).abs() < 0.05);
        let relative = torso.scale_x.abs() * torso.scale_y / stretch.sqrt();
        assert!((relative - 1.0).abs() <= 0.05, "{stretch} {relative}");
    }
}

#[test]
fn holding_hands_wrap_the_torso_in_two_layers() {
    let mut front_shapes = Vec::new();
    for action in &HOLDS {
        let built = frame(&held(*action, 1.3));
        let back = part(&built, PartKind::BackHand);
        let front = part(&built, PartKind::FrontHand);
        let torso = part(&built, PartKind::Torso);
        assert!(back.alpha > 0.9 && front.alpha > 0.9, "{action:?}");
        assert!(
            back.z_index < torso.z_index && torso.z_index < front.z_index,
            "{action:?}"
        );
        front_shapes.push(front.shapes.clone());
    }
    for i in 0..front_shapes.len() {
        for j in i + 1..front_shapes.len() {
            assert_ne!(
                front_shapes[i], front_shapes[j],
                "{:?} vs {:?}",
                HOLDS[i], HOLDS[j]
            );
        }
    }
    let standing = frame(&step(ActionKind::Stand, 0.0));
    assert!(standing.parts.iter().all(|p| p.kind != PartKind::FrontHand));
}

fn blended(from: ActionKind, to: ActionKind, elapsed_ms: u32) -> StepOutput {
    let mut out = step(to, 0.4);
    out.blend = Some(BlendState {
        from_action: from,
        from_phase: 0.6,
        to_action: to,
        elapsed_ms,
        duration_ms: 100,
    });
    out
}

#[test]
fn all_transitions_blend_without_snapping() {
    for from in ActionKind::ALL {
        for to in ActionKind::ALL {
            for elapsed in [0, 25, 50, 75, 100] {
                let built = frame(&blended(from, to, elapsed));
                assert_sound(&built);
                if elapsed == 50 {
                    assert!(coverage(&rasterize_frame(&built, 48, 48)) > 0.01);
                }
            }
            let start = frame(&blended(from, to, 0));
            let origin = frame(&step(from, 0.6));
            let end = frame(&blended(from, to, 100));
            let target = frame(&step(to, 0.4));
            assert_eq!(start.parts, origin.parts, "{from:?}->{to:?}");
            assert_eq!(end.parts, target.parts, "{from:?}->{to:?}");
            let mut previous = start;
            for elapsed in 1..=100 {
                let next = frame(&blended(from, to, elapsed));
                for p in &next.parts {
                    let Some(q) = previous.parts.iter().find(|q| q.kind == p.kind) else {
                        assert!(p.alpha < 0.05, "{from:?}->{to:?} {:?} popped in", p.kind);
                        continue;
                    };
                    let moved = (p.x - q.x).hypot(p.y - q.y);
                    assert!(moved < 8.0, "{from:?}->{to:?} {:?} {moved}", p.kind);
                    assert!((p.alpha - q.alpha).abs() < 0.05);
                }
                previous = next;
            }
        }
    }
}

#[test]
fn overlay_micro_motion_changes_only_its_parts() {
    let base = frame(&step(ActionKind::Sit, 0.2));
    let with = |edit: fn(&mut OverlayMicroMotion)| {
        let mut out = step(ActionKind::Sit, 0.2);
        edit(&mut out.overlay);
        frame(&out)
    };
    let blink = with(|o| o.blink_amount = 1.0);
    assert_ne!(
        part(&blink, PartKind::FaceOverlay).shapes,
        part(&base, PartKind::FaceOverlay).shapes
    );
    assert_eq!(part(&blink, PartKind::Torso), part(&base, PartKind::Torso));
    let ear = with(|o| o.ear_twitch = 1.0);
    assert_ne!(
        part(&ear, PartKind::EarLeft).rotation_rad,
        part(&base, PartKind::EarLeft).rotation_rad
    );
    let tail = with(|o| o.tail_flick = 1.0);
    assert_ne!(
        part(&tail, PartKind::TailTip).rotation_rad,
        part(&base, PartKind::TailTip).rotation_rad
    );
    let yaw = with(|o| o.head_yaw = 1.0);
    assert_ne!(
        part(&yaw, PartKind::FaceOverlay).x,
        part(&base, PartKind::FaceOverlay).x
    );
}

// Measure the centers of all four rendered soles, including the far side.
fn paws(frame: &PetVisualFrame) -> [[f32; 2]; 4] {
    use PartKind::*;
    [FrontLegNear, FrontLegFar, BackLegNear, BackLegFar].map(|kind| {
        let leg = part(frame, kind);
        leg.shapes
            .iter()
            .find_map(|shape| match shape {
                ShapePrimitive::Ellipse { cx, cy, .. } => Some(leg.apply([*cx, *cy])),
                _ => None,
            })
            .expect("leg has a paw")
    })
}

#[test]
fn walking_feet_stay_planted() {
    use pet_core::PetSpecies::*;
    use pet_render::{build_frame_with_look, PetLook};
    for design in PetLook::ALL {
        let cfg = PetConfig {
            species: design.species(),
            ..Default::default()
        };
        let appearance = CatAppearance::default();
        let mut strikes = Vec::new();
        let mut previous = [false; 4];
        let mut airborne = Vec::new();
        let mut head = (f32::MAX, f32::MIN);
        for i in -1..100 {
            let phase = (i as f32 / 100.0).rem_euclid(1.0);
            let built = build_frame_with_look(
                &step(ActionKind::Walk, phase),
                &cfg,
                &appearance,
                Some(design),
            );
            let feet = paws(&built);
            let down = feet.map(|[_, y]| (y - 0.92 * cfg.size_px).abs() < 0.001);
            if i >= 0 {
                for j in 0..4 {
                    if down[j] && !previous[j] {
                        strikes.push((i, j));
                    }
                }
                if !down.iter().any(|&v| v) {
                    airborne.push(i);
                }
                let y = part(&built, PartKind::Head).y;
                head.0 = head.0.min(y);
                head.1 = head.1.max(y);
                if cfg.species == Rabbit {
                    assert_eq!(down[2], down[3], "hind feet must push off together");
                    if i == 42 {
                        assert!(
                            feet.iter().all(|p| p[1] < 0.85 * cfg.size_px),
                            "{design:?} {feet:?}"
                        );
                    }
                }
            }
            previous = down;
        }
        let vertical = (head.1 - head.0) / cfg.size_px;
        match cfg.species {
            Cat | Fox => {
                assert_eq!(strikes, [(0, 0), (24, 3), (50, 1), (74, 2)]);
                assert!(airborne.is_empty() && vertical < 0.018);
            }
            Dog | Bear => {
                assert_eq!(strikes, [(0, 0), (0, 3), (50, 1), (50, 2)]);
                assert!(airborne.is_empty() && (0.02..0.06).contains(&vertical));
            }
            Hamster => {
                assert_eq!(strikes, [(0, 0), (0, 3), (50, 1), (50, 2)]);
                assert!(airborne.is_empty() && vertical < 0.04);
            }
            Rabbit => {
                assert_eq!(strikes, [(60, 0), (64, 1), (87, 2), (87, 3)]);
                assert_eq!(airborne, (27..60).collect::<Vec<_>>());
                assert!(vertical > 0.12);
            }
        }
    }
    assert_eq!(frame(&step(ActionKind::Sleep, 0.0)).foot_contact_x, None);
}

#[test]
fn image_cache_stays_within_cap() {
    let tracker = FrameBudgetTracker::default();
    assert_eq!(CACHE_CAP_BYTES, 33_554_432);
    for size in [240.0, 320.0] {
        let config = PetConfig {
            size_px: size,
            ..PetConfig::default()
        };
        let cycle: Vec<_> = (0..30)
            .map(|i| {
                build_frame(
                    &step(ActionKind::Walk, i as f32 / 30.0),
                    &config,
                    &CatAppearance::default(),
                )
            })
            .collect();
        let retina = tracker.plan(&cycle, &cycle, 2.0, true);
        assert_eq!(retina.strategy, RenderStrategy::ArticulatedParts);
        assert!(retina.bytes > 0 && retina.bytes <= CACHE_CAP_BYTES);
        let normal = tracker.plan(&cycle, &cycle, 1.0, true);
        assert_eq!(normal.strategy, RenderStrategy::SpriteCache);
        assert!(normal.bytes <= CACHE_CAP_BYTES);
        assert_eq!(
            tracker.plan(&cycle, &cycle, 1.0, false).sprite_bytes,
            normal.sprite_bytes * 2
        );
        println!(
            "cache {size}px: sprite@1x {} sprite@2x {} parts@2x {}",
            normal.sprite_bytes, retina.sprite_bytes, retina.bytes
        );
    }
    assert_eq!(raster_side_px(640, true), 440);
    assert_eq!(raster_side_px(640, false), 640);
    assert_eq!(raster_side_px(300, true), 300);
}

#[test]
fn repeated_builds_do_not_grow_memory() {
    let config = PetConfig::default();
    let appearance = CatAppearance::default();
    let build = |i: usize| {
        let out = step(ActionKind::ALL[i % 25], (i % 100) as f32 / 100.0);
        assert!(build_frame(&out, &config, &appearance).parts.len() >= 14);
    };
    (0..100).for_each(build);
    let before = LIVE.with(Cell::get);
    (0..10_000).for_each(build);
    assert_eq!(LIVE.with(Cell::get), before);
}

#[test]
fn profile_is_validated() {
    let json = include_str!("../../../pets/cat/profile.json");
    assert_eq!(CatAppearance::from_json(json), Ok(CatAppearance::default()));
    assert!(CatAppearance::from_json("{}").is_err());
    assert!(CatAppearance::from_json(&json.replace("#FFF4E4", "cream")).is_err());
}

#[test]
fn ears_paws_and_tail_stay_inside_the_sprite_during_motion() {
    let appearance = CatAppearance::default();
    for size_px in [160.0, 240.0, 320.0] {
        let config = PetConfig {
            size_px,
            ..PetConfig::default()
        };
        let check = |out: &StepOutput| {
            let bounds = build_frame(out, &config, &appearance).bounding_box;
            let error = size_px * f32::EPSILON * 2.0;
            assert!(
                bounds.x >= -error
                    && bounds.y >= -error
                    && bounds.right() <= size_px + error
                    && bounds.bottom() <= size_px + error,
                "{:?} {:?} {size_px} {bounds:?}",
                out.action,
                out.facing
            );
        };
        for facing in [Facing::Left, Facing::Right] {
            for kind in ActionKind::ALL {
                for sign in [-1.0, 1.0] {
                    for phase in [0.0, 0.25, 0.5, 0.75] {
                        let mut out = step(kind, phase);
                        out.facing = facing;
                        out.overlay.ear_twitch = sign;
                        out.overlay.tail_flick = sign;
                        out.overlay.head_yaw = sign;
                        check(&out);
                        if !kind.is_held() && !out.asleep {
                            let gaze = Point::new(sign * 0.475, -0.88);
                            out.overlay.tracking.head = gaze;
                            out.overlay.tracking.eyes = gaze;
                            for body in [-1.0, 0.0, 1.0] {
                                out.overlay.tracking.turn = Some(pet_core::Turn {
                                    head: (body + 0.35_f32).min(1.0),
                                    body,
                                    tail: (body - 0.4).max(-1.0),
                                });
                                check(&out);
                            }
                        }
                    }
                    if kind.is_held() {
                        for lag in [-1.0, 1.0] {
                            let mut out = held(kind, 1.6);
                            out.facing = facing;
                            let hold = out.hold.as_mut().unwrap();
                            hold.swing_angle = sign * 1.2;
                            hold.limb_lag = lag;
                            check(&out);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn eyes_and_silhouette_remain_readable_at_small_sizes() {
    for action in [ActionKind::Walk, ActionKind::Sit, ActionKind::LookAt] {
        for facing in [Facing::Left, Facing::Right] {
            let mut out = step(action, 0.35);
            out.facing = facing;
            let cat = frame(&out);
            let side = 96;
            let image = rasterize_frame(&cat, side, side);
            let mut gold = [0; 2];
            let mut rim = 0;
            let center = part(&cat, PartKind::FaceOverlay).x / cat.size_px * side as f32;
            for (index, &[r, g, b, a]) in image.data.as_chunks::<4>().0.iter().enumerate() {
                let x = (index % side as usize) as f32;
                let y = (index / side as usize) as f32;
                if a > 200 && r > 215 && g > 154 && b < 152 {
                    gold[usize::from(x > center)] += 1;
                }
                if y < side as f32 * 0.65 && a > 180 && r > 230 && g > 225 && b > 220 {
                    rim += 1;
                }
            }
            assert!(
                gold.into_iter().all(|n| n >= 5),
                "{action:?} {facing:?}: {gold:?}"
            );
            assert!(rim > 60, "{action:?} {facing:?}: {rim}");
        }
    }
}

#[test]
fn a_real_reversal_moves_the_face_and_tail_through_the_center() {
    use pet_core::{DisplayInfo, PetEngine, PetInput, Rect};
    let screen = Rect::new(0.0, 0.0, 1560.0, 950.0);
    let display = DisplayInfo {
        display_id: "main".into(),
        frame: screen,
        work_area: screen,
        dock_rect: None,
        scale_factor: 1.0,
        refresh_hz: 60.0,
        is_primary: true,
        notch_inset_top: 0.0,
    };
    for size_px in [160.0, 240.0, 320.0] {
        let config = PetConfig {
            size_px,
            ..PetConfig::default()
        };
        let mut pet = PetEngine::new(42, config.clone(), vec![display.clone()]);
        let mut input = PetInput {
            now_ms: 1000,
            local_hour: 13,
            cursor: Point::new(300.0, 650.0),
            ..Default::default()
        };
        let appearance = CatAppearance::default();
        let mut prev = build_frame(&pet.step(&input), &config, &appearance);
        let mut crossed = false;
        for i in 0..24 {
            input.now_ms += 16;
            input.summon = i == 0;
            let next = build_frame(&pet.step(&input), &config, &appearance);
            assert_sound(&next);
            let face = part(&next, PartKind::FaceOverlay);
            crossed |= (face.x - size_px * 0.5).abs() < size_px * 0.05;
            for (kind, limit) in [(PartKind::FaceOverlay, 0.085), (PartKind::TailTip, 0.123)] {
                let dx = (part(&next, kind).x - part(&prev, kind).x).abs();
                assert!(dx < size_px * limit, "{size_px} {kind:?} at {i}: {dx}");
            }
            prev = next;
        }
        assert!(crossed && part(&prev, PartKind::FaceOverlay).x < size_px * 0.4);
    }
}

#[test]
fn presets_stay_distinct_in_silhouette_and_visible_in_every_action() {
    use pet_render::{build_frame_with_look, PetLook};
    let profile = CatAppearance::default();
    let mut looks = Vec::new();
    let mut silhouettes: Vec<(PetLook, ActionKind, Vec<bool>)> = Vec::new();
    for design in PetLook::ALL {
        let config = PetConfig {
            species: design.species(),
            ..Default::default()
        };
        assert_eq!(PetLook::resolve(config.species, Some(design)), design);
        for kind in ActionKind::ALL {
            let mut out = if kind.is_held() {
                held(kind, config.species.body_profile(240.0).max_stretch)
            } else {
                step(kind, 0.36)
            };
            let build = |p: &StepOutput| build_frame_with_look(p, &config, &profile, Some(design));
            let built = build(&out);
            assert_sound(&built);
            let image = rasterize_frame(&built, 96, 96);
            assert!(coverage(&image) > 0.05, "{design:?} {kind:?}");
            if matches!(kind, ActionKind::Stand | ActionKind::Sit) {
                let mask: Vec<_> = image
                    .data
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|p| p[3] > 168)
                    .collect();
                for (other, pose, prev) in &silhouettes {
                    if *pose != kind {
                        continue;
                    }
                    let intersection = mask.iter().zip(prev).filter(|(a, b)| **a && **b).count();
                    let union = mask.iter().zip(prev).filter(|(a, b)| **a || **b).count();
                    assert!(
                        intersection * 100 < union * 95,
                        "{other:?} and {design:?} share {intersection}/{union} pixels in {kind:?}"
                    );
                }
                silhouettes.push((design, kind, mask));
            }
            if kind == ActionKind::Sleep {
                // Ignore the translucent ground shadow when checking for a floating pose.
                let bottom = image
                    .data
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .rposition(|p| p[3] > 168)
                    .unwrap()
                    / 96;
                assert!(
                    bottom >= 93,
                    "{design:?} sleeps above the floor at {bottom}"
                );
            }
            if kind == ActionKind::Stand {
                for (other, prev) in &looks {
                    assert_ne!(&image.data, prev, "{other:?} {design:?}");
                }
                looks.push((design, image.data));
            }
            for dir in [-1.0, 1.0] {
                out.facing = if dir > 0.0 {
                    Facing::Right
                } else {
                    Facing::Left
                };
                for sign in [-1.0, 1.0] {
                    out.overlay.tail_flick = sign;
                    out.overlay.ear_twitch = sign;
                    out.overlay.head_yaw = sign;
                    if let Some(hold) = &mut out.hold {
                        hold.swing_angle = 1.2 * sign;
                        hold.limb_lag = dir;
                    } else {
                        out.overlay.tracking.head = Point::new(dir * 0.475, -0.88);
                        out.overlay.tracking.eyes = out.overlay.tracking.head;
                    }
                    for phase in [0.0, 0.17, 0.416, 0.5, 0.75] {
                        out.phase = phase;
                        let b = build(&out).bounding_box;
                        let limit = config.size_px + 0.0001;
                        assert!(
                            b.x >= -0.0001
                                && b.y >= -0.0001
                                && b.right() <= limit
                                && b.bottom() <= limit,
                            "{design:?} {kind:?} {phase} {sign} {b:?}"
                        );
                    }
                }
            }
        }
    }
    let mask = |i: usize| {
        looks[i]
            .1
            .as_chunks::<4>()
            .0
            .iter()
            .map(|px| px[3] > 127)
            .collect::<Vec<_>>()
    };
    for a in [0, 3, 6] {
        for b in [0, 3, 6] {
            if a >= b {
                continue;
            }
            let delta = mask(a)
                .into_iter()
                .zip(mask(b))
                .filter(|(l, r)| l != r)
                .count();
            assert!(
                delta > 500,
                "{:?} and {:?} differ in only {delta} silhouette pixels",
                looks[a].0,
                looks[b].0
            );
        }
    }
}

#[test]
fn foot_contacts_match_each_species_stride_on_both_sides() {
    use pet_render::{build_frame_with_look, PetLook};
    let appearance = CatAppearance::default();
    let mut worst = 0.0_f32;
    for design in PetLook::ALL {
        for size_px in [64.0, 96.0, 128.0, 160.0, 240.0, 320.0] {
            let config = PetConfig {
                species: design.species(),
                size_px,
                ..Default::default()
            };
            for kind in [ActionKind::Walk, ActionKind::Run, ActionKind::Stalk] {
                let mut variations = MotionVariant::choices(config.species, kind).to_vec();
                variations.dedup();
                for style in variations {
                    let stride = style.stride(config.species.body_profile(size_px), kind);
                    for direction in [-1.0, 1.0] {
                        let mut pins = [None::<f32>; 4];
                        let mut contacts = [0; 4];
                        let mut samples = Vec::new();
                        // Two complete cycles also catch slip through the phase wrap.
                        for n in 0..200 {
                            let phase = (n % 100) as f32 / 100.0;
                            let distance = n as f32 * stride / 100.0;
                            let mut out = step(kind, phase);
                            out.overlay.variation = style;
                            out.facing = if direction > 0.0 {
                                Facing::Right
                            } else {
                                Facing::Left
                            };
                            let built =
                                build_frame_with_look(&out, &config, &appearance, Some(design));
                            let mut reported = false;
                            let mut grounded = false;
                            for (j, [x, y]) in paws(&built).into_iter().enumerate() {
                                if (y - 0.92 * size_px).abs() > 0.0001 {
                                    pins[j] = None;
                                    continue;
                                }
                                contacts[j] += 1;
                                grounded = true;
                                reported |=
                                    built.foot_contact_x.is_some_and(|p| (p - x).abs() < 0.001);
                                let world = x + direction * distance;
                                let drift = (world - *pins[j].get_or_insert(world)).abs();
                                worst = worst.max(drift);
                                assert!(
                                    drift <= 2.0,
                                    "{design:?} {style:?} {kind:?} {size_px} {j} {phase} {drift}"
                                );
                            }
                            assert_eq!(reported, grounded, "{design:?} {style:?} {kind:?} {phase}");
                            assert_eq!(
                                built.foot_contact_x.is_some(),
                                grounded,
                                "{design:?} {style:?} {kind:?} {phase}"
                            );
                            samples.push((distance, phase));
                        }
                        assert!(
                            contacts.iter().all(|&c| (70..=144).contains(&c)),
                            "{design:?} {style:?} {kind:?} {contacts:?}"
                        );
                        assert!(foot_slide_error_px(&samples, stride) <= 2.0);
                    }
                }
            }
        }
    }
    println!("max planted paw drift over all presets: {worst:.5}px");
}

#[test]
fn small_pets_show_distinct_performances_and_return_to_neutral() {
    use pet_render::{build_frame_with_look, PetLook};
    let appearance = CatAppearance::default();
    for design in PetLook::ALL {
        let config = PetConfig {
            species: design.species(),
            size_px: 64.0,
            ..Default::default()
        };
        let build =
            |out: &StepOutput| build_frame_with_look(out, &config, &appearance, Some(design));
        let pixels = |out: &StepOutput| rasterize_frame(&build(out), 64, 64).data;
        let changes = |a: &[u8], b: &[u8]| {
            a.as_chunks::<4>()
                .0
                .iter()
                .zip(b.as_chunks::<4>().0)
                .filter(|(p, q)| {
                    p[3].abs_diff(q[3]) > 16
                        || (p[3] > 32 && p.iter().zip(*q).any(|(x, y)| x.abs_diff(*y) > 24))
                })
                .count()
        };
        for kind in [
            ActionKind::Walk,
            ActionKind::Run,
            ActionKind::Sit,
            ActionKind::Stand,
        ] {
            let mut samples = Vec::<Vec<u8>>::new();
            for style in MotionVariant::choices(config.species, kind) {
                let state = |phase| {
                    let mut out = step(kind, phase);
                    out.overlay.variation = style;
                    out
                };
                let start = pixels(&state(0.0));
                let end = pixels(&state(1.0));
                assert!(
                    changes(&start, &end) < 4,
                    "{design:?} {style:?} failed to loop"
                );
                if kind.is_rest() {
                    assert_eq!(start, pixels(&step(kind, 0.0)), "{design:?} {style:?}");
                }
                let mut sample = Vec::new();
                for phase in [0.18, 0.34, 0.49, 0.63, 0.81] {
                    sample.extend(pixels(&state(phase)));
                    let mut out = state(phase);
                    for y in [-0.88, 0.88] {
                        out.overlay.tracking.head = Point::new(0.475, y);
                        let b = build(&out).bounding_box;
                        assert!(
                            b.x >= -0.0001
                                && b.y >= -0.0001
                                && b.right() <= 64.0001
                                && b.bottom() <= 64.0001,
                            "{design:?} {kind:?} {style:?} {phase} {b:?}"
                        );
                    }
                }
                for other in &samples {
                    let changed = changes(other, &sample);
                    assert!(
                        changed > 320,
                        "{design:?} {kind:?} {style:?} only {changed} changed pixels"
                    );
                }
                samples.push(sample);

                let mut transition = blended(kind, ActionKind::Sleep, 0);
                transition.overlay.from_variation = style;
                assert_eq!(
                    build(&transition).parts,
                    build(&state(0.6)).parts,
                    "{design:?} {style:?} lost on interruption"
                );
            }
        }
    }
}

#[test]
fn the_tail_dips_behind_the_shoulders_during_a_head_on_turn() {
    use pet_render::{build_frame_with_look, PetLook};
    for look in [PetLook::Ink, PetLook::Ginger, PetLook::Calico] {
        for action in [ActionKind::Walk, ActionKind::Run, ActionKind::Stand] {
            for phase in [0.0, 0.25, 0.5, 0.75] {
                let mut out = step(action, phase);
                out.overlay.tracking.turn = Some(pet_core::Turn {
                    head: 0.64,
                    body: 0.35,
                    tail: 0.0,
                });
                let frame = build_frame_with_look(
                    &out,
                    &PetConfig::default(),
                    &CatAppearance::default(),
                    Some(look),
                );
                let forehead = part(&frame, PartKind::Head).y - frame.size_px * 0.105;
                let tail = part(&frame, PartKind::TailTip).y;
                assert!(
                    tail > forehead,
                    "{look:?} {action:?} {phase}: {tail} <= {forehead}"
                );
            }
        }
    }
}
