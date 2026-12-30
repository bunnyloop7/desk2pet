pub mod fullscreen;
pub mod geometry;
pub mod windows;

pub use fullscreen::{
    FullscreenAction, FullscreenGuard, WindowsFullscreenSignal, POLL_INTERVAL_MS,
};
pub use geometry::{
    clamp_to_work_areas, covers_work_area, display_at, display_by_id, display_for_rect,
    dock_rect_from, logical_frames, physical_to_logical, shared_seam, DisplayInfo, DockSource,
    Footprint, PhysicalDisplay, Placement, Point, Rect, Seam,
};
pub use windows::{
    build_perch_surfaces, filter_perch_windows, is_perch_candidate, occludes, score_surfaces,
    subtract_occluded_spans, HeadroomPosture, PerchConfig, PerchSurface, PlatformConvention,
    ScoredSurface, SurfaceKey, SurfaceKind, WindowSnapshot, MIN_PERCH_HEIGHT, MIN_PERCH_WIDTH,
    MIN_VISIBLE_ALPHA,
};
