mod common;

use common::{display, main_display, window};
use pet_core::{
    build_perch_surfaces, filter_perch_windows, occludes, score_surfaces, subtract_occluded_spans,
    HeadroomPosture, PerchConfig, PerchSurface, PlatformConvention, Point, Rect, SurfaceKind,
    WindowSnapshot,
};

fn config(convention: PlatformConvention) -> PerchConfig {
    PerchConfig::new(100.0, 120.0, 60.0, convention)
}

fn surfaces_of(
    windows: &[WindowSnapshot],
    convention: PlatformConvention,
    id: u64,
    kind: SurfaceKind,
) -> Vec<PerchSurface> {
    build_perch_surfaces(windows, &[main_display()], &[], &config(convention))
        .into_iter()
        .filter(|s| s.window_id == Some(id) && s.kind == kind)
        .collect()
}

fn spans(surfaces: &[PerchSurface]) -> Vec<(f32, f32)> {
    surfaces
        .iter()
        .map(|s| (s.span_start, s.span_end))
        .collect()
}

#[test]
fn min_span_defaults_to_sixty_percent_of_pet_width() {
    assert_eq!(config(PlatformConvention::MacOs).min_span_px, 60.0);
}

#[test]
fn filtering_drops_every_non_perch_window() {
    let base = Rect::new(100.0, 300.0, 600.0, 400.0);
    let mut windows: Vec<WindowSnapshot> =
        (1..=14).map(|id| window(id, id as usize, base)).collect();
    windows[1].is_visible = false;
    windows[2].is_minimized = true;
    windows[3].is_maximized = true;
    windows[4].is_cloaked = true;
    windows[5].is_transparent = true;
    windows[6].alpha = 0.04;
    windows[7].is_click_through = true;
    windows[8].is_on_current_desktop = false;
    windows[9].bounds.width = 119.0;
    windows[10].bounds.height = 79.0;
    windows[11].is_self = true;
    windows[12].is_regular_app = false;
    windows[13].owner_name = "Secret Tool".to_string();
    let kept: Vec<u64> = filter_perch_windows(&windows, &["secret TOOL".to_string()])
        .iter()
        .map(|w| w.id)
        .collect();
    assert_eq!(kept, vec![1]);
}

#[test]
fn boundary_size_and_alpha_are_kept() {
    let mut w = window(1, 0, Rect::new(100.0, 300.0, 120.0, 80.0));
    w.alpha = 0.05;
    assert_eq!(filter_perch_windows(&[w], &[]).len(), 1);
}

#[test]
fn occlusion_ignores_perch_eligibility_but_respects_visibility() {
    let mut maximized = window(1, 0, Rect::new(0.0, 0.0, 10.0, 10.0));
    maximized.is_maximized = true;
    maximized.is_regular_app = false;
    assert!(occludes(&maximized));
    let mut overlay = window(2, 0, Rect::new(0.0, 0.0, 10.0, 10.0));
    overlay.is_click_through = true;
    assert!(!occludes(&overlay));
    let mut ghost = window(3, 0, Rect::new(0.0, 0.0, 10.0, 10.0));
    ghost.alpha = 0.01;
    assert!(!occludes(&ghost));
    let mut me = window(4, 0, Rect::new(0.0, 0.0, 10.0, 10.0));
    me.is_self = true;
    assert!(!occludes(&me));
}

#[test]
fn clipper_subtracts_overlapping_unordered_blockers() {
    assert_eq!(
        subtract_occluded_spans(0.0, 100.0, &[(60.0, 70.0), (10.0, 30.0), (20.0, 40.0)]),
        vec![(0.0, 10.0), (40.0, 60.0), (70.0, 100.0)]
    );
    assert_eq!(
        subtract_occluded_spans(0.0, 100.0, &[(-50.0, 10.0), (90.0, 500.0)]),
        vec![(10.0, 90.0)]
    );
    assert_eq!(
        subtract_occluded_spans(0.0, 100.0, &[(-1.0, 101.0)]),
        Vec::<(f32, f32)>::new()
    );
    assert_eq!(
        subtract_occluded_spans(0.0, 100.0, &[(200.0, 300.0), (50.0, 50.0)]),
        vec![(0.0, 100.0)]
    );
    assert_eq!(
        subtract_occluded_spans(5.0, 5.0, &[]),
        Vec::<(f32, f32)>::new()
    );
}

#[test]
fn mac_keepout_trims_the_top_left() {
    let windows = [window(1, 0, Rect::new(200.0, 400.0, 600.0, 300.0))];
    let top = surfaces_of(
        &windows,
        PlatformConvention::MacOs,
        1,
        SurfaceKind::WindowTop,
    );
    assert_eq!(spans(&top), vec![(278.0, 800.0)]);
    assert_eq!(top[0].anchor_coord, 400.0);
    assert_eq!(top[0].headroom_px, 370.0);
    assert_eq!(top[0].posture_limit, HeadroomPosture::Standing);
}

#[test]
fn windows_keepout_trims_the_top_right() {
    let windows = [window(1, 0, Rect::new(200.0, 400.0, 600.0, 300.0))];
    let top = surfaces_of(
        &windows,
        PlatformConvention::Windows,
        1,
        SurfaceKind::WindowTop,
    );
    assert_eq!(spans(&top), vec![(200.0, 660.0)]);
}

#[test]
fn maximized_and_excluded_windows_still_hide_lower_edges() {
    let mut front = window(1, 0, Rect::new(400.0, 300.0, 200.0, 300.0));
    front.is_maximized = true;
    let mut helper = window(2, 1, Rect::new(700.0, 350.0, 50.0, 100.0));
    helper.is_regular_app = false;
    let back = window(3, 2, Rect::new(200.0, 400.0, 800.0, 300.0));
    let windows = [front, helper, back];
    let top = surfaces_of(
        &windows,
        PlatformConvention::MacOs,
        3,
        SurfaceKind::WindowTop,
    );
    assert_eq!(
        spans(&top),
        vec![(278.0, 400.0), (600.0, 700.0), (750.0, 1000.0)]
    );
}

#[test]
fn windows_behind_do_not_hide_front_edges() {
    let front = window(1, 0, Rect::new(200.0, 400.0, 600.0, 300.0));
    let back = window(2, 1, Rect::new(0.0, 100.0, 1400.0, 800.0));
    let top = surfaces_of(
        &[front, back],
        PlatformConvention::MacOs,
        1,
        SurfaceKind::WindowTop,
    );
    assert_eq!(spans(&top), vec![(278.0, 800.0)]);
}

#[test]
fn narrow_leftover_spans_are_rejected() {
    let front = window(1, 0, Rect::new(319.0, 300.0, 431.0, 300.0));
    let back = window(2, 1, Rect::new(200.0, 400.0, 600.0, 300.0));
    let top = surfaces_of(
        &[front, back],
        PlatformConvention::MacOs,
        2,
        SurfaceKind::WindowTop,
    );
    assert_eq!(spans(&top), Vec::<(f32, f32)>::new());
}

#[test]
fn headroom_selects_posture_or_rejects_the_top_edge() {
    for (top_y, expected) in [
        (150.0, Some(HeadroomPosture::Standing)),
        (149.0, Some(HeadroomPosture::LoafOnly)),
        (90.0, Some(HeadroomPosture::LoafOnly)),
        (89.0, None),
    ] {
        let windows = [window(1, 0, Rect::new(200.0, top_y, 600.0, 300.0))];
        let top = surfaces_of(
            &windows,
            PlatformConvention::MacOs,
            1,
            SurfaceKind::WindowTop,
        );
        assert_eq!(top.first().map(|s| s.posture_limit), expected, "y={top_y}");
    }
}

#[test]
fn side_and_bottom_edges_are_clipped_and_need_outer_room() {
    let blocker = window(1, 0, Rect::new(150.0, 500.0, 100.0, 100.0));
    let target = window(2, 1, Rect::new(200.0, 400.0, 600.0, 300.0));
    let windows = [blocker, target];
    let left = surfaces_of(
        &windows,
        PlatformConvention::MacOs,
        2,
        SurfaceKind::WindowLeft,
    );
    assert_eq!(spans(&left), vec![(400.0, 500.0), (600.0, 700.0)]);
    assert_eq!(left[0].anchor_coord, 200.0);
    let right = surfaces_of(
        &windows,
        PlatformConvention::MacOs,
        2,
        SurfaceKind::WindowRight,
    );
    assert_eq!(spans(&right), vec![(400.0, 700.0)]);
    assert_eq!(right[0].anchor_coord, 800.0);
    let bottom = surfaces_of(
        &windows,
        PlatformConvention::MacOs,
        2,
        SurfaceKind::WindowBottom,
    );
    assert_eq!(spans(&bottom), vec![(200.0, 800.0)]);
    assert_eq!(bottom[0].anchor_coord, 700.0);

    let flush = [window(3, 0, Rect::new(0.0, 400.0, 600.0, 540.0))];
    for kind in [SurfaceKind::WindowLeft, SurfaceKind::WindowBottom] {
        assert!(surfaces_of(&flush, PlatformConvention::MacOs, 3, kind).is_empty());
    }
}

#[test]
fn floor_and_screen_sides_exist_without_any_window() {
    let surfaces = build_perch_surfaces(
        &[],
        &[main_display()],
        &[],
        &config(PlatformConvention::MacOs),
    );
    assert_eq!(surfaces.len(), 3);
    let floor = surfaces
        .iter()
        .find(|s| s.kind == SurfaceKind::TaskbarOrDock)
        .unwrap();
    assert_eq!(
        (floor.span_start, floor.span_end, floor.anchor_coord),
        (0.0, 1500.0, 950.0)
    );
    let sides: Vec<f32> = surfaces
        .iter()
        .filter(|s| s.kind == SurfaceKind::ScreenEdge)
        .filter(|s| (s.span_start, s.span_end) == (30.0, 950.0))
        .map(|s| s.anchor_coord)
        .collect();
    assert_eq!(sides, vec![0.0, 1500.0]);
}

#[test]
fn dock_top_is_a_surface_and_the_screen_bottom_fills_the_gaps() {
    let mut display = main_display();
    display.dock_rect = Some(Rect::new(400.0, 950.0, 700.0, 50.0));
    let surfaces = build_perch_surfaces(&[], &[display], &[], &config(PlatformConvention::MacOs));
    let floor: Vec<(f32, f32, f32)> = surfaces
        .iter()
        .filter(|s| s.kind == SurfaceKind::TaskbarOrDock)
        .map(|s| (s.span_start, s.span_end, s.anchor_coord))
        .collect();
    assert_eq!(
        floor,
        vec![
            (400.0, 1100.0, 950.0),
            (0.0, 400.0, 1000.0),
            (1100.0, 1500.0, 1000.0)
        ]
    );
}

#[test]
fn a_seam_between_monitors_is_not_a_climbable_side() {
    let side = display(
        "side",
        Rect::new(1500.0, 200.0, 1000.0, 600.0),
        Rect::new(1500.0, 200.0, 1000.0, 600.0),
    );
    let surfaces = build_perch_surfaces(
        &[],
        &[main_display(), side],
        &[],
        &config(PlatformConvention::MacOs),
    );
    let mut at_seam: Vec<(f32, f32)> = surfaces
        .iter()
        .filter(|s| s.anchor_coord == 1500.0)
        .map(|s| (s.span_start, s.span_end))
        .collect();
    at_seam.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(at_seam, vec![(30.0, 200.0), (800.0, 950.0)]);
}

fn top_surface(id: u64, start: f32, end: f32, y: f32) -> PerchSurface {
    PerchSurface {
        window_id: Some(id),
        kind: SurfaceKind::WindowTop,
        span_start: start,
        span_end: end,
        anchor_coord: y,
        headroom_px: 300.0,
        posture_limit: HeadroomPosture::Standing,
    }
}

fn ranking(surfaces: &[PerchSurface], cursor: Point, last: Option<u64>) -> Vec<u64> {
    let key = last.map(|id| {
        surfaces
            .iter()
            .find(|s| s.window_id == Some(id))
            .unwrap()
            .key()
    });
    score_surfaces(surfaces, Point::new(500.0, 500.0), cursor, key.as_ref())
        .iter()
        .map(|s| s.surface.window_id.unwrap())
        .collect()
}

#[test]
fn scoring_prefers_near_fresh_surfaces_away_from_the_cursor() {
    let near = top_surface(1, 400.0, 600.0, 500.0);
    let far = top_surface(2, 900.0, 1100.0, 500.0);
    let surfaces = [far, near];
    let away = Point::new(-5000.0, -5000.0);
    assert_eq!(ranking(&surfaces, away, None), vec![1, 2]);
    assert_eq!(ranking(&surfaces, away, Some(1)), vec![2, 1]);
    assert_eq!(
        ranking(&surfaces, Point::new(500.0, 500.0), None),
        vec![2, 1]
    );
}

#[test]
fn scoring_is_independent_of_input_order() {
    let a = top_surface(7, 400.0, 600.0, 500.0);
    let b = top_surface(3, 400.0, 600.0, 500.0);
    let away = Point::new(-5000.0, -5000.0);
    assert_eq!(ranking(&[a.clone(), b.clone()], away, None), vec![3, 7]);
    assert_eq!(ranking(&[b, a], away, None), vec![3, 7]);
}

#[test]
fn interior_boxes_inside_maximized_windows_and_side_docks_are_perchable() {
    let mut parent = window(10, 1, Rect::new(0.0, 30.0, 1500.0, 920.0));
    parent.is_maximized = true;
    let mut box_card = window(1001, 1, Rect::new(220.0, 360.0, 180.0, 90.0));
    box_card.is_box = true;
    box_card.parent_window_id = Some(10);
    let front = window(11, 0, Rect::new(340.0, 300.0, 200.0, 200.0));
    let top = surfaces_of(
        &[front, parent, box_card],
        PlatformConvention::MacOs,
        1001,
        SurfaceKind::WindowTop,
    );
    // Box skips titlebar keepout and is occluded only by windows in front of its parent.
    assert_eq!(spans(&top), vec![(220.0, 340.0)]);
    assert_eq!(top[0].anchor_coord, 360.0);

    let mut side_dock = main_display();
    side_dock.work_area = Rect::new(60.0, 30.0, 1440.0, 970.0);
    side_dock.dock_rect = Some(Rect::new(0.0, 260.0, 60.0, 460.0));
    let surfaces = build_perch_surfaces(&[], &[side_dock], &[], &config(PlatformConvention::MacOs));
    assert!(surfaces.iter().any(|s| {
        s.kind == SurfaceKind::TaskbarOrDock
            && (s.anchor_coord - 260.0).abs() < 1.0
            && s.span_start == 0.0
            && s.span_end == 60.0
    }));
}

#[test]
fn desktop_icons_respect_windows_only_occlusion_negative_monitors_and_dpi() {
    use pet_core::{
        build_desktop_icon_surfaces, logical_frames, physical_to_logical, DisplayInfo,
        PhysicalDisplay,
    };

    let left_secondary = DisplayInfo {
        display_id: "left".to_string(),
        frame: Rect::new(-1920.0, 0.0, 1920.0, 1080.0),
        work_area: Rect::new(-1920.0, 0.0, 1920.0, 1040.0),
        dock_rect: None,
        scale_factor: 1.5,
        refresh_hz: 60.0,
        is_primary: false,
        notch_inset_top: 0.0,
    };
    let primary = main_display();
    let displays = [left_secondary, primary];

    let icons = [
        // Exposed icon on negative-coordinate secondary monitor.
        Rect::new(-1800.0, 320.0, 64.0, 72.0),
        // Icon on primary monitor covered by an open window.
        Rect::new(300.0, 400.0, 64.0, 72.0),
        // Exposed icon on primary monitor.
        Rect::new(900.0, 420.0, 64.0, 72.0),
        // Tiny invalid icon filtered out.
        Rect::new(1000.0, 420.0, 12.0, 12.0),
    ];
    let covering = window(42, 0, Rect::new(200.0, 250.0, 300.0, 300.0));

    // macOS never builds desktop icon perches.
    assert!(build_desktop_icon_surfaces(
        &icons,
        std::slice::from_ref(&covering),
        &displays,
        &config(PlatformConvention::MacOs),
    )
    .is_empty());

    // Empty icon list (hidden desktop icons) produces zero surfaces.
    assert!(build_desktop_icon_surfaces(
        &[],
        std::slice::from_ref(&covering),
        &displays,
        &config(PlatformConvention::Windows),
    )
    .is_empty());

    // Windows exposes negative-coordinate & unoccluded primary icons, excludes covered & tiny ones.
    let built = build_desktop_icon_surfaces(
        &icons,
        &[covering],
        &displays,
        &config(PlatformConvention::Windows),
    );
    assert_eq!(built.len(), 2);
    assert!(built.iter().all(|s| s.kind == SurfaceKind::DesktopIcon));
    assert!(built
        .iter()
        .any(|s| (s.span_start - (-1800.0)).abs() < 1.0 && (s.anchor_coord - 320.0).abs() < 1.0));
    assert!(built
        .iter()
        .any(|s| (s.span_start - 900.0).abs() < 1.0 && (s.anchor_coord - 420.0).abs() < 1.0));

    // Mixed-DPI physical icon conversion keeps logical coordinates aligned.
    let phys = [
        PhysicalDisplay {
            frame: Rect::new(0.0, 0.0, 3840.0, 2160.0),
            scale_factor: 2.0,
            is_primary: true,
        },
        PhysicalDisplay {
            frame: Rect::new(3840.0, 0.0, 1920.0, 1080.0),
            scale_factor: 1.0,
            is_primary: false,
        },
    ];
    let logical = logical_frames(&phys);
    let icon_phys = Rect::new(4000.0, 300.0, 64.0, 72.0);
    let icon_log = physical_to_logical(&icon_phys, &phys, &logical);
    assert!((icon_log.x - (1920.0 + 160.0)).abs() < 1.0);
    assert!((icon_log.width - 64.0).abs() < 1.0);
}
