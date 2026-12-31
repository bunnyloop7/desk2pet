use std::f32::consts::{FRAC_PI_2, PI, TAU};

use pet_core::{ActionKind, BodyProfile, Facing, PetConfig, Point, StepOutput, Turn};

use crate::palette::{CatAppearance, Color};
use crate::raster::{part_bounds, union_bounds};
use crate::scene::{PartKind, PartTransform, PetVisualFrame, ShapePrimitive, Style};

const GROUND: f32 = 0.920;
const DEFAULT_STRETCH: f32 = 1.35;
const MAX_STRETCH: f32 = 1.6;
const SWING_GAIN: f32 = 0.25;
const RIM_WIDTH: f32 = 0.015;
const TAIL_MARGIN: f32 = RIM_WIDTH + 0.002;
const WHITE: Color = Color {
    r: 255,
    g: 255,
    b: 255,
    a: 1.0,
};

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

    fn turn(&mut self, turn: Turn, ahead: f32) {
        let body = turn.body.abs().min(1.0);
        let frontal = 1.0 - body * body;
        let head = turn.head * ahead;
        let project = |x: f32| 0.5 + (x - 0.5) * body;
        self.torso_x = project(self.torso_x);
        self.torso_sy *= 1.0 - 0.25 * frontal * self.torso_rot.sin().abs();
        self.shadow_x = project(self.shadow_x);
        self.shadow_w *= 1.0 - 0.24 * frontal;
        self.tail_x = project(self.tail_x);
        self.head_x = 0.5 + (self.head_x - 0.5) * (body * 0.68 + head * 0.32);
        self.head_rot *= head;
        self.yaw *= head;
        // As the shoulders come around, the paws pass on separate tracks.
        let paw = |x: f32, lane: f32| project(x) + lane * frontal * ahead;
        self.front_near_hx = paw(self.front_near_hx, -0.064);
        self.front_near_px = paw(self.front_near_px, -0.074);
        self.front_far_hx = paw(self.front_far_hx, 0.064);
        self.front_far_px = paw(self.front_far_px, 0.074);
        self.back_near_hx = paw(self.back_near_hx, -0.083);
        self.back_near_px = paw(self.back_near_px, -0.101);
        self.back_far_hx = paw(self.back_far_hx, 0.083);
        self.back_far_px = paw(self.back_far_px, 0.101);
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
    r.head(0.622, 0.516, -0.047);
    r.head_scale = 1.044;
    r.front_near(0.595, 0.783, 0.638, GROUND);
    r.front_far(0.525, 0.76, 0.52, 0.922);
    r.back_near(0.304, 0.803, 0.289, GROUND);
    r.back_far(0.388, 0.76, 0.412, 0.922);
    r.tail(0.247, 0.697, -2.33, -1.746, -1.153);
    r
}

fn sitting() -> Rig {
    let mut r = standing();
    r.torso(0.477, 0.764, 0.05, 1.127, 1.04);
    r.head(0.51, 0.515, -0.038);
    r.head_scale = 1.098;
    r.front_near(0.523, 0.795, 0.541, GROUND);
    r.front_far(0.625, 0.78, 0.666, 0.918);
    r.back_near(0.365, 0.851, 0.374, 0.920);
    r.back_far(0.412, 0.850, 0.446, 0.91);
    r.tail(0.409, 0.817, 2.54, -2.92, -1.557);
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
                anchor + self.length * (smoothstep(2.0 * swing) - swing - 0.25),
                ground - self.lift * (TAU * swing).sin().powi(2),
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
    profile: BodyProfile,
    size: f32,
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
            length: self.profile.stride_for(action) / self.size,
            lift: shape.walk_lift,
            front: shape.front_anchor,
            back: shape.back_anchor,
        };
        let mut r = standing();
        match action {
            Walk => {
                let angle = TAU * phase;
                let bob = (2.0 * angle).cos();
                r.yaw = 0.64 + 0.042 * wave;
                r.torso_y += 0.011 * bob;
                r.torso_rot += 0.034 * wave;
                r.head_y += 0.009 * (2.0 * angle - 0.76).cos();
                r.head_rot += 0.041 * (angle - 0.47).sin();
                r.tail_y += 0.012 * bob;
                r.tail_0 += 0.12 * wave;
                r.tail_1 += 0.14 * (angle - 0.86).sin();
                r.tail_2 += 0.31 * (angle - 1.68).sin();
                r.ear_right += 0.065 * (angle - 0.52).sin();
                r.ear_left -= 0.044 * (angle - 0.78).sin();
                gait.apply(&mut r, phase);
            }
            Run => {
                r.torso(0.45, 0.716, FRAC_PI_2, 0.93, 1.42);
                let angle = TAU * phase;
                let bounce = angle.cos();
                r.head(
                    0.642 + 0.008 * wave,
                    0.557 + 0.018 * (angle - 0.69).cos(),
                    0.064 + 0.048 * wave,
                );
                r.torso_y += 0.018 * bounce;
                r.torso_sx -= 0.052 * bounce;
                r.torso_sy += 0.061 * bounce;
                r.ear_left -= 0.12 * (angle - 0.82).sin();
                r.ear_right += 0.084 * (angle - 1.11).sin();
                r.tail(
                    0.297,
                    0.655 + 0.025 * bounce,
                    -2.33 + 0.08 * wave,
                    -2.32 + 0.16 * (angle - 0.6).sin(),
                    -1.83 + 0.27 * (angle - 1.4).sin(),
                );
                r.ear_flat = 0.3;
                r.yaw = 0.784;
                Stride {
                    lift: shape.run_lift,
                    front: shape.front_anchor + shape.run_reach,
                    back: shape.back_anchor - shape.run_reach,
                    ..gait
                }
                .apply(&mut r, phase);
            }
            Stalk => {
                let wiggle = (2.0 * TAU * phase).sin();
                r.torso(0.45, 0.76, FRAC_PI_2 + 0.03 * wiggle, 0.8, 1.35);
                r.head(0.642, 0.672 + 0.005 * wiggle, 0.045 + 0.025 * wave);
                r.yaw = 0.701;
                r.front_near(0.62, 0.80, 0.0, 0.0);
                r.front_far(0.56, 0.80, 0.0, 0.0);
                r.back_near(0.30, 0.76 + 0.02 * wiggle, 0.0, 0.0);
                r.back_far(0.37, 0.76 - 0.02 * wiggle, 0.0, 0.0);
                r.tail(
                    0.28,
                    0.712,
                    -2.8,
                    -2.24 + 0.25 * wave,
                    -1.54 + 0.34 * (TAU * phase - 0.84).sin(),
                );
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
                r.head(0.536, 0.410, -0.12);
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
                r.head(0.53, 0.403, 0.02);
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
                r.tail(0.362, 0.838, 2.87, -2.63, -1.250);
                r.eye_open = 0.56;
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
                r.tail(0.178, 0.754, 1.073, 0.23, -0.085);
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
                let windup = pulse(phase, 0.0, 0.18, 0.38);
                let strike = pulse(phase, 0.12, 0.394, 0.90);
                let lift = 0.42 * pulse(phase, 0.075, 0.344, 0.93)
                    + 0.58 * pulse(phase, 0.275, 0.416, 0.68);
                let settle = pulse(phase, 0.53, 0.72, 0.99);
                let pitch = self.step.overlay.tracking.head.y;
                r.front_near_hx += 0.057 * strike;
                r.front_near_hy -= 0.031 * lift;
                r.front_near_px += (0.899 - r.front_near_px) * strike + 0.029 * windup;
                r.front_near_py -= (0.382 - 0.075 * pitch) * lift;
                r.torso_rot += 0.125 * strike - 0.069 * windup;
                r.head_rot = 0.13 * strike - 0.17 * windup - 0.061 * settle;
                r.head_x += 0.022 * strike - 0.024 * windup;
                r.head_y += 0.032 * windup - 0.024 * strike + 0.018 * settle;
                r.ear_left -= 0.27 * windup;
                r.ear_right += 0.27 * settle;
                r.tail_2 += 0.54 * windup - 0.33 * settle;
                r.eye_open = 1.0 - pulse(phase, 0.55, 0.66, 0.805);
                r.happy = settle;
                r.fore_pad = strike;
                (r.yaw, r.wide) = (0.4 + 0.27 * strike, 0.65 * windup + 0.28 * strike);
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
                r.head(0.54, 0.419, 0.0);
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
                r.head(0.614, 0.553, 0.24);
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
            PawTap => (r.fore_pad, 0.0),
            _ => (0.0, 0.0),
        };
        r.gape = match action {
            Startle | GrabStart | HoldArmpits => 1.0,
            PawTap => 0.83 * r.fore_pad,
            Run | Fly => 0.72,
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
        r.head(0.5, 0.364, 0.0);
        r.head_scale = 0.894;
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

fn pulse(phase: f32, start: f32, peak: f32, end: f32) -> f32 {
    let up = (phase - start) / (peak - start);
    let down = (end - phase) / (end - peak);
    smoothstep(up.min(down).clamp(0.0, 1.0))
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
    eyes: Point,
    pitch: f32,
    ahead: f32,
    tail_projection: f32,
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
            c.body.mix(c.outline, 0.77)
        } else {
            c.body
        };
        let (dx, dy) = (paw.0 - hip.0, paw.1 - hip.1);
        let length = dx.hypot(dy);
        let angle = (-dx).atan2(dy);
        let (r, w) = (b.paw_radius, b.leg_radius);
        let sock = c.accent.mix(c.body, if far { 0.46 } else { 0.05 });
        let start = (-w, 0.0);
        let curve = [
            [-w * 1.04, length * 0.52, -r, length - r * 0.27],
            [-r * 1.17, length + r * 0.89, -r * 0.025, length + r * 0.935],
            [r * 1.15, length + r * 0.89, r, length - r * 0.17],
            [w * 0.77, length * 0.31, w, 0.0],
            [w * 0.95, -w * 0.87, 0.0, -w * 0.83],
            [-w, -w * 0.83, -w, 0.0],
        ];
        let mut shapes = vec![
            self.curve(start, &curve, Self::flat(fill)),
            self.ellipse(
                0.0,
                length,
                r * 0.90,
                r * 0.84,
                Self::flat(fill.mix(sock, pads)),
            ),
            self.curve(
                (-r, length - r * 0.27),
                &[
                    curve[1],
                    curve[2],
                    [r * 0.83, length - r * 0.23, r * 0.72, length - r * 0.17],
                    [r * 0.37, length + r * 0.18, r * 0.06, length + r * 0.063],
                    [-r * 0.42, length - r * 0.13, -r, length - r * 0.27],
                ],
                Self::flat(sock),
            ),
        ];
        if !far {
            shapes.push(self.arc_line(
                start,
                &curve[..1],
                self.line(c.outline.fade(0.65), b.outline_width),
            ));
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
        self.add(kind, hip, angle, (1.0, 1.0), alpha, shapes);
    }

    fn tail(&mut self, rig: &Rig) {
        let t = self.look.tail;
        let c = self.look.colors;
        let radius = t.radius * (1.0 + 0.43 * rig.puff);
        let w = self.look.body.outline_width;
        let margin = (radius + TAIL_MARGIN + w * 0.5).min(0.5);
        let inner = (radius - w * 0.25).max(0.0);
        let start = (rig.tail_x, rig.tail_y);
        let swing = -rig.swing * SWING_GAIN;
        let extend = |(x, y): (f32, f32), angle: f32| {
            let (dx, dy) = rotate(t.segment_length, 0.0, angle);
            let dx = dx * self.tail_projection;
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
        let mid = ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5);
        let points = self.path(start, &[[a.0, a.1, mid.0, mid.1], [b.0, b.1, end.0, end.1]]);
        let tip = (b.0 + (end.0 - b.0) * 0.74, b.1 + (end.1 - b.1) * 0.74);
        let (dx, dy) = (end.0 - tip.0, end.1 - tip.1);
        let tip_fill = Self::flat(c.body.mix(c.accent, 0.095));
        let cap = self.capsule((dx.hypot(dy), 0.0), inner, tip_fill);
        let tail = vec![
            ShapePrimitive::Polyline {
                points: points.clone(),
                style: self.line(c.outline, 2.0 * radius + w * 0.5),
            },
            ShapePrimitive::Polyline {
                points,
                style: self.line(c.body, 2.0 * radius - w * 0.5),
            },
        ];
        let mut curl = Vec::new();
        if rig.curl > 0.0 {
            curl.extend_from_slice(&tail);
            curl.push(ShapePrimitive::Capsule {
                x1: tip.0 * self.size,
                y1: tip.1 * self.size,
                x2: end.0 * self.size,
                y2: end.1 * self.size,
                radius: inner * self.size,
                style: tip_fill,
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
        let bib = rig.torso_rot.cos().max(0.0).powi(4);
        let shapes = vec![
            self.ellipse(0.0, 0.0, rx, ry, Self::flat(c.body)),
            self.ellipse(
                -rx * 0.19,
                -ry * 0.07,
                rx * 0.79,
                ry * 0.89,
                Self::flat(c.body.mix(c.accent, 0.041)),
            ),
            self.curve(
                (-0.117, -0.137),
                &[
                    [-0.076, -0.19, 0.079, -0.16],
                    [0.143, -0.109, 0.077, -0.012],
                    [0.075, -0.025, 0.057, -0.032],
                    [0.039, 0.027, -0.007, 0.061],
                    [-0.072, 0.008, -0.082, -0.035],
                    [-0.099, -0.019, -0.097, -0.002],
                    [-0.141, -0.071, -0.117, -0.137],
                ],
                Self::flat(c.accent.mix(c.body, 0.125).fade(bib)),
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
        let side_view = rig.yaw.abs().min(1.0);
        let at = (rig.head_x, rig.head_y);
        let scale = (
            rig.head_scale * body.head_rx / 0.27 * (1.0 - 0.064 * side_view),
            rig.head_scale * body.head_ry / 0.20,
        );
        let tilt = |side: f32, twitch: f32| side * 0.44 * rig.ear_flat + twitch * 0.5;
        let ear = |side: f32, twitch: f32| {
            let (x, y) = rotate(
                side * 0.034,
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
                [tip.0 - side * 0.097, tip.1 + 0.102, side * 0.081, -0.192],
            ]
        };
        let left = ear(-1.0, rig.ear_left);
        let right = ear(1.0, rig.ear_right);
        let contour = [
            [-0.25, -0.07, -0.23, -0.103],
            left[0],
            left[1],
            left[2],
            [-0.003, -0.210, 0.081, -0.192],
            [right[2][0], right[2][1], right[1][2], right[1][3]],
            [right[1][0], right[1][1], right[0][2], right[0][3]],
            [right[0][0], right[0][1], 0.23, -0.103],
            [0.25, -0.07, 0.254, -0.025],
            [0.288, 0.111, 0.160, 0.170],
            [0.104, 0.199, 0.0, 0.198],
            [-0.097, 0.201, -0.169, 0.167],
            [-0.284, 0.105, -0.254, -0.025],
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
                (-0.012, -0.070),
                &[
                    [0.019, -0.117, 0.032, -0.105],
                    [0.054, -0.098, 0.062, -0.027],
                    [0.039, -0.059, -0.012, -0.070],
                ],
                Self::flat(c.paw_pad.mix(c.accent, 0.28)),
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
        let base = self.curve((-0.254, -0.025), &contour, Self::flat(c.body));
        let shade = self.curve(
            (-0.256, 0.021),
            &[
                [-0.217, 0.151, -0.019, 0.158],
                [0.203, 0.158, 0.258, 0.017],
                [0.251, 0.138, 0.142, 0.177],
                [-0.029, 0.233, -0.163, 0.172],
                [-0.254, 0.13, -0.256, 0.021],
            ],
            Self::flat(c.outline.fade(0.60)),
        );
        let sheen = self.curve(
            (-0.192, -0.093),
            &[
                [-0.137, -0.206, 0.019, -0.173],
                [0.094, -0.153, 0.096, -0.117],
                [0.028, -0.069, -0.171, -0.052],
                [-0.212, -0.053, -0.192, -0.093],
            ],
            Self::flat(c.accent.fade(0.021)),
        );
        let shapes = vec![base, shade, sheen];
        self.add(PartKind::Head, at, rig.head_rot, scale, 1.0, shapes);
        self.face(rig, scale);
    }

    fn face(&mut self, rig: &Rig, scale: (f32, f32)) {
        let c = self.look.colors;
        let open = rig.eye_open.clamp(0.0, 1.0);
        let ink = c.outline.mix(
            Color {
                r: 5,
                g: 3,
                b: 14,
                a: 1.0,
            },
            0.8,
        );
        let turn = rig.yaw.clamp(-1.0, 1.0);
        let yaw = turn * 0.129;
        let (dx, dy) = rotate(yaw * scale.0, self.pitch * 0.031 * scale.1, rig.head_rot);
        let mut shapes = Vec::with_capacity(21);
        let lid = (1.0 - open * 3.5).clamp(0.0, 1.0);
        let gaze = (turn * 0.005 + self.eyes.x * 0.007).clamp(-0.010, 0.010);
        for side in [-1.0, 1.0] {
            let side_turn = (turn * side).max(0.0);
            let perspective = 1.0 - 0.57 * side_turn * side_turn;
            let x = side * 0.119 * (1.0 - 0.36 * turn * turn);
            let y = 0.017 - rig.wide * 0.008;
            let grow = 1.0 + 0.13 * rig.wide;
            let alpha = (1.0 - lid) * (1.0 - rig.dizzy);
            if alpha > 0.0 {
                let w = 0.063 * grow * perspective;
                let h = 0.059 * grow * open;
                let px = x + gaze * perspective;
                let py = y + h * (self.eyes.y * 0.115 - 0.025);
                shapes.push(self.ellipse(x, y, w, h, Self::flat(c.eyes.fade(alpha))));
                shapes.push(self.ellipse(
                    px,
                    py,
                    w * 0.815,
                    h * 0.838,
                    Self::flat(ink.fade(alpha)),
                ));
                shapes.push(self.ellipse(
                    px - w * 0.31 * self.ahead,
                    py - h * 0.38,
                    w * 0.24,
                    h * 0.262,
                    Self::flat(WHITE.fade(alpha)),
                ));
                shapes.push(self.ellipse(
                    px + w * 0.33 * self.ahead,
                    py + h * 0.31,
                    w * 0.107,
                    h * 0.103,
                    Self::flat(c.accent.fade(alpha)),
                ));
            }
            if lid > 0.0 {
                let bend = -0.044 * rig.happy;
                let w = 0.040 * perspective;
                shapes.push(self.arc_line(
                    (x - w, y),
                    &[[x, y + bend, x + w, y]],
                    self.line(c.eyes.fade(lid * (1.0 - rig.dizzy)), 0.014),
                ));
            }
            if rig.dizzy > 0.0 {
                let stroke = self.line(c.eyes.fade(rig.dizzy), 0.014);
                shapes
                    .push(self.polyline(&[(x - 0.022, y - 0.022), (x + 0.022, y + 0.022)], stroke));
                shapes
                    .push(self.polyline(&[(x - 0.022, y + 0.022), (x + 0.022, y - 0.022)], stroke));
            }
            let cheek = side * 0.166 * (1.0 - 0.46 * turn * turn);
            shapes.push(self.ellipse(
                cheek,
                0.095,
                0.031 * perspective,
                0.013,
                Self::flat(c.blush.fade(0.77 * (1.0 - side_turn * side_turn))),
            ));
        }
        let gape = rig.gape;
        if gape > 0.0 {
            shapes.push(self.ellipse(
                0.0,
                0.079 + 0.017 * gape,
                0.029 * gape,
                0.027 * gape,
                Self::flat(ink),
            ));
            shapes.push(self.ellipse(
                0.0,
                0.079 + 0.029 * gape,
                0.017 * gape,
                0.012 * gape,
                Self::flat(c.blush),
            ));
        }
        let lips = self.line(c.accent, 0.010);
        shapes.push(self.arc_line(
            (-0.030, 0.068),
            &[[-0.018, 0.087, 0.0, 0.066], [0.018, 0.087, 0.03, 0.068]],
            lips,
        ));
        shapes.push(self.curve(
            (-0.015, 0.042),
            &[
                [-0.012, 0.035, 0.011, 0.038],
                [0.021, 0.04, 0.0, 0.056],
                [-0.009, 0.052, -0.015, 0.042],
            ],
            Self::flat(c.blush),
        ));
        self.add(
            PartKind::FaceOverlay,
            (rig.head_x + dx, rig.head_y + dy),
            rig.head_rot,
            scale,
            1.0,
            shapes,
        );
    }

    fn hands(&mut self, rig: &Rig) {
        let c = self.look.colors;
        let skin = c.paw_pad.mix(c.accent, 0.78);
        let shadow = skin.mix(c.paw_pad, 0.31);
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

    fn backdrop(&mut self, rig: &Rig, facing: Facing) {
        let c = self.look.colors;
        let x = if facing == Facing::Left {
            1.0 - rig.shadow_x
        } else {
            rig.shadow_x
        };
        let mut shapes = Vec::with_capacity(14);
        if rig.shadow_alpha > 0.0 {
            for i in 0..6 {
                let t = i as f32 / 6.0;
                shapes.push(self.ellipse(
                    x,
                    0.958,
                    rig.shadow_w * (1.0 - 0.58 * t),
                    0.041 * (1.0 - 0.64 * t),
                    Self::flat(c.shadow.fade(0.23 * rig.shadow_alpha)),
                ));
            }
        }
        // The rim sits behind the complete silhouette so joints share a single edge.
        for part in &self.parts {
            use PartKind::*;
            if part.alpha <= 0.0
                || matches!(
                    part.kind,
                    EarLeft | EarRight | TailMid | TailTip | FaceOverlay
                )
            {
                continue;
            }
            let Some(shape) = part.shapes.first() else {
                continue;
            };
            let (path, closed, style) = crate::raster::outline(shape);
            let mut points = path;
            for p in &mut points {
                *p = part.apply(*p);
            }
            if closed {
                points.push(points[0]);
            }
            let base = style.stroke_width * (part.scale_x * part.scale_y).abs().sqrt();
            let border = RIM_WIDTH * self.size;
            shapes.push(ShapePrimitive::Polyline {
                points,
                style: Style {
                    fill: None,
                    stroke: Some(c.accent.mix(WHITE, 0.6).fade(part.alpha)),
                    stroke_width: base + 2.0 * border,
                },
            });
        }
        self.add(PartKind::Shadow, (0.0, 0.0), 0.0, (1.0, 1.0), 1.0, shapes);
        self.parts.rotate_right(1);
    }

    fn paint(&mut self, rig: &Rig) {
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
            rig.fore_pad * rig.hind_pad,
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
        if rig.fore_pad > rig.hind_pad {
            if let Some(paw) = self
                .parts
                .iter_mut()
                .find(|p| p.kind == PartKind::FrontLegNear)
            {
                paw.z_index = PartKind::FaceOverlay as i32;
            }
        }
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
        profile: config.species.body_profile(size),
        size,
    };
    let mut rig = posing.pose(step.action, step.phase);
    let blend = step.blend.filter(|b| b.weight() < 1.0);
    if let Some(blend) = blend {
        let from = posing.pose(blend.from_action, blend.from_phase);
        rig = from.blend(&rig, smoothstep(blend.weight()));
        if step.action == ActionKind::Sit && blend.from_action.is_stride_locked() {
            let landing = (PI * blend.weight()).sin().powi(2);
            rig.torso_sy -= 0.072 * landing;
            rig.torso_y += 0.013 * landing;
            rig.head_y += 0.027 * landing;
            rig.ear_flat += 0.15 * landing;
        }
    }
    let overlay = step.overlay;
    let tracking = overlay.tracking;
    let facing = step.facing;
    let ahead = facing_sign(facing);
    if let Some(turn) = tracking.turn {
        rig.turn(turn, ahead);
    }
    rig.eye_open *= 1.0 - finite(overlay.blink_amount).clamp(0.0, 1.0);
    rig.ear_right += finite(overlay.ear_twitch) * 0.35;
    rig.ear_left -= finite(overlay.ear_twitch) * 0.2;
    rig.tail_1 += finite(overlay.tail_flick) * 0.25;
    rig.tail_2 += finite(overlay.tail_flick) * 0.6;
    let yaw = finite(overlay.head_yaw).clamp(-1.0, 1.0) * ahead;
    let look = tracking.head;
    rig.yaw += yaw * 0.53 + look.x * ahead * 0.26;
    rig.head_x += yaw * 0.012 + look.x * ahead * 0.014;
    rig.head_y += look.y * 0.023;
    rig.head_rot += look.y * 0.114 * rig.yaw;
    rig.ear_left -= 0.11 * look.y;
    rig.ear_right += 0.11 * look.y;

    let mut painter = Painter {
        look: appearance,
        eyes: Point::new(tracking.eyes.x * ahead, tracking.eyes.y),
        pitch: look.y,
        ahead,
        tail_projection: tracking.turn.map_or(1.0, |t| t.tail * ahead),
        size,
        parts: Vec::with_capacity(15),
    };
    painter.paint(&rig);

    let swing = -rig.swing * SWING_GAIN;
    let pivot = (rig.pivot_x * size, rig.pivot_y * size);
    for part in &mut painter.parts {
        let anchored = matches!(
            part.kind,
            PartKind::Shadow | PartKind::BackHand | PartKind::FrontHand
        );
        if !anchored && swing != 0.0 {
            let (dx, dy) = rotate(part.x - pivot.0, part.y - pivot.1, swing);
            (part.x, part.y) = (pivot.0 + dx, pivot.1 + dy);
            part.rotation_rad += swing;
        }
        if facing == Facing::Left {
            part.x = size - part.x;
            part.rotation_rad = -part.rotation_rad;
            part.scale_x = -part.scale_x;
        }
    }

    painter.backdrop(&rig, facing);
    let mut parts = painter.parts;
    let grounded = matches!(
        step.action,
        ActionKind::Walk | ActionKind::Run | ActionKind::Stalk
    );
    let foot_contact_x = (grounded && blend.is_none() && tracking.turn.is_none()).then(|| {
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
