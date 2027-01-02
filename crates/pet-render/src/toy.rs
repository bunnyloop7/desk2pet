use std::f32::consts::TAU;

use pet_core::{ActionKind, Facing, Rect, ToyState};

use crate::palette::Color;
use crate::raster::{rasterize_frame, RgbaBuffer};
use crate::scene::{PartKind, PartTransform, PetVisualFrame, ShapePrimitive, Style};

pub fn build_toy_frame(toy: &ToyState) -> PetVisualFrame {
    let side = (toy.radius * 2.0 + 8.0).max(24.0);
    let cx = side * 0.5;
    let cy = side * 0.5;
    let r = toy.radius;

    let base = Color::rgb(0xe8685c);
    let highlight = Color::rgb(0xf69a8b);
    let stripe = Color::rgb(0xbf443c);
    let outline = Color::rgb(0x4b2427);
    let shadow = Color::rgb(0x1f181b).fade(0.22);

    let mut shapes = Vec::new();
    shapes.push(ShapePrimitive::Ellipse {
        cx: 0.0,
        cy: r * 0.85,
        rx: r * 0.78,
        ry: r * 0.22,
        rotation: 0.0,
        style: Style {
            fill: Some(shadow),
            stroke: None,
            stroke_width: 0.0,
        },
    });
    shapes.push(ShapePrimitive::Ellipse {
        cx: 0.0,
        cy: 0.0,
        rx: r,
        ry: r,
        rotation: 0.0,
        style: Style {
            fill: Some(base),
            stroke: Some(outline),
            stroke_width: (r * 0.14).clamp(1.5, 3.0),
        },
    });
    for i in 0..3 {
        let angle = toy.rotation + i as f32 * (TAU / 3.0);
        let (s, c) = angle.sin_cos();
        let x1 = -r * 0.65 * c - r * 0.28 * s;
        let y1 = -r * 0.65 * s + r * 0.28 * c;
        let x2 = r * 0.65 * c - r * 0.12 * s;
        let y2 = r * 0.65 * s + r * 0.12 * c;
        shapes.push(ShapePrimitive::Polyline {
            points: vec![[x1, y1], [0.0, -r * 0.18 * c], [x2, y2]],
            style: Style {
                fill: None,
                stroke: Some(stripe),
                stroke_width: (r * 0.11).clamp(1.2, 2.4),
            },
        });
    }
    shapes.push(ShapePrimitive::Ellipse {
        cx: -r * 0.30,
        cy: -r * 0.32,
        rx: r * 0.24,
        ry: r * 0.15,
        rotation: -0.5,
        style: Style {
            fill: Some(highlight.fade(0.75)),
            stroke: None,
            stroke_width: 0.0,
        },
    });

    PetVisualFrame {
        size_px: side,
        facing: Facing::Right,
        action: ActionKind::Stand,
        foot_contact_x: None,
        bounding_box: Rect::new(0.0, 0.0, side, side),
        parts: vec![PartTransform {
            kind: PartKind::Torso,
            x: cx,
            y: cy,
            rotation_rad: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            z_index: 0,
            alpha: 1.0,
            shapes,
        }],
    }
}

pub fn rasterize_toy(toy: &ToyState, side: u32) -> RgbaBuffer {
    let frame = build_toy_frame(toy);
    rasterize_frame(&frame, side, side)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pet_core::Point;

    #[test]
    fn toy_raster_has_visible_pixels() {
        let toy = ToyState {
            position: Point::new(200.0, 200.0),
            velocity: Point::new(50.0, 0.0),
            radius: 18.0,
            rotation: 0.4,
            expires_at_ms: 10_000,
            caught: false,
        };
        let buf = rasterize_toy(&toy, 48);
        assert_eq!(buf.width, 48);
        assert_eq!(buf.height, 48);
        let opaque = buf
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[3] > 200)
            .count();
        assert!(opaque > 200);
    }
}
