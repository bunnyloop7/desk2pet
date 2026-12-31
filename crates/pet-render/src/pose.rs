use std::f32::consts::{FRAC_PI_2, PI, TAU};

use pet_core::{ActionKind, Facing, PetConfig, StepOutput};

use crate::palette::{CatAppearance, Color};
use crate::raster::{part_bounds, union_bounds};
use crate::scene::{PartKind, PartTransform, PetVisualFrame, ShapePrimitive, Style};

const GROUND: f32 = 0.93;
const DEFAULT_STRETCH: f32 = 1.35;
const MAX_STRETCH: f32 = 1.6;
const SWING_GAIN: f32 = 0.25;
const TAIL_MARGIN: f32 = 0.008;

macro_rules! rig {
    (linear { $($linear:ident),+ } angular { $($angular:ident),+ }) => {
        #[derive(Clone, Copy, Default)]
        struct Rig {
            $($linear: f32,)+
            $($angular: f32,)+
        }

        impl Rig {
            fn blend(&self, to: &Rig, weight: f32) -> Rig {
                Rig {
                    $($linear: self.$linear + (to.$linear - self.$linear) * weight,)+
                    $($angular: self.$angular
                        + ((to.$angular - self.$angular + PI).rem_euclid(TAU) - PI) * weight,)+
                }
            }
        }
    };
}

rig! {
    linear {
        torso_x, torso_y, torso_sx, torso_sy, arch, torso_alpha,
        head_x, head_y, head_scale, yaw, ear_flat,
        front_near_hx, front_near_hy, front_near_px, front_near_py,
        front_far_hx, front_far_hy, front_far_px, front_far_py,
        back_near_hx, back_near_hy, back_near_px, back_near_py,
        back_far_hx, back_far_hy, back_far_px, back_far_py,
        front_alpha, tail_x, tail_y, puff, curl,
        eye_open, happy, wide, dizzy, gape, fore_pad, hind_pad, hind_alpha,
        hand_alpha, hand_x, hand_y,
        shadow_alpha, shadow_x, shadow_w,
        swing, pivot_x, pivot_y
    }
    angular {
        torso_rot, head_rot, ear_left, ear_right, tail_0, tail_1, tail_2
    }
}

impl Rig {
    fn torso(&mut self, x: f32, y: f32, rot: f32, sx: f32, sy: f32) {
        (self.torso_x, self.torso_y, self.torso_rot) = (x, y, rot);
        (self.torso_sx, self.torso_sy) = (sx, sy);
    }

    fn head(&mut self, x: f32, y: f32, rot: f32) {
        (self.head_x, self.head_y, self.head_rot) = (x, y, rot);
    }

    fn front_near(&mut self, hx: f32, hy: f32, px: f32, py: f32) {
        (self.front_near_hx, self.front_near_hy) = (hx, hy);
        (self.front_near_px, self.front_near_py) = (px, py);
    }

    fn front_far(&mut self, hx: f32, hy: f32, px: f32, py: f32) {
        (self.front_far_hx, self.front_far_hy) = (hx, hy);
        (self.front_far_px, self.front_far_py) = (px, py);
    }

    fn back_near(&mut self, hx: f32, hy: f32, px: f32, py: f32) {
        (self.back_near_hx, self.back_near_hy) = (hx, hy);
        (self.back_near_px, self.back_near_py) = (px, py);
    }

    fn back_far(&mut self, hx: f32, hy: f32, px: f32, py: f32) {
        (self.back_far_hx, self.back_far_hy) = (hx, hy);
        (self.back_far_px, self.back_far_py) = (px, py);
    }

    fn tail(&mut self, x: f32, y: f32, a0: f32, a1: f32, a2: f32) {
        (self.tail_x, self.tail_y) = (x, y);
        (self.tail_0, self.tail_1, self.tail_2) = (a0, a1, a2);
    }

    fn hands(&mut self, x: f32, y: f32) {
        (self.hand_alpha, self.hand_x, self.hand_y) = (1.0, x, y);
    }

    fn airborne(&mut self, pivot_x: f32, pivot_y: f32) {
        self.shadow_alpha = 0.0;
        (self.pivot_x, self.pivot_y) = (pivot_x, pivot_y);
    }
}

fn standing() -> Rig {
    let mut r = Rig {
        torso_alpha: 1.0,
        front_alpha: 1.0,
        hind_alpha: 1.0,
        head_scale: 1.0,
        yaw: 0.35,
        eye_open: 1.0,
        shadow_alpha: 1.0,
        shadow_x: 0.48,
        shadow_w: 0.34,
        pivot_x: 0.5,
        pivot_y: 0.5,
        hand_x: 0.5,
        hand_y: 0.6,
        ..Rig::default()
    };
    r.torso(0.433, 0.709, FRAC_PI_2, 1.086, 1.4);
    r.head(0.625, 0.546, -0.03);
    r.head_scale = 1.025;
    r.front_near(0.595, 0.783, 0.638, GROUND);
    r.front_far(0.525, 0.76, 0.52, 0.922);
    r.back_near(0.304, 0.803, 0.289, GROUND);
    r.back_far(0.388, 0.76, 0.412, 0.922);
    r.tail(0.252, 0.690, -2.83, -1.98, -1.26);
    r
}

fn sitting() -> Rig {
    let mut r = standing();
    r.torso(0.477, 0.764, 0.05, 1.127, 1.04);
    r.head(0.515, 0.515, -0.025);
    r.head_scale = 1.098;
    r.front_near(0.523, 0.795, 0.515, GROUND);
    r.front_far(0.625, 0.78, 0.660, 0.93);
    r.back_near(0.365, 0.851, 0.374, 0.920);
    r.back_far(0.412, 0.850, 0.446, 0.91);
    r.tail(0.389, 0.861, 2.75, -2.90, -1.17);
    r.yaw = 0.15;
    r
}

fn scruff() -> Rig {
    let mut r = standing();
    r.airborne(0.5, 0.22);
    r.torso(0.48, 0.57, 0.12, 0.92, 1.12);
    r.head(0.55, 0.383, 0.18);
    r.front_near(0.57, 0.51, 0.66, 0.69);
    r.front_far(0.45, 0.51, 0.52, 0.70);
    r.back_near(0.54, 0.72, 0.68, 0.79);
    r.back_far(0.44, 0.73, 0.55, 0.83);
    r.tail(0.37, 0.73, 1.9, 0.8, -0.3);
    r.eye_open = 0.55;
    r.yaw = 0.0;
    r
}

struct Stride {
    length: f32,
    lift: f32,
    front: f32,
    back: f32,
}

impl Stride {
    fn paw(&self, anchor: f32, phase: f32, ground: f32) -> (f32, f32) {
        let q = phase.rem_euclid(1.0);
        if q < 0.5 {
            (anchor + self.length * (0.25 - q), ground)
        } else {
            let swing = q - 0.5;
            (
                anchor + self.length * (swing - 0.25),
                ground - self.lift * (TAU * swing).sin().max(0.0),
            )
        }
    }

    fn apply(&self, r: &mut Rig, phase: f32) {
        (r.front_near_px, r.front_near_py) = self.paw(self.front, phase, GROUND);
        (r.front_far_px, r.front_far_py) = self.paw(self.front - 0.07, phase + 0.5, 0.92);
        (r.back_near_px, r.back_near_py) = self.paw(self.back, phase + 0.5, GROUND);
        (r.back_far_px, r.back_far_py) = self.paw(self.back + 0.08, phase, 0.92);
    }
}

struct Posing<'a> {
    step: &'a StepOutput,
    look: &'a CatAppearance,
    stride: f32,
}

impl Posing<'_> {
    fn pose(&self, action: ActionKind, phase: f32) -> Rig {
        use ActionKind::*;
        let phase = if phase.is_finite() {
            phase.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let wave = (TAU * phase).sin();
        let bump = (PI * phase).sin().max(0.0);
        let shape = self.look.stride;
        let gait = Stride {
            length: self.stride,
            lift: shape.walk_lift,
            front: shape.front_anchor,
            back: shape.back_anchor,
        };
        let mut r = standing();
        match action {
            Walk => {
                let bob = 0.008 * (2.0 * TAU * phase).cos();
                r.torso_y += bob;
                r.head_y += bob;
                r.head_rot += 0.025 * wave;
                r.tail_1 += 0.10 * wave;
                r.ear_right += 0.04 * wave;
                r.tail_2 += 0.25 * wave;
                gait.apply(&mut r, phase);
            }
            Run => {
                r.torso(0.45, 0.716, FRAC_PI_2, 0.93, 1.42);
                let bounce = (2.0 * TAU * phase).cos();
                r.head(0.641, 0.565 + 0.015 * bounce, 0.075 + 0.035 * wave);
                r.torso_y += 0.010 * bounce;
                r.ear_left -= 0.10 * wave;
                r.tail(0.30, 0.64, -2.3, -2.6, -2.1 + 0.2 * wave);
                r.ear_flat = 0.3;
                Stride {
                    lift: shape.run_lift,
                    front: shape.front_anchor + shape.run_reach,
                    back: shape.back_anchor - shape.run_reach,
                    ..gait
                }
                .apply(&mut r, phase);
            }
            Stalk => {
                let wiggle = (4.0 * TAU * phase).sin();
                r.torso(0.45, 0.76, FRAC_PI_2 + 0.03 * wiggle, 0.8, 1.35);
                r.head(0.642, 0.67, 0.05);
                r.front_near(0.62, 0.80, 0.0, 0.0);
                r.front_far(0.56, 0.80, 0.0, 0.0);
                r.back_near(0.30, 0.76 + 0.02 * wiggle, 0.0, 0.0);
                r.back_far(0.37, 0.76 - 0.02 * wiggle, 0.0, 0.0);
                r.tail(0.28, 0.74, -2.9, -2.7 + 0.3 * wiggle, -2.1);
                (r.wide, r.ear_flat) = (0.8, 0.15);
                gait.apply(&mut r, phase);
            }
            Jump => {
                let y = -0.07 * bump;
                r.airborne(0.5, 0.6);
                r.torso(0.46, 0.64 + y, FRAC_PI_2 - 0.3 + 0.5 * phase, 0.95, 1.25);
                r.head(0.642, 0.41 + y + 0.08 * phase, -0.15 + 0.3 * phase);
                r.front_near(0.62, 0.68 + y, 0.76, 0.75 + y + 0.1 * phase);
                r.front_far(0.56, 0.69 + y, 0.68, 0.78 + y);
                r.back_near(0.32, 0.72 + y, 0.29, 0.87 + y);
                r.back_far(0.38, 0.72 + y, 0.39, 0.86 + y);
                r.tail(0.30, 0.66 + y, -2.7, -2.4, -1.9);
            }
            Land => {
                let squash = 1.0 - phase;
                r.torso(
                    0.45,
                    0.70 + 0.07 * squash,
                    FRAC_PI_2,
                    0.95 - 0.25 * squash,
                    1.3 + 0.12 * squash,
                );
                r.head(0.642, 0.48 + 0.14 * squash, 0.0);
                r.front_near_px += 0.06 * squash;
                r.back_near_px -= 0.06 * squash;
                r.tail(0.27, 0.68, -2.7, -2.3, -1.6 - 0.5 * squash);
                r.eye_open = 0.3 + 0.7 * phase;
                r.shadow_w = 0.36 + 0.06 * squash;
            }
            Climb => {
                let reach = (TAU * phase).cos() * 0.07;
                r.airborne(0.66, 0.4);
                r.torso(0.63, 0.60, 0.06, 0.92, 1.25);
                r.head(0.536, 0.368, -0.18);
                r.front_near(0.706, 0.511, 0.883, 0.418 + reach);
                r.front_far(0.66, 0.47, 0.857, 0.265 - reach);
                r.back_near(0.68, 0.74, 0.87, 0.80 - reach);
                r.back_far(0.64, 0.76, 0.83, 0.843 + reach);
                r.tail(0.55, 0.77, 2.6, 2.2 + 0.2 * wave, 2.9);
                r.yaw = 0.6;
            }
            Splat => {
                r.torso(0.46, 0.804, FRAC_PI_2, 0.646, 1.52);
                r.head(0.637, 0.741, 0.077);
                r.front_near(0.65, 0.86, 0.90, 0.916);
                r.front_far(0.60, 0.83, 0.82, 0.76);
                r.back_near(0.28, 0.86, 0.09, 0.916);
                r.back_far(0.34, 0.83, 0.14, 0.76);
                r.tail(0.34, 0.84, -2.9, -2.6, -2.2);
                (r.dizzy, r.ear_flat, r.yaw) = (1.0, 0.7, 0.0);
                (r.shadow_x, r.shadow_w) = (0.5, 0.46);
            }
            Sit => {
                r = sitting();
                r.tail_2 += 0.15 * wave;
                r.head_y += 0.006 * wave;
            }
            DangleLegs => {
                r = sitting();
                r.airborne(0.45, 0.72);
                r.torso(0.468, 0.615, 0.2, 1.025, 1.1);
                r.head(0.53, 0.387, 0.02);
                let swing = 0.07 * (2.0 * TAU * phase).sin();
                r.front_near(0.56, 0.54, 0.66, 0.70);
                r.front_far(0.50, 0.54, 0.57, 0.70);
                r.back_near(0.52, 0.71, 0.68 + swing, 0.92);
                r.back_far(0.44, 0.71, 0.55 - swing, 0.91);
                r.tail(0.30, 0.72, 2.3, 1.8, 1.5 + 0.25 * wave);
            }
            Hang => {
                let sway = 0.04 * wave;
                r.airborne(0.5, 0.12);
                r.torso(0.5 + sway, 0.63, -sway, 0.82, 1.3);
                r.head(0.5 + sway * 0.4, 0.403, 0.0);
                r.front_near(0.62 + sway * 0.4, 0.48, 0.76, 0.12);
                r.front_far(0.38 + sway * 0.4, 0.48, 0.24, 0.12);
                r.back_near(0.57 + sway, 0.80, 0.60 + sway * 2.0, 0.921);
                r.back_far(0.43 + sway, 0.80, 0.40 + sway * 2.0, 0.921);
                r.tail(0.40 + sway, 0.78, 2.7, 2.3, 2.9 - sway * 4.0);
                (r.yaw, r.wide) = (0.0, 0.3);
            }
            Peek => {
                r.airborne(0.2, 0.8);
                r.torso_alpha = 0.0;
                r.torso(0.32, 0.765, 0.4, 0.68, 0.66);
                r.head(0.357, 0.740 - 0.025 * bump, 0.127);
                r.front_near(0.511, 0.855, 0.504, 0.916);
                r.front_far(0.148, 0.850, 0.158, 0.913);
                r.back_near(0.2, 0.812, 0.2, 0.866);
                r.back_far(0.2, 0.812, 0.2, 0.866);
                r.tail(0.33, 0.83, -2.6, -2.0, -1.4);
                r.yaw = 0.45;
            }
            Stand => {
                let breath = 0.006 * wave;
                r.torso_sx += breath * 2.0;
                r.head_y -= breath;
                r.tail_2 += 0.2 * wave;
            }
            Loaf => {
                r.torso(0.475, 0.758, FRAC_PI_2, 1.005 + 0.012 * wave, 1.54);
                r.hind_alpha = 0.0;
                r.front_alpha = 0.0;
                r.head(0.600, 0.688, 0.0);
                r.front_near(0.62, 0.86, 0.70, GROUND);
                r.front_far(0.56, 0.86, 0.62, 0.92);
                r.back_near(0.30, 0.86, 0.34, GROUND);
                r.back_far(0.36, 0.86, 0.40, 0.92);
                r.tail(0.31, 0.847, 2.9, -2.85, -1.51);
                r.eye_open = 0.40;
                r.shadow_w = 0.35;
            }
            Sleep => {
                let breath = 0.035 * wave;
                r.torso(0.413, 0.705, FRAC_PI_2, 1.174 + breath, 1.39);
                r.hind_alpha = 0.0;
                r.front_alpha = 0.0;
                r.head(0.603, 0.715 - breath * 0.2, 0.19);
                r.front_near(0.58, 0.86, 0.66, GROUND);
                r.front_far(0.52, 0.86, 0.58, 0.91);
                r.back_near(0.36, 0.86, 0.46, GROUND);
                r.back_far(0.40, 0.85, 0.50, 0.91);
                r.tail(0.177, 0.774, 1.274, 0.434, -0.09);
                r.curl = 1.0;
                (r.eye_open, r.happy, r.yaw) = (0.0, -1.0, 0.1);
                r.shadow_w = 0.355;
            }
            Stretch => {
                let mut bow = standing();
                bow.torso(0.43, 0.68, FRAC_PI_2 + 0.45, 0.82, 1.4);
                bow.head(0.642, 0.70, -0.12);
                bow.front_near(0.62, 0.78, 0.91, 0.919);
                bow.front_far(0.56, 0.78, 0.84, 0.90);
                bow.back_near(0.28, 0.66, 0.30, GROUND);
                bow.back_far(0.35, 0.66, 0.39, 0.92);
                bow.tail(0.22, 0.54, -2.0, -1.6, -1.1);
                (bow.eye_open, bow.happy) = (0.0, 1.0);
                r = r.blend(&bow, smoothstep(bump));
            }
            LookAt => {
                r = sitting();
                r.head_rot = -0.255;
                r.head_x += 0.038;
                r.head_y -= 0.021;
                r.ear_right += 0.13;
                (r.yaw, r.wide) = (0.7, 0.4);
                r.tail_2 += 0.3 * wave;
            }
            PawTap => {
                r = sitting();
                r.front_near_px += (0.89 - r.front_near_px) * bump;
                r.front_near_py += (0.60 - r.front_near_py) * bump;
                r.head_rot = 0.12 * bump;
                (r.yaw, r.wide) = (0.6, 0.5);
            }
            Startle => {
                r.torso(0.424, 0.628, FRAC_PI_2, 1.12, 1.216);
                r.head(0.632, 0.477, -0.08);
                r.front_near(0.61, 0.68, 0.68, GROUND);
                r.front_far(0.55, 0.68, 0.57, 0.92);
                r.back_near(0.32, 0.68, 0.30, GROUND);
                r.back_far(0.38, 0.68, 0.42, 0.92);
                r.tail(0.25, 0.58, -2.0, -1.65, -1.45);
                (r.arch, r.puff, r.wide, r.ear_flat) = (1.0, 1.0, 1.0, 0.45);
                r.yaw = 0.0;
            }
            GrabStart => {
                r.airborne(0.5, 0.35);
                r.torso(0.49, 0.62, 0.1, 1.05, 1.0);
                r.head(0.54, 0.401, 0.0);
                r.front_near(0.58, 0.58, 0.64, 0.67);
                r.front_far(0.45, 0.58, 0.47, 0.68);
                r.back_near(0.57, 0.73, 0.66, 0.80);
                r.back_far(0.42, 0.73, 0.45, 0.83);
                r.tail(0.37, 0.72, 2.68, 2.37, 1.20);
                (r.wide, r.puff, r.yaw) = (1.0, 0.4, 0.0);
            }
            HoldScruff => {
                r = scruff();
                r.back_near_px += 0.01 * wave;
                r.tail_2 += 0.1 * wave;
            }
            HoldArmpits => self.armpits(&mut r),
            HoldBelly => {
                r.airborne(0.5, 0.66);
                r.hands(0.442, 0.710);
                r.torso(0.457, 0.601, FRAC_PI_2, 0.90, 1.51);
                r.head(0.642, 0.553, 0.26);
                r.head_scale = 0.935;
                r.front_near(0.68, 0.64, 0.75, 0.92);
                r.front_far(0.61, 0.64, 0.62, 0.89);
                r.back_near(0.30, 0.64, 0.23, 0.92);
                r.back_far(0.37, 0.64, 0.37, 0.89);
                r.tail(0.25, 0.57, 2.7, 2.1, 1.7 + 0.15 * wave);
                r.yaw = 0.2;
            }
            HoldBottom => {
                r.airborne(0.5, 0.82);
                r.hands(0.50, 0.806);
                r.torso(0.47, 0.654, 0.12, 1.10, 1.04);
                r.head(0.52, 0.412, -0.08);
                r.front_near(0.58, 0.57, 0.73, 0.66);
                r.front_far(0.48, 0.59, 0.62, 0.69);
                r.back_near(0.52, 0.76, 0.68, 0.79);
                r.back_far(0.40, 0.76, 0.52, 0.81);
                r.tail(0.33, 0.74, 2.66, 2.72, 1.63 + 0.2 * wave);
                (r.eye_open, r.happy, r.yaw) = (0.0, 1.0, 0.1);
                r.head_y += 0.004 * (8.0 * TAU * phase).sin();
            }
            Squirm => {
                r = scruff();
                let fast = (6.0 * TAU * phase).sin();
                let other = (6.0 * TAU * phase).cos();
                r.torso_rot += 0.22 * fast;
                r.head_rot -= 0.15 * other;
                r.front_near_px += 0.09 * fast;
                r.front_near_py -= 0.06 * other;
                r.front_far_px -= 0.09 * other;
                r.back_near_px += 0.09 * other;
                r.back_far_px -= 0.09 * fast;
                r.tail_1 += 0.7 * fast;
                (r.ear_flat, r.eye_open) = (1.0, 0.45);
            }
            Fly => {
                let twist = 1.0 - phase;
                r.airborne(0.5, 0.6);
                r.torso(0.47, 0.58, FRAC_PI_2 + 0.9 * twist, 0.9, 1.25);
                r.head(0.642, 0.43 + 0.1 * twist, -0.5 * twist);
                r.front_near(0.62, 0.62, 0.78, 0.85 - 0.1 * twist);
                r.front_far(0.55, 0.62, 0.66, 0.82 - 0.2 * twist);
                r.back_near(0.33, 0.62, 0.22, 0.85 - 0.25 * twist);
                r.back_far(0.40, 0.62, 0.36, 0.83 - 0.1 * twist);
                r.tail(
                    0.25,
                    0.55,
                    -2.6 + twist,
                    -2.0 + 1.5 * twist,
                    -1.4 + 2.0 * twist,
                );
                r.wide = 0.6;
            }
        }
        (r.fore_pad, r.hind_pad) = match action {
            GrabStart | HoldArmpits | HoldScruff | Squirm | Fly | Splat => (1.0, 1.0),
            Hang | DangleLegs | HoldBottom => (0.0, 1.0),
            PawTap => (bump, 0.0),
            _ => (0.0, 0.0),
        };
        r.gape = match action {
            Startle | GrabStart | HoldArmpits => 1.0,
            PawTap | Run | Fly => 0.72,
            _ => 0.0,
        };
        if let Some(hold) = self.step.hold.filter(|_| action.is_held()) {
            r.swing = finite(hold.swing_angle).clamp(-1.2, 1.2) * facing_sign(self.step.facing);
            let lag = finite(hold.limb_lag).clamp(-1.0, 1.0) * 0.04;
            let ahead = facing_sign(self.step.facing);
            r.back_near_px += lag * ahead;
            r.back_far_px += lag * ahead;
        }
        r
    }

    fn armpits(&self, r: &mut Rig) {
        let stretch = self.step.hold.map_or(DEFAULT_STRETCH, |h| {
            finite(h.stretch).clamp(1.0, MAX_STRETCH)
        });
        let half = self.look.body.torso_ry * stretch;
        let bottom = 0.31 + 2.0 * half;
        r.airborne(0.5, 0.42);
        r.hands(0.50, 0.536);
        r.torso(0.5, 0.31 + half, 0.0, stretch.sqrt().recip(), stretch);
        r.head(0.5, 0.338, 0.0);
        r.head_scale = 0.92;
        r.front_near(0.58, 0.45, 0.76, 0.54);
        r.front_far(0.42, 0.45, 0.24, 0.54);
        r.back_near(0.55, bottom - 0.07, 0.61, (bottom + 0.08).min(0.911));
        r.back_far(0.45, bottom - 0.07, 0.39, (bottom + 0.08).min(0.911));
        r.tail(0.42, bottom - 0.10, 2.6, 3.1, 3.8);
        (r.yaw, r.wide) = (0.0, 0.5);
    }
}

fn finite(value: f32) -> f32 {
    if value.is_finite() {
        value
    } else {
        0.0
    }
}

fn smoothstep(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

fn facing_sign(facing: Facing) -> f32 {
    match facing {
        Facing::Right => 1.0,
        Facing::Left => -1.0,
    }
}

fn rotate(x: f32, y: f32, angle: f32) -> (f32, f32) {
    let (sin, cos) = angle.sin_cos();
    (cos * x - sin * y, sin * x + cos * y)
}

struct Painter<'a> {
    look: &'a CatAppearance,
    size: f32,
    parts: Vec<PartTransform>,
}

impl Painter<'_> {
    fn style(&self, fill: Color) -> Style {
        Style {
            fill: Some(fill),
            stroke: Some(self.look.colors.outline),
            stroke_width: self.look.body.outline_width * self.size,
        }
    }

    fn flat(fill: Color) -> Style {
        Style {
            fill: Some(fill),
            stroke: None,
            stroke_width: 0.0,
        }
    }

    fn line(&self, color: Color, width: f32) -> Style {
        Style {
            fill: None,
            stroke: Some(color),
            stroke_width: width * self.size,
        }
    }

    fn ellipse(&self, cx: f32, cy: f32, rx: f32, ry: f32, style: Style) -> ShapePrimitive {
        ShapePrimitive::Ellipse {
            cx: cx * self.size,
            cy: cy * self.size,
            rx: rx * self.size,
            ry: ry * self.size,
            rotation: 0.0,
            style,
        }
    }

    fn capsule(&self, to: (f32, f32), radius: f32, style: Style) -> ShapePrimitive {
        ShapePrimitive::Capsule {
            x1: 0.0,
            y1: 0.0,
            x2: to.0 * self.size,
            y2: to.1 * self.size,
            radius: radius * self.size,
            style,
        }
    }

    fn points(&self, points: &[(f32, f32)]) -> Vec<[f32; 2]> {
        points
            .iter()
            .map(|&(x, y)| [x * self.size, y * self.size])
            .collect()
    }

    fn path(&self, start: (f32, f32), curves: &[[f32; 4]]) -> Vec<[f32; 2]> {
        const CURVE_SAMPLES: usize = 6;
        let mut points = Vec::with_capacity(1 + CURVE_SAMPLES * curves.len());
        let (mut x, mut y) = start;
        points.push([x * self.size, y * self.size]);
        for &[cx, cy, end_x, end_y] in curves {
            for i in 1..=CURVE_SAMPLES {
                let t = i as f32 / CURVE_SAMPLES as f32;
                let u = 1.0 - t;
                let coord =
                    |a: f32, b: f32, c: f32| (u * u * a + 2.0 * u * t * b + t * t * c) * self.size;
                points.push([coord(x, cx, end_x), coord(y, cy, end_y)]);
            }
            (x, y) = (end_x, end_y);
        }
        points
    }

    fn curve(&self, start: (f32, f32), curves: &[[f32; 4]], style: Style) -> ShapePrimitive {
        ShapePrimitive::Polygon {
            points: self.path(start, curves),
            style,
        }
    }

    fn arc_line(&self, start: (f32, f32), curves: &[[f32; 4]], style: Style) -> ShapePrimitive {
        ShapePrimitive::Polyline {
            points: self.path(start, curves),
            style,
        }
    }

    fn polyline(&self, points: &[(f32, f32)], style: Style) -> ShapePrimitive {
        ShapePrimitive::Polyline {
            points: self.points(points),
            style,
        }
    }

    fn add(
        &mut self,
        kind: PartKind,
        at: (f32, f32),
        rotation: f32,
        scale: (f32, f32),
        alpha: f32,
        shapes: Vec<ShapePrimitive>,
    ) {
        self.parts.push(PartTransform {
            kind,
            x: at.0 * self.size,
            y: at.1 * self.size,
            rotation_rad: rotation,
            scale_x: scale.0,
            scale_y: scale.1,
            z_index: match kind {
                PartKind::TailMid => PartKind::FrontLegNear as i32,
                _ => kind as i32,
            },
            alpha: alpha.clamp(0.0, 1.0),
            shapes,
        });
    }

    fn leg(&mut self, kind: PartKind, hip: (f32, f32), paw: (f32, f32), alpha: f32, pads: f32) {
        let b = self.look.body;
        let c = self.look.colors;
        let far = matches!(kind, PartKind::BackLegFar | PartKind::FrontLegFar);
        let fill = if far {
            c.body.mix(c.accent, 0.22).mix(c.outline, 0.08)
        } else {
            c.body
        };
        let (dx, dy) = (paw.0 - hip.0, paw.1 - hip.1);
        let length = dx.hypot(dy);
        let angle = (-dx).atan2(dy);
        let (r, w) = (b.paw_radius, b.leg_radius);
        let start = (-w, 0.0);
        let contour = [
            [-w * 0.98, length * 0.49, -r, length - r * 0.25],
            [-r * 1.16, length + r * 0.84, -r * 0.043, length + r * 0.817],
            [r * 1.29, length + r * 0.871, r * 1.04, length - r * 0.17],
            [w * 0.82, length * 0.36, w, 0.0],
        ];
        let mut shapes = vec![
            self.curve(start, &contour, Self::flat(fill)),
            self.ellipse(
                0.0,
                length,
                r * 0.80,
                r * 0.70,
                Self::flat(fill.mix(c.accent, 0.090)),
            ),
            self.arc_line(start, &contour, self.line(c.outline, b.outline_width)),
        ];
        if far {
            shapes.push(self.arc_line(
                start,
                &[[0.0, -r * 1.4, w, 0.0]],
                self.line(c.outline, b.outline_width),
            ));
            shapes.push(self.curve(start, &[[0.0, -r * 1.21, w, 0.0]], Self::flat(fill)));
        }
        if pads > 0.0 {
            let toe = Self::flat(c.paw_pad.fade(pads));
            shapes.push(self.ellipse(0.0, length + r * 0.23, r * 0.43, r * 0.29, toe));
            for x in [-0.48f32, 0.0, 0.48] {
                shapes.push(self.ellipse(
                    x * r,
                    length - r * (0.35 - 0.32 * x.abs()),
                    r * 0.16,
                    r * 0.17,
                    toe,
                ));
            }
        }
        if pads < 1.0 && !far {
            let crease = self.line(c.outline.fade(0.61 * (1.0 - pads)), 0.007);
            shapes.push(self.polyline(
                &[(r * 0.24, length + r * 0.77), (r * 0.2, length + r * 0.55)],
                crease,
            ));
        }
        self.add(kind, hip, angle, (1.0, 1.0), alpha, shapes);
    }

    fn tail(&mut self, rig: &Rig) {
        let t = self.look.tail;
        let c = self.look.colors;
        let radius = t.radius * (1.0 + 0.43 * rig.puff);
        let w = self.look.body.outline_width;
        let margin = (radius + TAIL_MARGIN + w * 0.5).min(0.5);
        let inner = (radius - w * 0.5).max(0.0);
        let start = (rig.tail_x, rig.tail_y);
        let swing = -rig.swing * SWING_GAIN;
        let extend = |(x, y): (f32, f32), angle: f32| {
            let (dx, dy) = rotate(t.segment_length, 0.0, angle);
            let (sx, sy) = rotate(x + dx - rig.pivot_x, y + dy - rig.pivot_y, swing);
            let clip = |v: f32| v.clamp(margin, 1.0 - margin);
            let (x, y) = rotate(
                clip(sx + rig.pivot_x) - rig.pivot_x,
                clip(sy + rig.pivot_y) - rig.pivot_y,
                -swing,
            );
            (x + rig.pivot_x, y + rig.pivot_y)
        };
        let a = extend(start, rig.tail_0);
        let b = extend(a, rig.tail_1);
        let end = extend(b, rig.tail_2);
        let half = ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5);
        let tip = ((b.0 + end.0) * 0.5, (b.1 + end.1) * 0.5);
        let spine = [[a.0, a.1, half.0, half.1], [b.0, b.1, tip.0, tip.1]];
        let path = |style| {
            let mut coords = self.path(start, &spine);
            coords.push([end.0 * self.size, end.1 * self.size]);
            ShapePrimitive::Polyline {
                points: coords,
                style,
            }
        };
        let tail = vec![
            path(self.line(c.outline, 2.0 * radius + w)),
            path(self.line(c.accent, 2.0 * inner)),
            ShapePrimitive::Ellipse {
                cx: half.0 * self.size,
                cy: half.1 * self.size,
                rx: 0.021 * self.size,
                ry: inner * self.size,
                rotation: (b.1 - a.1).atan2(b.0 - a.0),
                style: Self::flat(c.accent.mix(c.outline, 0.19)),
            },
        ];
        let (dx, dy) = (end.0 - tip.0, end.1 - tip.1);
        let dark = Self::flat(c.eyes.mix(c.body, 0.27));
        let cap = self.capsule((dx.hypot(dy), 0.0), inner, dark);
        let mut curl = Vec::new();
        if rig.curl > 0.0 {
            curl.extend_from_slice(&tail);
            curl.push(ShapePrimitive::Capsule {
                x1: tip.0 * self.size,
                y1: tip.1 * self.size,
                x2: end.0 * self.size,
                y2: end.1 * self.size,
                radius: inner * self.size,
                style: dark,
            });
        }
        self.add(
            PartKind::TailBase,
            (0.0, 0.0),
            0.0,
            (1.0, 1.0),
            rig.torso_alpha,
            tail,
        );
        self.add(
            PartKind::TailMid,
            (0.0, 0.0),
            0.0,
            (1.0, 1.0),
            rig.curl,
            curl,
        );
        self.add(
            PartKind::TailTip,
            tip,
            dy.atan2(dx),
            (1.0, 1.0),
            rig.torso_alpha,
            vec![cap],
        );
    }

    fn torso(&mut self, rig: &Rig) {
        let b = self.look.body;
        let c = self.look.colors;
        let (rx, ry) = (b.torso_rx * (1.0 + 0.12 * rig.arch), b.torso_ry);
        let warm = c.body.mix(c.accent, 0.21);
        let patch = self.curve(
            (-0.181, -0.044),
            &[
                [-0.208, 0.058, -0.124, 0.128],
                [-0.071, 0.137, -0.071, 0.087],
                [-0.032, 0.009, -0.087, 0.001],
                [-0.126, -0.044, -0.181, -0.044],
            ],
            Self::flat(c.accent),
        );
        let shapes = vec![
            self.ellipse(0.0, 0.0, rx, ry, self.style(warm)),
            self.ellipse(
                -rx * 0.075,
                -ry * 0.018,
                rx * 0.888,
                ry * 0.91,
                Self::flat(c.body),
            ),
            patch,
            self.ellipse(
                -0.133,
                -0.090,
                0.034,
                0.03,
                Self::flat(c.eyes.mix(c.body, 0.27)),
            ),
        ];
        self.add(
            PartKind::Torso,
            (rig.torso_x, rig.torso_y),
            rig.torso_rot,
            (rig.torso_sx, rig.torso_sy),
            rig.torso_alpha,
            shapes,
        );
    }

    fn head(&mut self, rig: &Rig) {
        let body = self.look.body;
        let ears = self.look.ears;
        let c = self.look.colors;
        let ink = c.outline;
        let slate = c.eyes.mix(c.body, 0.265);
        let rust = c.accent.mix(ink, 0.18);
        let at = (rig.head_x, rig.head_y);
        let scale = (
            rig.head_scale * body.head_rx / 0.27,
            rig.head_scale * body.head_ry / 0.20,
        );
        let tilt = |side: f32, twitch: f32| side * 0.49 * rig.ear_flat + twitch * 0.62;
        let ear = |side: f32, twitch: f32| {
            let (x, y) = rotate(
                side * 0.053,
                -ears.height * (1.0 - 0.28 * rig.ear_flat),
                tilt(side, twitch),
            );
            let tip = (side * ears.offset_x + x, -ears.offset_y + y);
            let width = ears.half_width;
            [
                [
                    side * 0.218 + 0.5 * x,
                    -0.113 + 0.5 * y,
                    tip.0 + side * width * 0.39,
                    tip.1 + 0.038,
                ],
                [
                    tip.0 + side * 0.030,
                    tip.1 - 0.033,
                    tip.0 - side * 0.032,
                    tip.1 + 0.010,
                ],
                [tip.0 - side * 0.068, tip.1 + 0.029, side * 0.108, -0.192],
            ]
        };
        let left = ear(-1.0, rig.ear_left);
        let right = ear(1.0, rig.ear_right);
        let contour = [
            [-0.25, -0.07, -0.23, -0.103],
            left[0],
            left[1],
            left[2],
            [-0.003, -0.216, 0.108, -0.192],
            [right[2][0], right[2][1], right[1][2], right[1][3]],
            [right[1][0], right[1][1], right[0][2], right[0][3]],
            [right[0][0], right[0][1], 0.23, -0.103],
            [0.25, -0.07, 0.254, -0.025],
            [0.315, 0.116, 0.177, 0.170],
            [0.104, 0.199, 0.0, 0.198],
            [-0.12, 0.201, -0.197, 0.162],
            [-0.311, 0.105, -0.254, -0.025],
        ];
        for (kind, side, twitch) in [
            (PartKind::EarLeft, -1.0, rig.ear_left),
            (PartKind::EarRight, 1.0, rig.ear_right),
        ] {
            let (dx, dy) = rotate(
                side * ears.offset_x * scale.0,
                -ears.offset_y * scale.1,
                rig.head_rot,
            );
            let inner = self.curve(
                (-0.005, -0.052),
                &[
                    [0.039, -0.120, 0.048, -0.102],
                    [0.063, -0.087, 0.057, -0.009],
                    [0.034, -0.036, -0.005, -0.052],
                ],
                Self::flat(c.paw_pad),
            );
            self.add(
                kind,
                (at.0 + dx, at.1 + dy),
                rig.head_rot + tilt(side, twitch),
                (
                    side * scale.0 * ears.half_width / 0.10,
                    scale.1 * ears.height / 0.16 * (1.0 - 0.28 * rig.ear_flat),
                ),
                1.0,
                vec![inner],
            );
        }
        let shapes = vec![
            self.curve((-0.254, -0.025), &contour, Self::flat(c.body)),
            self.curve(
                (-0.269, 0.048),
                &[
                    [-0.22, 0.18, -0.009, 0.164],
                    [0.218, 0.161, 0.269, 0.047],
                    [0.274, 0.133, 0.169, 0.172],
                    [0.0, 0.222, -0.164, 0.176],
                    [-0.271, 0.141, -0.269, 0.048],
                ],
                Self::flat(c.body.mix(c.accent, 0.20)),
            ),
            self.curve(
                (-0.254, -0.025),
                &[
                    contour[0],
                    contour[1],
                    contour[2],
                    contour[3],
                    [-0.072, -0.199, -0.033, -0.20],
                    [-0.010, -0.10, -0.099, -0.065],
                    [-0.163, -0.046, -0.193, 0.005],
                    [-0.232, 0.046, -0.267, 0.017],
                ],
                Self::flat(c.accent),
            ),
            self.curve(
                (0.072, -0.196),
                &[
                    [0.092, -0.195, 0.108, -0.192],
                    contour[5],
                    contour[6],
                    contour[7],
                    contour[8],
                    [0.21, -0.009, 0.18, -0.052],
                    [0.162, -0.079, 0.13, -0.090],
                    [0.073, -0.102, 0.072, -0.196],
                ],
                Self::flat(slate),
            ),
            self.curve(
                (-0.151, -0.164),
                &[
                    [-0.126, -0.107, -0.101, -0.119],
                    [-0.083, -0.13, -0.112, -0.18],
                ],
                Self::flat(rust),
            ),
            self.curve(
                (-0.205, -0.123),
                &[
                    [-0.168, -0.084, -0.153, -0.097],
                    [-0.144, -0.109, -0.174, -0.15],
                ],
                Self::flat(rust),
            ),
            self.curve(
                (-0.254, -0.025),
                &contour,
                self.line(ink, body.outline_width),
            ),
        ];
        self.add(PartKind::Head, at, rig.head_rot, scale, 1.0, shapes);
        self.face(rig);
    }

    fn face(&mut self, rig: &Rig) {
        let c = self.look.colors;
        let open = rig.eye_open.clamp(0.0, 1.0);
        let white = Color {
            r: 255,
            g: 255,
            b: 255,
            a: 1.0,
        };
        let ink = c.eyes;
        let (dx, dy) = rotate(
            rig.yaw.clamp(-0.91, 0.91) * 0.043 * rig.head_scale,
            0.0,
            rig.head_rot,
        );
        let mut shapes = Vec::with_capacity(23);
        for side in [-1.0, 1.0] {
            let x = side * 0.111;
            let y = 0.029 - rig.wide * 0.012;
            let grow = 1.0 + 0.22 * rig.wide;
            let lid = (1.0 - 3.0 * open).clamp(0.0, 1.0);
            let alpha = (1.0 - lid) * (1.0 - rig.dizzy);
            let height = 0.037 * open * grow;
            if alpha > 0.0 {
                shapes.push(self.ellipse(x, y, 0.031 * grow, height, Self::flat(ink.fade(alpha))));
                if open > 0.4 {
                    shapes.push(self.ellipse(
                        x - 0.008,
                        y - height * 0.37,
                        0.009,
                        0.009,
                        Self::flat(white.fade(alpha)),
                    ));
                    shapes.push(self.ellipse(
                        x + 0.008,
                        y + height * 0.57,
                        0.009,
                        0.004,
                        Self::flat(c.accent.fade(0.58 * alpha)),
                    ));
                }
            }
            if lid > 0.0 {
                let bend = -0.041 * rig.happy;
                shapes.push(self.arc_line(
                    (x - 0.033, y),
                    &[[x, y + bend, x + 0.033, y]],
                    self.line(ink.fade(lid * (1.0 - rig.dizzy)), 0.014),
                ));
            }
            if rig.dizzy > 0.0 {
                let stroke = self.line(ink.fade(rig.dizzy), 0.014);
                shapes
                    .push(self.polyline(&[(x - 0.021, y - 0.021), (x + 0.021, y + 0.021)], stroke));
                shapes
                    .push(self.polyline(&[(x - 0.021, y + 0.021), (x + 0.021, y - 0.021)], stroke));
            }
            let cheek = side * 0.163;
            shapes.push(self.ellipse(cheek, 0.080, 0.04, 0.023, Self::flat(c.blush.fade(0.86))));
            for offset in [-0.009, 0.009] {
                shapes.push(self.polyline(
                    &[
                        (cheek + offset - 0.003, 0.086),
                        (cheek + offset + 0.003, 0.075),
                    ],
                    self.line(c.body.fade(0.9), 0.006),
                ));
            }
            let whisker = self.line(c.outline, 0.010);
            for (y, ds) in [(0.040, -0.011), (0.074, 0.012)] {
                shapes.push(self.polyline(&[(side * 0.222, y), (side * 0.279, y + ds)], whisker));
            }
        }
        let gape = rig.gape;
        if gape > 0.0 {
            shapes.push(self.ellipse(
                0.0,
                0.078 + 0.014 * gape,
                0.025 * gape,
                0.029 * gape,
                Self::flat(ink),
            ));
            shapes.push(self.ellipse(
                0.0,
                0.078 + 0.026 * gape,
                0.014 * gape,
                0.011 * gape,
                Self::flat(c.blush),
            ));
        }
        let lips = self.line(ink, 0.012);
        shapes.push(self.arc_line(
            (-0.040, 0.065),
            &[[-0.026, 0.093, 0.0, 0.063], [0.026, 0.093, 0.040, 0.065]],
            lips,
        ));
        shapes.push(self.curve(
            (-0.014, 0.045),
            &[
                [-0.013, 0.036, 0.012, 0.042],
                [0.018, 0.044, 0.001, 0.056],
                [-0.012, 0.053, -0.014, 0.045],
            ],
            Self::flat(c.outline),
        ));
        self.add(
            PartKind::FaceOverlay,
            (rig.head_x + dx, rig.head_y + dy),
            rig.head_rot,
            (rig.head_scale, rig.head_scale),
            1.0,
            shapes,
        );
    }

    fn hands(&mut self, rig: &Rig) {
        let c = self.look.colors;
        let skin = c.paw_pad.mix(c.body, 0.50);
        let shadow = skin.mix(c.accent, 0.30);
        let at = (rig.hand_x, rig.hand_y);
        let back = vec![self.curve(
            (-0.199, 0.034),
            &[
                [-0.273, 0.002, -0.243, -0.055],
                [-0.209, -0.088, -0.149, -0.045],
                [0.071, -0.113, 0.19, -0.045],
                [0.33, 0.042, 0.174, 0.096],
                [0.062, 0.149, -0.067, 0.095],
                [-0.17, 0.064, -0.199, 0.034],
            ],
            self.style(shadow),
        )];
        self.add(
            PartKind::BackHand,
            at,
            0.0,
            (1.0, 1.0),
            rig.hand_alpha,
            back,
        );
        if rig.hand_alpha <= 0.0 {
            return;
        }
        let crease = self.line(c.outline.mix(skin, 0.25), 0.009);
        let front = vec![
            self.curve(
                (-0.155, 0.047),
                &[
                    [-0.153, 0.005, -0.107, 0.028],
                    [-0.092, -0.012, -0.044, 0.016],
                    [-0.023, -0.035, 0.038, 0.021],
                    [0.053, 0.031, 0.081, 0.04],
                    [0.159, -0.03, 0.181, 0.018],
                    [0.215, 0.063, 0.107, 0.116],
                    [0.029, 0.153, -0.103, 0.104],
                    [-0.15, 0.087, -0.155, 0.047],
                ],
                self.style(skin),
            ),
            self.arc_line((-0.108, 0.028), &[[-0.096, 0.051, -0.079, 0.061]], crease),
            self.arc_line((-0.044, 0.017), &[[-0.037, 0.038, -0.013, 0.052]], crease),
            self.arc_line((0.081, 0.036), &[[0.058, 0.043, 0.044, 0.069]], crease),
        ];
        self.add(
            PartKind::FrontHand,
            at,
            0.0,
            (1.0, 1.0),
            rig.hand_alpha,
            front,
        );
    }

    fn paint(&mut self, rig: &Rig) {
        let shadow = vec![self.ellipse(
            0.0,
            0.0,
            rig.shadow_w,
            0.028,
            Self::flat(self.look.colors.shadow),
        )];
        self.add(
            PartKind::Shadow,
            (rig.shadow_x, 0.97),
            0.0,
            (1.0, 1.0),
            rig.shadow_alpha,
            shadow,
        );
        self.hands(rig);
        self.tail(rig);
        self.leg(
            PartKind::BackLegFar,
            (rig.back_far_hx, rig.back_far_hy),
            (rig.back_far_px, rig.back_far_py),
            rig.torso_alpha * rig.hind_alpha,
            rig.hind_pad,
        );
        self.leg(
            PartKind::FrontLegFar,
            (rig.front_far_hx, rig.front_far_hy),
            (rig.front_far_px, rig.front_far_py),
            rig.front_alpha,
            rig.fore_pad,
        );
        self.torso(rig);
        self.leg(
            PartKind::BackLegNear,
            (rig.back_near_hx, rig.back_near_hy),
            (rig.back_near_px, rig.back_near_py),
            rig.torso_alpha * rig.hind_alpha,
            rig.hind_pad,
        );
        self.leg(
            PartKind::FrontLegNear,
            (rig.front_near_hx, rig.front_near_hy),
            (rig.front_near_px, rig.front_near_py),
            rig.front_alpha,
            rig.fore_pad,
        );
        self.head(rig);
        self.parts.sort_by_key(|p| p.z_index);
    }
}

pub fn build_frame(
    step: &StepOutput,
    config: &PetConfig,
    appearance: &CatAppearance,
) -> PetVisualFrame {
    let size = if config.size_px.is_finite() && config.size_px > 0.0 {
        config.size_px
    } else {
        PetConfig::default().size_px
    };
    let posing = Posing {
        step,
        look: appearance,
        stride: config.species.body_profile(size).stride_px / size,
    };
    let mut rig = posing.pose(step.action, step.phase);
    let blend = step.blend.filter(|b| b.weight() < 1.0);
    if let Some(blend) = blend {
        let from = posing.pose(blend.from_action, blend.from_phase);
        rig = from.blend(&rig, smoothstep(blend.weight()));
    }
    let overlay = step.overlay;
    let ahead = facing_sign(step.facing);
    rig.eye_open *= 1.0 - finite(overlay.blink_amount).clamp(0.0, 1.0);
    rig.ear_right += finite(overlay.ear_twitch) * 0.35;
    rig.ear_left -= finite(overlay.ear_twitch) * 0.2;
    rig.tail_1 += finite(overlay.tail_flick) * 0.25;
    rig.tail_2 += finite(overlay.tail_flick) * 0.6;
    let yaw = finite(overlay.head_yaw).clamp(-1.0, 1.0) * ahead;
    rig.yaw += yaw * 0.6;
    rig.head_x += yaw * 0.012;

    let mut painter = Painter {
        look: appearance,
        size,
        parts: Vec::with_capacity(15),
    };
    painter.paint(&rig);
    let mut parts = painter.parts;

    let swing = -rig.swing * SWING_GAIN;
    let pivot = (rig.pivot_x * size, rig.pivot_y * size);
    for part in &mut parts {
        let anchored = matches!(
            part.kind,
            PartKind::Shadow | PartKind::BackHand | PartKind::FrontHand
        );
        if !anchored && swing != 0.0 {
            let (dx, dy) = rotate(part.x - pivot.0, part.y - pivot.1, swing);
            (part.x, part.y) = (pivot.0 + dx, pivot.1 + dy);
            part.rotation_rad += swing;
        }
        if step.facing == Facing::Left {
            part.x = size - part.x;
            part.rotation_rad = -part.rotation_rad;
            part.scale_x = -part.scale_x;
        }
    }

    let grounded = matches!(
        step.action,
        ActionKind::Walk | ActionKind::Run | ActionKind::Stalk
    );
    let foot_contact_x = (grounded && blend.is_none()).then(|| {
        let paw = if step.phase.rem_euclid(1.0) < 0.5 {
            rig.front_near_px
        } else {
            rig.back_near_px
        };
        match step.facing {
            Facing::Right => paw * size,
            Facing::Left => size - paw * size,
        }
    });
    let mut bounding_box = union_bounds(
        parts
            .iter()
            .filter(|p| p.alpha > 0.0)
            .filter_map(part_bounds),
    );
    let shift_x = (-bounding_box.x).max(0.0) - (bounding_box.right() - size).max(0.0);
    let shift_y = (-bounding_box.y).max(0.0) - (bounding_box.bottom() - size).max(0.0);
    if shift_x != 0.0 || shift_y != 0.0 {
        for part in &mut parts {
            part.x += shift_x;
            part.y += shift_y;
        }
        bounding_box.x += shift_x;
        bounding_box.y += shift_y;
    }
    PetVisualFrame {
        size_px: size,
        facing: step.facing,
        action: step.action,
        parts,
        foot_contact_x: foot_contact_x.map(|x| x + shift_x),
        bounding_box,
    }
}
