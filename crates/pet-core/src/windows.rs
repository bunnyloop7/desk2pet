use serde::{Deserialize, Serialize};

use crate::geometry::{shared_seam, DisplayInfo, Point, Rect};

pub const MIN_PERCH_WIDTH: f32 = 120.0;
pub const MIN_PERCH_HEIGHT: f32 = 80.0;
pub const MIN_BOX_WIDTH: f32 = 72.0;
pub const MIN_BOX_HEIGHT: f32 = 36.0;
pub const MIN_VISIBLE_ALPHA: f32 = 0.05;
const MAC_KEEPOUT_WIDTH: f32 = 78.0;
const WINDOWS_KEEPOUT_WIDTH: f32 = 140.0;
const REPEAT_PENALTY: f32 = 1.0;
const CURSOR_RADIUS: f32 = 200.0;
const CURSOR_PENALTY: f32 = 0.5;
const DISTANCE_SCALE: f32 = 1000.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowSnapshot {
    pub id: u64,
    pub owner_name: String,
    pub bounds: Rect,
    pub z_order: usize,
    pub is_visible: bool,
    pub is_minimized: bool,
    pub is_maximized: bool,
    pub is_transparent: bool,
    pub alpha: f32,
    pub is_click_through: bool,
    pub is_on_current_desktop: bool,
    pub is_self: bool,
    pub is_regular_app: bool,
    pub is_cloaked: bool,
    #[serde(default)]
    pub is_box: bool,
    #[serde(default)]
    pub parent_window_id: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlatformConvention {
    MacOs,
    Windows,
}

impl PlatformConvention {
    pub fn keepout_span(self, bounds: &Rect) -> (f32, f32) {
        match self {
            Self::MacOs => (bounds.left(), bounds.left() + MAC_KEEPOUT_WIDTH),
            Self::Windows => (bounds.right() - WINDOWS_KEEPOUT_WIDTH, bounds.right()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SurfaceKind {
    WindowTop,
    WindowBottom,
    WindowLeft,
    WindowRight,
    TaskbarOrDock,
    DesktopIcon,
    ScreenEdge,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HeadroomPosture {
    Standing,
    LoafOnly,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PerchSurface {
    pub window_id: Option<u64>,
    pub kind: SurfaceKind,
    pub span_start: f32,
    pub span_end: f32,
    pub anchor_coord: f32,
    pub headroom_px: f32,
    pub posture_limit: HeadroomPosture,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct SurfaceKey {
    pub window_id: Option<u64>,
    pub kind: SurfaceKind,
    pub anchor: i32,
    pub start: i32,
}

impl PerchSurface {
    pub fn key(&self) -> SurfaceKey {
        let (anchor, start) = match self.window_id {
            Some(_) => (0, 0),
            None => (self.anchor_coord as i32, self.span_start as i32),
        };
        SurfaceKey {
            window_id: self.window_id,
            kind: self.kind,
            anchor,
            start,
        }
    }

    pub fn nearest_point(&self, point: Point) -> Point {
        let along = |value: f32| value.max(self.span_start).min(self.span_end);
        match self.kind {
            SurfaceKind::WindowTop
            | SurfaceKind::WindowBottom
            | SurfaceKind::TaskbarOrDock
            | SurfaceKind::DesktopIcon => Point::new(along(point.x), self.anchor_coord),
            SurfaceKind::WindowLeft | SurfaceKind::WindowRight | SurfaceKind::ScreenEdge => {
                Point::new(self.anchor_coord, along(point.y))
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PerchConfig {
    pub pet_width: f32,
    pub pet_standing_height: f32,
    pub pet_loaf_height: f32,
    pub min_span_px: f32,
    pub convention: PlatformConvention,
}

impl PerchConfig {
    pub fn new(
        pet_width: f32,
        pet_standing_height: f32,
        pet_loaf_height: f32,
        convention: PlatformConvention,
    ) -> Self {
        Self {
            pet_width,
            pet_standing_height,
            pet_loaf_height,
            min_span_px: pet_width * 3.0 / 5.0,
            convention,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ScoredSurface {
    pub surface: PerchSurface,
    pub score: f32,
}

fn is_visible_surface(window: &WindowSnapshot) -> bool {
    window.is_visible
        && !window.is_minimized
        && !window.is_cloaked
        && !window.is_transparent
        && window.alpha >= MIN_VISIBLE_ALPHA
        && window.is_on_current_desktop
        && !window.is_click_through
        && !window.is_self
}

pub fn occludes(window: &WindowSnapshot) -> bool {
    is_visible_surface(window) && window.parent_window_id.is_none()
}

pub fn is_perch_candidate(window: &WindowSnapshot, excluded_apps: &[String]) -> bool {
    let owner = window.owner_name.to_lowercase();
    let (min_width, min_height) = if window.is_box {
        (MIN_BOX_WIDTH, MIN_BOX_HEIGHT)
    } else {
        (MIN_PERCH_WIDTH, MIN_PERCH_HEIGHT)
    };
    is_visible_surface(window)
        && (window.parent_window_id.is_some() || !window.is_maximized)
        && window.is_regular_app
        && window.bounds.width >= min_width
        && window.bounds.height >= min_height
        && !excluded_apps.iter().any(|app| app.to_lowercase() == owner)
}

pub fn filter_perch_windows<'a>(
    windows: &'a [WindowSnapshot],
    excluded_apps: &[String],
) -> Vec<&'a WindowSnapshot> {
    windows
        .iter()
        .filter(|w| is_perch_candidate(w, excluded_apps))
        .collect()
}

pub fn subtract_occluded_spans(
    edge_start: f32,
    edge_end: f32,
    blockers: &[(f32, f32)],
) -> Vec<(f32, f32)> {
    let mut covered: Vec<(f32, f32)> = blockers
        .iter()
        .map(|&(start, end)| (start.max(edge_start), end.min(edge_end)))
        .filter(|(start, end)| end > start)
        .collect();
    covered.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut exposed = Vec::new();
    let mut cursor = edge_start;
    for (start, end) in covered {
        if start > cursor {
            exposed.push((cursor, start));
        }
        cursor = cursor.max(end);
    }
    if edge_end > cursor {
        exposed.push((cursor, edge_end));
    }
    exposed
}

struct Edge {
    window_id: Option<u64>,
    kind: SurfaceKind,
    start: f32,
    end: f32,
    anchor: f32,
    headroom: f32,
}

fn push_exposed(
    surfaces: &mut Vec<PerchSurface>,
    edge: Edge,
    blockers: &[(f32, f32)],
    config: &PerchConfig,
) {
    let posture_limit = if edge.headroom >= config.pet_standing_height {
        HeadroomPosture::Standing
    } else {
        HeadroomPosture::LoafOnly
    };
    surfaces.extend(
        subtract_occluded_spans(edge.start, edge.end, blockers)
            .into_iter()
            .filter(|(start, end)| end - start >= config.min_span_px)
            .map(|(span_start, span_end)| PerchSurface {
                window_id: edge.window_id,
                kind: edge.kind,
                span_start,
                span_end,
                anchor_coord: edge.anchor,
                headroom_px: edge.headroom,
                posture_limit,
            }),
    );
}

fn push_window_edges(
    surfaces: &mut Vec<PerchSurface>,
    window: &WindowSnapshot,
    occluders: &[Rect],
    area: &Rect,
    config: &PerchConfig,
) {
    let bounds = window.bounds;
    let horizontal = (
        bounds.left().max(area.left()),
        bounds.right().min(area.right()),
    );
    let vertical = (
        bounds.top().max(area.top()),
        bounds.bottom().min(area.bottom()),
    );
    let edge = |kind, (start, end): (f32, f32), anchor, headroom| Edge {
        window_id: Some(window.id),
        kind,
        start,
        end,
        anchor,
        headroom,
    };
    let across = |covers: &dyn Fn(&Rect) -> bool| -> Vec<(f32, f32)> {
        occluders
            .iter()
            .filter(|o| covers(o))
            .map(|o| (o.left(), o.right()))
            .collect()
    };
    let down = |covers: &dyn Fn(&Rect) -> bool| -> Vec<(f32, f32)> {
        occluders
            .iter()
            .filter(|o| covers(o))
            .map(|o| (o.top(), o.bottom()))
            .collect()
    };

    let box_config = if window.is_box {
        PerchConfig {
            min_span_px: (config.min_span_px * 0.65)
                .max(36.0)
                .min(config.min_span_px),
            ..*config
        }
    } else {
        *config
    };
    let effective = &box_config;

    let top = bounds.top();
    let above = top - area.top();
    if top < area.bottom() && above >= effective.pet_loaf_height {
        let mut blockers = across(&|o| o.top() <= top && top < o.bottom());
        if !window.is_box {
            blockers.push(effective.convention.keepout_span(&bounds));
        }
        let top_edge = edge(SurfaceKind::WindowTop, horizontal, top, above);
        push_exposed(surfaces, top_edge, &blockers, effective);
    }

    let bottom = bounds.bottom();
    let below = area.bottom() - bottom;
    if bottom > area.top() && below >= effective.pet_loaf_height {
        let blockers = across(&|o| o.top() < bottom && bottom <= o.bottom());
        let bottom_edge = edge(SurfaceKind::WindowBottom, horizontal, bottom, below);
        push_exposed(surfaces, bottom_edge, &blockers, effective);
    }

    let left = bounds.left();
    let outside_left = left - area.left();
    if left < area.right() && outside_left >= effective.min_span_px {
        let blockers = down(&|o| o.left() <= left && left < o.right());
        let left_edge = edge(SurfaceKind::WindowLeft, vertical, left, outside_left);
        push_exposed(surfaces, left_edge, &blockers, effective);
    }

    let right = bounds.right();
    let outside_right = area.right() - right;
    if right > area.left() && outside_right >= effective.min_span_px {
        let blockers = down(&|o| o.left() < right && right <= o.right());
        let right_edge = edge(SurfaceKind::WindowRight, vertical, right, outside_right);
        push_exposed(surfaces, right_edge, &blockers, effective);
    }
}

fn push_display_edges(
    surfaces: &mut Vec<PerchSurface>,
    display: &DisplayInfo,
    displays: &[DisplayInfo],
    config: &PerchConfig,
) {
    let frame = display.frame;
    let area = display.work_area;
    let floor = |start, end, anchor: f32| Edge {
        window_id: None,
        kind: SurfaceKind::TaskbarOrDock,
        start,
        end,
        anchor,
        headroom: anchor - area.top(),
    };
    let bottom_bar = display
        .dock_rect
        .filter(|bar| bar.width > bar.height && bar.bottom() >= frame.bottom() - 1.0);
    match bottom_bar {
        Some(bar) => {
            let start = bar.left().max(frame.left());
            let end = bar.right().min(frame.right());
            push_exposed(surfaces, floor(start, end, bar.top()), &[], config);
            let beside = floor(area.left(), area.right(), frame.bottom());
            push_exposed(surfaces, beside, &[(start, end)], config);
        }
        None => {
            let whole = floor(area.left(), area.right(), area.bottom());
            push_exposed(surfaces, whole, &[], config);
            if let Some(bar) = display.dock_rect.filter(|bar| bar.height > bar.width) {
                let start = bar.left().max(frame.left());
                let end = bar.right().min(frame.right());
                let above = bar.top() - area.top();
                if end - start >= 36.0 && above >= config.pet_loaf_height {
                    let dock_config = PerchConfig {
                        min_span_px: config.min_span_px.min(36.0),
                        ..*config
                    };
                    push_exposed(surfaces, floor(start, end, bar.top()), &[], &dock_config);
                }
            }
        }
    }
    for x in [area.left(), area.right()] {
        let seams: Vec<(f32, f32)> = displays
            .iter()
            .filter(|other| other.display_id != display.display_id)
            .filter_map(|other| shared_seam(&frame, &other.frame))
            .filter(|seam| seam.vertical && (seam.coord - x).abs() < 1.0)
            .map(|seam| (seam.start, seam.end))
            .collect();
        let side = Edge {
            window_id: None,
            kind: SurfaceKind::ScreenEdge,
            start: area.top(),
            end: area.bottom(),
            anchor: x,
            headroom: area.width,
        };
        push_exposed(surfaces, side, &seams, config);
    }
}

pub const MIN_DESKTOP_ICON_PX: f32 = 28.0;
pub const MAX_DESKTOP_ICON_PX: f32 = 240.0;

pub fn build_desktop_icon_surfaces(
    icons: &[Rect],
    windows: &[WindowSnapshot],
    displays: &[DisplayInfo],
    config: &PerchConfig,
) -> Vec<PerchSurface> {
    if config.convention != PlatformConvention::Windows || icons.is_empty() {
        return Vec::new();
    }
    let occluders: Vec<Rect> = windows
        .iter()
        .filter(|w| occludes(w))
        .map(|w| w.bounds)
        .collect();
    let icon_config = PerchConfig {
        min_span_px: MIN_DESKTOP_ICON_PX,
        ..*config
    };
    let mut surfaces = Vec::new();
    for &icon in icons {
        if !(MIN_DESKTOP_ICON_PX..=MAX_DESKTOP_ICON_PX).contains(&icon.width)
            || !(MIN_DESKTOP_ICON_PX..=MAX_DESKTOP_ICON_PX).contains(&icon.height)
        {
            continue;
        }
        let Some(display) = displays.iter().find(|d| {
            let a = d.work_area;
            icon.center().x >= a.left()
                && icon.center().x <= a.right()
                && icon.top() >= a.top()
                && icon.top() < a.bottom()
        }) else {
            continue;
        };
        let area = display.work_area;
        let top = icon.top();
        let above = top - area.top();
        if above < icon_config.pet_loaf_height {
            continue;
        }
        let horizontal = (icon.left().max(area.left()), icon.right().min(area.right()));
        // Any visible top-level window overlapping the icon's top edge or headroom hides the icon.
        let blockers: Vec<(f32, f32)> = occluders
            .iter()
            .filter(|o| o.top() <= top && top < o.bottom())
            .map(|o| (o.left(), o.right()))
            .collect();
        let edge = Edge {
            window_id: None,
            kind: SurfaceKind::DesktopIcon,
            start: horizontal.0,
            end: horizontal.1,
            anchor: top,
            headroom: above,
        };
        push_exposed(&mut surfaces, edge, &blockers, &icon_config);
    }
    surfaces
}

pub fn build_perch_surfaces(
    windows: &[WindowSnapshot],
    displays: &[DisplayInfo],
    excluded_apps: &[String],
    config: &PerchConfig,
) -> Vec<PerchSurface> {
    let mut surfaces = Vec::new();
    for window in filter_perch_windows(windows, excluded_apps) {
        let occluders: Vec<Rect> = windows
            .iter()
            .filter(|o| {
                o.z_order < window.z_order && Some(o.id) != window.parent_window_id && occludes(o)
            })
            .map(|o| o.bounds)
            .collect();
        for display in displays {
            push_window_edges(
                &mut surfaces,
                window,
                &occluders,
                &display.work_area,
                config,
            );
        }
    }
    for display in displays {
        push_display_edges(&mut surfaces, display, displays, config);
    }
    surfaces
}

fn surface_score(
    surface: &PerchSurface,
    pet_pos: Point,
    cursor_pos: Point,
    last_surface_key: Option<&SurfaceKey>,
) -> f32 {
    let distance = pet_pos.distance_to(surface.nearest_point(pet_pos));
    let cursor_distance = cursor_pos.distance_to(surface.nearest_point(cursor_pos));
    let repeat = if last_surface_key == Some(&surface.key()) {
        REPEAT_PENALTY
    } else {
        0.0
    };
    let crowding = (1.0 - cursor_distance / CURSOR_RADIUS).max(0.0) * CURSOR_PENALTY;
    -distance / DISTANCE_SCALE - repeat - crowding
}

pub fn score_surfaces(
    surfaces: &[PerchSurface],
    pet_pos: Point,
    cursor_pos: Point,
    last_surface_key: Option<&SurfaceKey>,
) -> Vec<ScoredSurface> {
    let mut scored: Vec<ScoredSurface> = surfaces
        .iter()
        .map(|surface| ScoredSurface {
            score: surface_score(surface, pet_pos, cursor_pos, last_surface_key),
            surface: surface.clone(),
        })
        .collect();
    scored.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.surface.key().cmp(&b.surface.key()))
            .then_with(|| a.surface.span_start.total_cmp(&b.surface.span_start))
    });
    scored
}
