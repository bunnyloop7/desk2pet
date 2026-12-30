use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn distance_to(self, other: Point) -> f32 {
        (self.x - other.x).hypot(self.y - other.y)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn left(&self) -> f32 {
        self.x
    }

    pub fn top(&self) -> f32 {
        self.y
    }

    pub fn right(&self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.height
    }

    pub fn contains(&self, point: Point) -> bool {
        point.x >= self.left()
            && point.x < self.right()
            && point.y >= self.top()
            && point.y < self.bottom()
    }

    pub fn overlap_area(&self, other: &Rect) -> f32 {
        let width = self.right().min(other.right()) - self.left().max(other.left());
        let height = self.bottom().min(other.bottom()) - self.top().max(other.top());
        width.max(0.0) * height.max(0.0)
    }

    pub fn center(&self) -> Point {
        Point::new(self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    pub fn nearest_point(&self, point: Point) -> Point {
        Point::new(
            point.x.max(self.left()).min(self.right()),
            point.y.max(self.top()).min(self.bottom()),
        )
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DisplayInfo {
    pub display_id: String,
    pub frame: Rect,
    pub work_area: Rect,
    pub dock_rect: Option<Rect>,
    pub scale_factor: f32,
    pub refresh_hz: f32,
    pub is_primary: bool,
    pub notch_inset_top: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Footprint {
    pub half_width: f32,
    pub height: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    pub display_id: String,
    pub position: Point,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seam {
    pub vertical: bool,
    pub coord: f32,
    pub start: f32,
    pub end: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DockSource {
    Window,
    WorkAreaInset,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhysicalDisplay {
    pub frame: Rect,
    pub scale_factor: f32,
    pub is_primary: bool,
}

const SEAM_TOLERANCE: f32 = 0.5;
const MIN_DOCK_THICKNESS: f32 = 16.0;

pub fn display_at(displays: &[DisplayInfo], point: Point) -> Option<&DisplayInfo> {
    displays.iter().find(|d| d.frame.contains(point))
}

pub fn display_by_id<'a>(displays: &'a [DisplayInfo], id: &str) -> Option<&'a DisplayInfo> {
    displays.iter().find(|d| d.display_id == id)
}

fn best_frame_for(rect: &Rect, frames: impl Iterator<Item = Rect>) -> Option<usize> {
    let center = rect.center();
    frames
        .map(|frame| {
            (
                rect.overlap_area(&frame),
                center.distance_to(frame.nearest_point(center)),
            )
        })
        .enumerate()
        .min_by(|(_, a), (_, b)| b.0.total_cmp(&a.0).then(a.1.total_cmp(&b.1)))
        .map(|(index, _)| index)
}

pub fn display_for_rect<'a>(displays: &'a [DisplayInfo], rect: &Rect) -> Option<&'a DisplayInfo> {
    best_frame_for(rect, displays.iter().map(|d| d.frame)).map(|index| &displays[index])
}

fn clamp_axis(value: f32, min: f32, max: f32) -> f32 {
    if min > max {
        (min + max) / 2.0
    } else {
        value.clamp(min, max)
    }
}

pub fn clamp_to_work_areas(
    displays: &[DisplayInfo],
    point: Point,
    footprint: Footprint,
) -> Option<Placement> {
    displays
        .iter()
        .map(|display| {
            let area = display.work_area;
            let x = clamp_axis(
                point.x,
                area.left() + footprint.half_width,
                area.right() - footprint.half_width.max(1.0),
            );
            let top = (area.top() + footprint.height).min(area.bottom());
            let y = clamp_axis(point.y, top, area.bottom());
            (display, Point::new(x, y))
        })
        .min_by(|a, b| point.distance_to(a.1).total_cmp(&point.distance_to(b.1)))
        .map(|(display, position)| Placement {
            display_id: display.display_id.clone(),
            position,
        })
}

pub fn shared_seam(a: &Rect, b: &Rect) -> Option<Seam> {
    let touching = |x: f32, y: f32| (x - y).abs() < SEAM_TOLERANCE;
    let vertical = if touching(a.right(), b.left()) {
        Some(a.right())
    } else if touching(b.right(), a.left()) {
        Some(a.left())
    } else {
        None
    };
    if let Some(coord) = vertical {
        let start = a.top().max(b.top());
        let end = a.bottom().min(b.bottom());
        return (end > start).then_some(Seam {
            vertical: true,
            coord,
            start,
            end,
        });
    }
    let coord = if touching(a.bottom(), b.top()) {
        a.bottom()
    } else if touching(b.bottom(), a.top()) {
        a.top()
    } else {
        return None;
    };
    let start = a.left().max(b.left());
    let end = a.right().min(b.right());
    (end > start).then_some(Seam {
        vertical: false,
        coord,
        start,
        end,
    })
}

pub fn covers_work_area(bounds: &Rect, displays: &[DisplayInfo], tolerance: f32) -> bool {
    displays.iter().any(|d| {
        let area = d.work_area;
        bounds.left() <= area.left() + tolerance
            && bounds.top() <= area.top() + tolerance
            && bounds.right() >= area.right() - tolerance
            && bounds.bottom() >= area.bottom() - tolerance
    })
}

pub fn dock_rect_from(
    frame: &Rect,
    work_area: &Rect,
    bar_candidates: &[Rect],
) -> Option<(Rect, DockSource)> {
    let bar = bar_candidates.iter().find(|bar| {
        bar.overlap_area(frame) > 0.0
            && (bar.height < frame.height / 2.0 || bar.width < frame.width / 2.0)
    });
    if let Some(bar) = bar {
        return Some((*bar, DockSource::Window));
    }
    let insets = [
        (
            frame.bottom() - work_area.bottom(),
            Rect::new(
                frame.x,
                work_area.bottom(),
                frame.width,
                frame.bottom() - work_area.bottom(),
            ),
        ),
        (
            work_area.left() - frame.left(),
            Rect::new(
                frame.x,
                work_area.y,
                work_area.left() - frame.left(),
                work_area.height,
            ),
        ),
        (
            frame.right() - work_area.right(),
            Rect::new(
                work_area.right(),
                work_area.y,
                frame.right() - work_area.right(),
                work_area.height,
            ),
        ),
    ];
    insets
        .into_iter()
        .filter(|(thickness, _)| *thickness >= MIN_DOCK_THICKNESS)
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, rect)| (rect, DockSource::WorkAreaInset))
}

fn scaled(rect: &Rect, from: Point, to: Point, scale: f32) -> Rect {
    Rect::new(
        to.x + (rect.x - from.x) / scale,
        to.y + (rect.y - from.y) / scale,
        rect.width / scale,
        rect.height / scale,
    )
}

fn beside(
    anchor: &Rect,
    anchor_logical: &Rect,
    scale: f32,
    next: &PhysicalDisplay,
) -> Option<Rect> {
    let seam = shared_seam(anchor, &next.frame)?;
    let width = next.frame.width / next.scale_factor;
    let height = next.frame.height / next.scale_factor;
    let along_x = anchor_logical.x + (next.frame.x - anchor.x) / scale;
    let along_y = anchor_logical.y + (next.frame.y - anchor.y) / scale;
    let (x, y) = match (
        seam.vertical,
        seam.coord == anchor.right(),
        seam.coord == anchor.bottom(),
    ) {
        (true, true, _) => (anchor_logical.right(), along_y),
        (true, false, _) => (anchor_logical.left() - width, along_y),
        (false, _, true) => (along_x, anchor_logical.bottom()),
        (false, _, false) => (along_x, anchor_logical.top() - height),
    };
    Some(Rect::new(x, y, width, height))
}

pub fn logical_frames(displays: &[PhysicalDisplay]) -> Vec<Rect> {
    let detached =
        |d: &PhysicalDisplay| scaled(&d.frame, Point::default(), Point::default(), d.scale_factor);
    let mut placed: Vec<Option<Rect>> = vec![None; displays.len()];
    let root = displays.iter().position(|d| d.is_primary).unwrap_or(0);
    let mut queue = Vec::new();
    if let Some(primary) = displays.get(root) {
        placed[root] = Some(detached(primary));
        queue.push(root);
    }
    while let Some(index) = queue.pop() {
        let Some(anchor_logical) = placed[index] else {
            continue;
        };
        let anchor = displays[index];
        for (other, next) in displays.iter().enumerate() {
            if placed[other].is_some() {
                continue;
            }
            if let Some(rect) = beside(&anchor.frame, &anchor_logical, anchor.scale_factor, next) {
                placed[other] = Some(rect);
                queue.push(other);
            }
        }
    }
    placed
        .into_iter()
        .zip(displays)
        .map(|(rect, display)| rect.unwrap_or_else(|| detached(display)))
        .collect()
}

pub fn physical_to_logical(rect: &Rect, physical: &[PhysicalDisplay], logical: &[Rect]) -> Rect {
    match best_frame_for(rect, physical.iter().map(|d| d.frame)) {
        Some(index) if index < logical.len() => {
            let from = physical[index].frame;
            let to = logical[index];
            scaled(
                rect,
                Point::new(from.x, from.y),
                Point::new(to.x, to.y),
                physical[index].scale_factor,
            )
        }
        _ => *rect,
    }
}
