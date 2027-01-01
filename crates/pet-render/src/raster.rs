use std::f32::consts::{FRAC_PI_2, PI, TAU};

use pet_core::Rect;

use crate::palette::Color;
use crate::scene::{PartTransform, PetVisualFrame, ShapePrimitive, Style};

pub const CACHE_CAP_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_LIVE_RASTER_PX: u32 = 440;
const MAX_RASTER_PX: u32 = 4096;
const SUBROWS: u32 = 4;
const CURVE_STEPS: usize = 32;
const CAP_STEPS: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RgbaBuffer {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

type Contour = Vec<[f32; 2]>;

fn arc_points(cx: f32, cy: f32, rx: f32, ry: f32, start: f32, end: f32, steps: usize) -> Contour {
    (0..=steps)
        .map(|i| {
            let angle = start + (end - start) * i as f32 / steps as f32;
            [cx + rx * angle.cos(), cy + ry * angle.sin()]
        })
        .collect()
}

pub(crate) fn outline(shape: &ShapePrimitive) -> (Contour, bool, Style) {
    match shape {
        ShapePrimitive::Capsule {
            x1,
            y1,
            x2,
            y2,
            radius,
            style,
        } => {
            let angle = (y2 - y1).atan2(x2 - x1);
            let mut points = arc_points(
                *x2,
                *y2,
                *radius,
                *radius,
                angle - FRAC_PI_2,
                angle + FRAC_PI_2,
                CURVE_STEPS / 2,
            );
            points.extend(arc_points(
                *x1,
                *y1,
                *radius,
                *radius,
                angle + FRAC_PI_2,
                angle + FRAC_PI_2 + PI,
                CURVE_STEPS / 2,
            ));
            (points, true, *style)
        }
        ShapePrimitive::Ellipse {
            cx,
            cy,
            rx,
            ry,
            rotation,
            style,
        } => {
            let (sin, cos) = rotation.sin_cos();
            let points = arc_points(0.0, 0.0, *rx, *ry, 0.0, TAU, CURVE_STEPS)
                .into_iter()
                .take(CURVE_STEPS)
                .map(|[x, y]| [cx + cos * x - sin * y, cy + sin * x + cos * y])
                .collect();
            (points, true, *style)
        }
        ShapePrimitive::Polygon { points, style } => (points.clone(), true, *style),
        ShapePrimitive::Polyline { points, style } => (points.clone(), false, *style),
        ShapePrimitive::Arc {
            cx,
            cy,
            radius,
            start,
            end,
            style,
        } => (
            arc_points(*cx, *cy, *radius, *radius, *start, *end, CURVE_STEPS / 2),
            false,
            *style,
        ),
    }
}

fn stroke_contours(path: &[[f32; 2]], closed: bool, width: f32) -> Vec<Contour> {
    let radius = width / 2.0;
    let count = if closed {
        path.len()
    } else {
        path.len().saturating_sub(1)
    };
    (0..count)
        .map(|i| {
            let (a, b) = (path[i], path[(i + 1) % path.len()]);
            let angle = (b[1] - a[1]).atan2(b[0] - a[0]);
            let mut cap = arc_points(
                b[0],
                b[1],
                radius,
                radius,
                angle - FRAC_PI_2,
                angle + FRAC_PI_2,
                CAP_STEPS,
            );
            cap.extend(arc_points(
                a[0],
                a[1],
                radius,
                radius,
                angle + FRAC_PI_2,
                angle + FRAC_PI_2 + PI,
                CAP_STEPS,
            ));
            cap
        })
        .collect()
}

pub(crate) fn part_bounds(part: &PartTransform) -> Option<Rect> {
    let (mut low, mut high) = ([f32::MAX; 2], [f32::MIN; 2]);
    let spread = (part.scale_x * part.scale_y).abs().sqrt();
    for shape in &part.shapes {
        let (points, _, style) = outline(shape);
        let pad = match style.stroke {
            Some(color) if color.a > 0.0 => style.stroke_width * spread / 2.0,
            _ => 0.0,
        };
        let visible = |c: Option<Color>| c.is_some_and(|c| c.a > 0.0);
        if !visible(style.fill) && !visible(style.stroke) {
            continue;
        }
        for point in points {
            let [x, y] = part.apply(point);
            low = [low[0].min(x - pad), low[1].min(y - pad)];
            high = [high[0].max(x + pad), high[1].max(y + pad)];
        }
    }
    (low[0] <= high[0]).then(|| Rect::new(low[0], low[1], high[0] - low[0], high[1] - low[1]))
}

pub(crate) fn union_bounds(bounds: impl Iterator<Item = Rect>) -> Rect {
    bounds
        .reduce(|a, b| {
            let (x, y) = (a.x.min(b.x), a.y.min(b.y));
            Rect::new(
                x,
                y,
                a.right().max(b.right()) - x,
                a.bottom().max(b.bottom()) - y,
            )
        })
        .unwrap_or_default()
}

#[derive(Clone, Copy)]
struct Edge {
    a: [f32; 2],
    b: [f32; 2],
}

impl Edge {
    fn top(&self) -> f32 {
        self.a[1].min(self.b[1])
    }
    fn bottom(&self) -> f32 {
        self.a[1].max(self.b[1])
    }
}

struct Canvas {
    width: usize,
    height: usize,
    pixels: Vec<[f32; 4]>,
    row: Vec<f32>,
    crossings: Vec<(f32, i32)>,
    edges: Vec<Edge>,
    active: Vec<Edge>,
}

impl Canvas {
    fn fill(&mut self, contours: &[Contour], color: Color) {
        if color.a <= 0.0 {
            return;
        }
        self.edges.clear();
        self.active.clear();
        let mut bottom = 0.0_f32;
        for contour in contours {
            let Some(mut a) = contour.last().copied() else {
                continue;
            };
            for &b in contour {
                if a[1] != b[1] {
                    let edge = Edge { a, b };
                    bottom = bottom.max(edge.bottom());
                    self.edges.push(edge);
                }
                a = b;
            }
        }
        self.edges
            .sort_unstable_by(|a, b| a.top().total_cmp(&b.top()));
        let mut pending = self.edges.iter().peekable();
        let Some(start) = pending.peek() else { return };
        let first = start.top().floor().max(0.0) as usize;
        let last = (bottom.ceil() as usize).min(self.height);
        for y in first..last {
            self.row.fill(0.0);
            let (mut left, mut right) = (self.width, 0);
            for sub in 0..SUBROWS {
                let line = y as f32 + (sub as f32 + 0.5) / SUBROWS as f32;
                self.crossings.clear();
                while let Some(edge) = pending.next_if(|edge| edge.top() <= line) {
                    self.active.push(*edge);
                }
                self.active.retain(|edge| edge.bottom() > line);
                for &Edge { a, b } in &self.active {
                    let x = a[0] + (line - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
                    self.crossings.push((x, if b[1] > a[1] { 1 } else { -1 }));
                }
                self.crossings.sort_by(|a, b| a.0.total_cmp(&b.0));
                let mut winding = 0;
                let mut start = 0.0;
                for &(x, direction) in &self.crossings {
                    if winding == 0 {
                        start = x;
                    }
                    winding += direction;
                    if winding != 0 {
                        continue;
                    }
                    let from = start.max(0.0);
                    let to = x.min(self.width as f32);
                    if to <= from {
                        continue;
                    }
                    let (begin, end) = (from as usize, (to.ceil() as usize).min(self.width));
                    left = left.min(begin);
                    right = right.max(end);
                    for (i, cell) in self.row[begin..end].iter_mut().enumerate() {
                        let pixel = (begin + i) as f32;
                        let covered = to.min(pixel + 1.0) - from.max(pixel);
                        *cell += covered.max(0.0) / SUBROWS as f32;
                    }
                }
            }
            for x in left..right {
                let alpha = color.a * self.row[x].min(1.0);
                if alpha <= 0.0 {
                    continue;
                }
                let target = &mut self.pixels[y * self.width + x];
                let source = [color.r, color.g, color.b].map(|c| f32::from(c) * alpha);
                for (channel, value) in source.into_iter().enumerate() {
                    target[channel] = value + target[channel] * (1.0 - alpha);
                }
                target[3] = alpha + target[3] * (1.0 - alpha);
            }
        }
    }
}

pub fn raster_side_px(requested: u32, cap_440px: bool) -> u32 {
    if cap_440px {
        requested.min(MAX_LIVE_RASTER_PX)
    } else {
        requested
    }
}

pub fn rasterize_frame(frame: &PetVisualFrame, width: u32, height: u32) -> RgbaBuffer {
    rasterize_frame_at(frame, width, height, [0.0; 2])
}

/// Apply the fractional pixel displacement before coverage sampling so
/// that a slow step does not have to wait for the window to move a pixel.
pub fn rasterize_frame_at(
    frame: &PetVisualFrame,
    width: u32,
    height: u32,
    offset: [f32; 2],
) -> RgbaBuffer {
    let width = width.min(MAX_RASTER_PX);
    let height = height.min(MAX_RASTER_PX);
    let scale = (width.min(height) as f32 / frame.size_px).max(0.0);
    let mut canvas = Canvas {
        width: width as usize,
        height: height as usize,
        pixels: vec![[0.0; 4]; width as usize * height as usize],
        row: vec![0.0; width as usize],
        crossings: Vec::new(),
        edges: Vec::new(),
        active: Vec::new(),
    };
    for part in &frame.parts {
        let spread = (part.scale_x * part.scale_y).abs().sqrt();
        for shape in &part.shapes {
            let (points, closed, style) = outline(shape);
            let path: Contour = points
                .into_iter()
                .map(|p| {
                    let [x, y] = part.apply(p);
                    [x * scale + offset[0], y * scale + offset[1]]
                })
                .collect();
            if let Some(color) = style.fill {
                canvas.fill(std::slice::from_ref(&path), color.fade(part.alpha));
            }
            if let Some(color) = style.stroke {
                let line = style.stroke_width * spread * scale;
                canvas.fill(
                    &stroke_contours(&path, closed, line),
                    color.fade(part.alpha),
                );
            }
        }
    }
    let data = canvas
        .pixels
        .iter()
        .flat_map(|&[r, g, b, a]| {
            let straight = |c: f32| {
                if a > 0.0 {
                    (c / a).round().clamp(0.0, 255.0) as u8
                } else {
                    0
                }
            };
            [
                straight(r),
                straight(g),
                straight(b),
                (a * 255.0).round() as u8,
            ]
        })
        .collect();
    RgbaBuffer {
        width,
        height,
        data,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderStrategy {
    SpriteCache,
    ArticulatedParts,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CachePlan {
    pub strategy: RenderStrategy,
    pub sprite_bytes: usize,
    pub bytes: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct FrameBudgetTracker {
    pub cap_bytes: usize,
}

impl Default for FrameBudgetTracker {
    fn default() -> Self {
        Self {
            cap_bytes: CACHE_CAP_BYTES,
        }
    }
}

fn image_bytes(width: f32, height: f32, scale: f32) -> usize {
    (width * scale).ceil() as usize * (height * scale).ceil() as usize * 4
}

impl FrameBudgetTracker {
    pub fn plan(
        &self,
        current: &[PetVisualFrame],
        next: &[PetVisualFrame],
        scale_factor: f32,
        symmetric: bool,
    ) -> CachePlan {
        let facings = if symmetric { 1 } else { 2 };
        let (mut sprite_bytes, mut untrimmed, mut parts_bytes) = (0, 0, 0);
        for frames in [current, next] {
            let Some(first) = frames.first() else {
                continue;
            };
            let cell = union_bounds(frames.iter().map(|f| f.bounding_box));
            sprite_bytes +=
                image_bytes(cell.width, cell.height, scale_factor) * frames.len() * facings;
            untrimmed +=
                image_bytes(first.size_px, first.size_px, scale_factor) * frames.len() * facings;
            parts_bytes += first
                .parts
                .iter()
                .filter_map(part_bounds)
                .map(|b| image_bytes(b.width, b.height, scale_factor) * facings)
                .sum::<usize>();
        }
        let (strategy, bytes) = if untrimmed <= self.cap_bytes {
            (RenderStrategy::SpriteCache, sprite_bytes)
        } else {
            (RenderStrategy::ArticulatedParts, parts_bytes)
        };
        CachePlan {
            strategy,
            sprite_bytes,
            bytes,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_edges_handle_clipping_winding_and_subrow_boundaries() {
        let mut canvas = Canvas {
            width: 4,
            height: 4,
            pixels: vec![[0.0; 4]; 16],
            row: vec![0.0; 4],
            crossings: Vec::new(),
            edges: Vec::new(),
            active: Vec::new(),
        };
        let color = Color {
            r: 10,
            g: 20,
            b: 30,
            a: 1.0,
        };
        let outer = vec![[-1.0, -5.0], [5.0, -5.0], [5.0, 3.125], [-1.0, 3.125]];
        let hole = vec![[1.0, 1.125], [1.0, 2.125], [3.0, 2.125], [3.0, 1.125]];
        canvas.fill(&[outer, hole, vec![], vec![[2.0, 2.0]]], color);
        let alphas = |c: &Canvas| c.pixels.iter().map(|pixel| pixel[3]).collect::<Vec<_>>();
        assert_eq!(
            alphas(&canvas),
            [1., 1., 1., 1., 1., 0., 0., 1., 1., 1., 1., 1., 0., 0., 0., 0.,]
        );
        canvas.fill(
            &[vec![[1.5, 1.0], [3.0, 1.0], [3.0, 2.0], [1.5, 2.0]]],
            color,
        );
        assert_eq!(&alphas(&canvas)[4..8], &[1., 0.5, 1., 1.]);
        assert_eq!(&alphas(&canvas)[12..], &[0.; 4]);
    }
}
