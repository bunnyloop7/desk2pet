mod common;

use common::{display, main_display};
use pet_core::{
    clamp_to_work_areas, covers_work_area, display_at, display_by_id, display_for_rect,
    dock_rect_from, logical_frames, physical_to_logical, shared_seam, DisplayInfo, DockSource,
    Footprint, PhysicalDisplay, Point, Rect, Seam,
};

const POINT_PET: Footprint = Footprint {
    half_width: 0.0,
    height: 0.0,
};

const PET: Footprint = Footprint {
    half_width: 50.0,
    height: 100.0,
};

fn offset_pair() -> Vec<DisplayInfo> {
    vec![
        main_display(),
        display(
            "side",
            Rect::new(1500.0, 200.0, 1000.0, 600.0),
            Rect::new(1500.0, 200.0, 1000.0, 600.0),
        ),
    ]
}

#[test]
fn rect_contains_is_half_open() {
    let rect = Rect::new(10.0, 20.0, 30.0, 40.0);
    assert!(rect.contains(Point::new(10.0, 20.0)));
    assert!(rect.contains(Point::new(39.9, 59.9)));
    assert!(!rect.contains(Point::new(40.0, 30.0)));
    assert!(!rect.contains(Point::new(20.0, 60.0)));
    assert!(!rect.contains(Point::new(9.9, 30.0)));
}

#[test]
fn overlap_area_is_zero_for_touching_rects() {
    let a = Rect::new(0.0, 0.0, 10.0, 10.0);
    assert_eq!(a.overlap_area(&Rect::new(10.0, 0.0, 10.0, 10.0)), 0.0);
    assert_eq!(a.overlap_area(&Rect::new(5.0, 5.0, 10.0, 10.0)), 25.0);
}

#[test]
fn display_lookup_by_point_id_and_rect() {
    let displays = offset_pair();
    assert_eq!(
        display_at(&displays, Point::new(1600.0, 300.0)).map(|d| d.display_id.as_str()),
        Some("side")
    );
    assert!(display_at(&displays, Point::new(1600.0, 100.0)).is_none());
    assert_eq!(
        display_by_id(&displays, "main").map(|d| d.frame.width),
        Some(1500.0)
    );
    assert!(display_by_id(&displays, "gone").is_none());
    let mostly_side = Rect::new(1400.0, 300.0, 400.0, 100.0);
    assert_eq!(
        display_for_rect(&displays, &mostly_side).map(|d| d.display_id.as_str()),
        Some("side")
    );
    let off_screen = Rect::new(5000.0, 300.0, 10.0, 10.0);
    assert_eq!(
        display_for_rect(&displays, &off_screen).map(|d| d.display_id.as_str()),
        Some("side")
    );
}

#[test]
fn clamp_keeps_a_position_already_inside() {
    let placed = clamp_to_work_areas(&offset_pair(), Point::new(700.0, 500.0), PET).unwrap();
    assert_eq!(placed.display_id, "main");
    assert_eq!(placed.position, Point::new(700.0, 500.0));
}

#[test]
fn clamp_never_sinks_below_the_floor_of_a_shorter_offset_display() {
    let placed = clamp_to_work_areas(&offset_pair(), Point::new(2000.0, 950.0), PET).unwrap();
    assert_eq!(placed.display_id, "side");
    assert_eq!(placed.position, Point::new(2000.0, 800.0));
}

#[test]
fn clamp_moves_a_stranded_position_to_the_nearest_display() {
    let placed = clamp_to_work_areas(&offset_pair(), Point::new(2000.0, 20.0), PET).unwrap();
    assert_eq!(placed.display_id, "side");
    assert_eq!(placed.position, Point::new(2000.0, 300.0));
    let far_left = clamp_to_work_areas(&offset_pair(), Point::new(-900.0, 400.0), PET).unwrap();
    assert_eq!(far_left.display_id, "main");
    assert_eq!(far_left.position, Point::new(50.0, 400.0));
}

#[test]
fn clamp_point_on_a_right_edge_stays_on_that_display() {
    let displays = vec![main_display()];
    let placed = clamp_to_work_areas(&displays, Point::new(1500.0, 500.0), POINT_PET).unwrap();
    assert!(display_at(&displays, placed.position).is_some());
}

#[test]
fn clamp_without_displays_returns_none() {
    assert!(clamp_to_work_areas(&[], Point::new(0.0, 0.0), PET).is_none());
}

#[test]
fn seam_is_only_the_touching_interval() {
    let displays = offset_pair();
    assert_eq!(
        shared_seam(&displays[0].frame, &displays[1].frame),
        Some(Seam {
            vertical: true,
            coord: 1500.0,
            start: 200.0,
            end: 800.0
        })
    );
    let below = Rect::new(300.0, 1000.0, 500.0, 500.0);
    assert_eq!(
        shared_seam(&displays[0].frame, &below),
        Some(Seam {
            vertical: false,
            coord: 1000.0,
            start: 300.0,
            end: 800.0
        })
    );
    assert_eq!(
        shared_seam(&displays[0].frame, &Rect::new(1600.0, 0.0, 100.0, 100.0)),
        None
    );
}

#[test]
fn covering_the_work_area_counts_as_maximized() {
    let displays = vec![main_display()];
    assert!(covers_work_area(
        &Rect::new(0.0, 30.0, 1500.0, 916.0),
        &displays,
        8.0
    ));
    assert!(covers_work_area(
        &Rect::new(0.0, 0.0, 1500.0, 1000.0),
        &displays,
        8.0
    ));
    assert!(!covers_work_area(
        &Rect::new(0.0, 30.0, 1400.0, 920.0),
        &displays,
        8.0
    ));
}

#[test]
fn dock_bar_window_gives_exact_dock_rect() {
    let frame = Rect::new(0.0, 0.0, 1500.0, 1000.0);
    let work = Rect::new(0.0, 30.0, 1500.0, 920.0);
    let bar = Rect::new(400.0, 950.0, 700.0, 50.0);
    assert_eq!(
        dock_rect_from(&frame, &work, &[frame, bar]),
        Some((bar, DockSource::Window))
    );
}

#[test]
fn full_screen_dock_window_falls_back_to_the_work_area_inset() {
    let frame = Rect::new(0.0, 0.0, 1500.0, 1000.0);
    let work = Rect::new(0.0, 30.0, 1500.0, 920.0);
    assert_eq!(
        dock_rect_from(&frame, &work, &[frame]),
        Some((
            Rect::new(0.0, 950.0, 1500.0, 50.0),
            DockSource::WorkAreaInset
        ))
    );
    let side_work = Rect::new(60.0, 30.0, 1440.0, 970.0);
    assert_eq!(
        dock_rect_from(&frame, &side_work, &[]),
        Some((Rect::new(0.0, 30.0, 60.0, 970.0), DockSource::WorkAreaInset))
    );
}

#[test]
fn hidden_dock_has_no_rect() {
    let frame = Rect::new(0.0, 0.0, 1500.0, 1000.0);
    let work = Rect::new(0.0, 30.0, 1500.0, 966.0);
    let hidden_bar = Rect::new(400.0, 1000.0, 700.0, 50.0);
    assert_eq!(dock_rect_from(&frame, &work, &[hidden_bar]), None);
}

#[test]
fn mixed_dpi_logical_layout_keeps_neighbours_touching() {
    let physical = vec![
        PhysicalDisplay {
            frame: Rect::new(0.0, 0.0, 3000.0, 1500.0),
            scale_factor: 1.5,
            is_primary: true,
        },
        PhysicalDisplay {
            frame: Rect::new(3000.0, 300.0, 1000.0, 800.0),
            scale_factor: 1.0,
            is_primary: false,
        },
        PhysicalDisplay {
            frame: Rect::new(-2000.0, 0.0, 2000.0, 1000.0),
            scale_factor: 2.0,
            is_primary: false,
        },
    ];
    let logical = logical_frames(&physical);
    assert_eq!(logical[0], Rect::new(0.0, 0.0, 2000.0, 1000.0));
    assert_eq!(logical[1], Rect::new(2000.0, 200.0, 1000.0, 800.0));
    assert_eq!(logical[2], Rect::new(-1000.0, 0.0, 1000.0, 500.0));
    assert_eq!(
        physical_to_logical(&Rect::new(300.0, 150.0, 600.0, 300.0), &physical, &logical),
        Rect::new(200.0, 100.0, 400.0, 200.0)
    );
    assert_eq!(
        physical_to_logical(&Rect::new(3100.0, 400.0, 200.0, 100.0), &physical, &logical),
        Rect::new(2100.0, 300.0, 200.0, 100.0)
    );
}
