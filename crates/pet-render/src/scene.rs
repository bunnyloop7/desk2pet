use pet_core::{ActionKind, Facing, Rect};
use serde::Serialize;

use crate::palette::Color;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub enum PartKind {
    Shadow,
    BackHand,
    TailBase,
    TailMid,
    TailTip,
    BackLegFar,
    FrontLegFar,
    Torso,
    BackLegNear,
    FrontLegNear,
    Head,
    EarLeft,
    EarRight,
    FaceOverlay,
    FrontHand,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Style {
    pub fill: Option<Color>,
    pub stroke: Option<Color>,
    pub stroke_width: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ShapePrimitive {
    Capsule {
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        radius: f32,
        #[serde(flatten)]
        style: Style,
    },
    Ellipse {
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        rotation: f32,
        #[serde(flatten)]
        style: Style,
    },
    Polygon {
        points: Vec<[f32; 2]>,
        #[serde(flatten)]
        style: Style,
    },
    Polyline {
        points: Vec<[f32; 2]>,
        #[serde(flatten)]
        style: Style,
    },
    Arc {
        cx: f32,
        cy: f32,
        radius: f32,
        start: f32,
        end: f32,
        #[serde(flatten)]
        style: Style,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PartTransform {
    pub kind: PartKind,
    pub x: f32,
    pub y: f32,
    pub rotation_rad: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub z_index: i32,
    pub alpha: f32,
    pub shapes: Vec<ShapePrimitive>,
}

impl PartTransform {
    pub fn apply(&self, point: [f32; 2]) -> [f32; 2] {
        let (sin, cos) = self.rotation_rad.sin_cos();
        let (x, y) = (point[0] * self.scale_x, point[1] * self.scale_y);
        [self.x + cos * x - sin * y, self.y + sin * x + cos * y]
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PetVisualFrame {
    pub size_px: f32,
    pub facing: Facing,
    pub action: ActionKind,
    pub parts: Vec<PartTransform>,
    pub foot_contact_x: Option<f32>,
    pub bounding_box: Rect,
}
