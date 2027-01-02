pub mod action;
pub mod config;
pub mod engine;
pub mod focus;
pub mod fullscreen;
pub mod geometry;
pub mod interaction;
pub mod lure;
pub mod physics;
pub mod toy;
mod tracking;
mod variation;
pub use tracking::{Emote, SecondaryPose, TrackingPose, Turn};
pub use variation::MotionVariant;
pub mod windows;

pub use action::{
    ActionKind, BlendState, Facing, InterruptPriority, MicroMotionScheduler, MicroWindow,
    MovementMode, OverlayMicroMotion, SoundCue, BLEND_MS,
};
pub use config::{ActivityRange, BodyProfile, Liveliness, PetConfig, PetSpecies};
pub use engine::{
    circadian_bias, CircadianBias, FullscreenSignal, GroupFrame, InputEvent, PetCommand, PetEngine,
    PetGroup, PetInput, PetStats, Rng64, ShellRequest, StepOutput, Temperament, Together,
    TrackedWindowEvent, FRAME_MS, MAX_PETS,
};
pub use focus::{FocusCommand, FocusStatus, FocusTimer, FOCUS_25_MIN_MS, FOCUS_50_MIN_MS};
pub use fullscreen::{
    FullscreenAction, FullscreenGuard, WindowsFullscreenSignal, POLL_INTERVAL_MS,
};
pub use geometry::{
    clamp_to_work_areas, covers_work_area, display_at, display_by_id, display_for_rect,
    dock_rect_from, logical_frames, physical_to_logical, shared_seam, DisplayInfo, DockSource,
    Footprint, PhysicalDisplay, Placement, Point, Rect, Seam,
};
pub use interaction::{
    classify_gesture, inside_window_interior, path_crosses_interior, typing_vacate_target,
    CursorShape, Gesture, GuardDecision, GuardFrame, InteractionGuard,
};
pub use lure::{
    recommended_cursor_poll_hz, wiggle_stroke_threshold, InterestBand, InterestTracker, LureEvent,
    LureMood, LureSample,
};
pub use physics::{
    foot_slide_error_px, hit_test_grab_zone, hold_milestone, stride_phase_for_distance, GrabZone,
    HoldMilestone, HoldPhysics, HoldPose, Release, HOLD_STEP_S, MAX_HOLD_FRAME_S, MAX_THROW_PX,
};
pub use toy::ToyState;
pub use windows::{
    build_desktop_icon_surfaces, build_perch_surfaces, filter_perch_windows, is_perch_candidate,
    occludes, score_surfaces, subtract_occluded_spans, HeadroomPosture, PerchConfig, PerchSurface,
    PlatformConvention, ScoredSurface, SurfaceKey, SurfaceKind, WindowSnapshot,
    MAX_DESKTOP_ICON_PX, MIN_BOX_HEIGHT, MIN_BOX_WIDTH, MIN_DESKTOP_ICON_PX, MIN_PERCH_HEIGHT,
    MIN_PERCH_WIDTH, MIN_VISIBLE_ALPHA,
};
