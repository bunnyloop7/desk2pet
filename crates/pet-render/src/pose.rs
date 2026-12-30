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
        front_alpha, tail_x, tail_y, puff,
        eye_open, happy, wide, dizzy,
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
    r.torso(0.45, 0.67, FRAC_PI_2, 0.95, 1.3);
    r.head(0.68, 0.45, 0.0);
    r.front_near(0.62, 0.73, 0.66, GROUND);
    r.front_far(0.57, 0.72, 0.58, 0.92);
    r.back_near(0.31, 0.73, 0.34, GROUND);
    r.back_far(0.38, 0.72, 0.42, 0.92);
    r.tail(0.27, 0.63, -2.6, -2.0, -1.4);
    r
}

fn sitting() -> Rig {
    let mut r = standing();
    r.torso(0.45, 0.69, 0.45, 1.0, 1.18);
    r.head(0.56, 0.39, 0.0);
    r.front_near(0.59, 0.64, 0.63, GROUND);
    r.front_far(0.54, 0.64, 0.55, 0.92);
    r.back_near(0.40, 0.82, 0.50, GROUND);
    r.back_far(0.36, 0.82, 0.42, 0.92);
    r.tail(0.30, 0.86, 2.8, -2.7, -1.7);
    r.yaw = 0.15;
    r
}

fn scruff() -> Rig {
    let mut r = standing();
    r.airborne(0.5, 0.22);
    r.torso(0.48, 0.57, 0.12, 0.92, 1.12);
    r.head(0.55, 0.32, 0.22);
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
                r.tail_2 += 0.25 * wave;
                gait.apply(&mut r, phase);
            }
            Run => {
                r.torso(0.45, 0.69, FRAC_PI_2, 0.85, 1.42);
                r.head(0.72, 0.52, 0.08);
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
                r.head(0.70, 0.67, 0.05);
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
                r.head(0.68, 0.41 + y + 0.08 * phase, -0.15 + 0.3 * phase);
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
                r.head(0.68, 0.48 + 0.14 * squash, 0.0);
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
                r.head(0.62, 0.31, -0.12);
                r.front_near(0.70, 0.50, 0.88, 0.36 + reach);
                r.front_far(0.66, 0.47, 0.84, 0.28 - reach);
                r.back_near(0.68, 0.74, 0.87, 0.80 - reach);
                r.back_far(0.64, 0.76, 0.83, 0.88 + reach);
                r.tail(0.55, 0.77, 2.6, 2.2 + 0.2 * wave, 2.9);
                r.yaw = 0.6;
            }
            Splat => {
                r.torso(0.46, 0.86, FRAC_PI_2, 0.6, 1.55);
                r.head(0.73, 0.81, 0.12);
                r.front_near(0.65, 0.89, 0.90, 0.93);
                r.front_far(0.60, 0.83, 0.82, 0.76);
                r.back_near(0.28, 0.89, 0.09, 0.93);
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
                r.torso(0.43, 0.57, 0.2, 1.0, 1.1);
                r.head(0.53, 0.30, 0.0);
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
                r.head(0.5 + sway * 0.4, 0.33, 0.0);
                r.front_near(0.62 + sway * 0.4, 0.48, 0.76, 0.12);
                r.front_far(0.38 + sway * 0.4, 0.48, 0.24, 0.12);
                r.back_near(0.57 + sway, 0.80, 0.60 + sway * 2.0, 0.94);
                r.back_far(0.43 + sway, 0.80, 0.40 + sway * 2.0, 0.94);
                r.tail(0.40 + sway, 0.78, 2.7, 2.3, 2.9 - sway * 4.0);
                (r.yaw, r.wide) = (0.0, 0.3);
            }
            Peek => {
                r.airborne(0.2, 0.8);
                r.torso_alpha = 0.0;
                r.torso(0.20, 0.85, 0.4, 0.8, 0.8);
                r.head(0.23, 0.75 - 0.03 * bump, 0.35);
                r.front_near(0.38, 0.88, 0.43, 0.93);
                r.front_far(0.12, 0.89, 0.09, 0.93);
                r.back_near(0.2, 0.85, 0.2, 0.9);
                r.back_far(0.2, 0.85, 0.2, 0.9);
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
                r.torso(0.46, 0.79, FRAC_PI_2, 1.08 + 0.015 * wave, 1.3);
                r.head(0.67, 0.60, 0.0);
                r.front_near(0.62, 0.86, 0.70, GROUND);
                r.front_far(0.56, 0.86, 0.62, 0.92);
                r.back_near(0.30, 0.86, 0.34, GROUND);
                r.back_far(0.36, 0.86, 0.40, 0.92);
                r.tail(0.27, 0.86, 3.0, 2.1, -0.3);
                r.eye_open = 0.75;
                r.shadow_w = 0.40;
            }
            Sleep => {
                let breath = 0.035 * wave;
                r.torso(0.47, 0.76, FRAC_PI_2, 1.2 + breath, 1.08);
                r.head(0.63, 0.78 - breath * 0.2, 0.4);
                r.front_near(0.58, 0.86, 0.66, GROUND);
                r.front_far(0.52, 0.86, 0.58, 0.91);
                r.back_near(0.36, 0.86, 0.46, GROUND);
                r.back_far(0.40, 0.85, 0.50, 0.91);
                r.tail(0.23, 0.82, 1.5, 0.45, -0.1);
                (r.eye_open, r.happy, r.yaw) = (0.0, -1.0, 0.1);
                r.shadow_w = 0.38;
            }
            Stretch => {
                let mut bow = standing();
                bow.torso(0.43, 0.68, FRAC_PI_2 + 0.45, 0.82, 1.4);
                bow.head(0.71, 0.70, -0.12);
                bow.front_near(0.62, 0.78, 0.92, GROUND);
                bow.front_far(0.56, 0.78, 0.84, 0.92);
                bow.back_near(0.28, 0.66, 0.30, GROUND);
                bow.back_far(0.35, 0.66, 0.39, 0.92);
                bow.tail(0.22, 0.54, -2.0, -1.6, -1.1);
                (bow.eye_open, bow.happy) = (0.0, 1.0);
                r = r.blend(&bow, smoothstep(bump));
            }
            LookAt => {
                r = sitting();
                r.head_rot = -0.2;
                r.head_x += 0.03;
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
                r.torso(0.45, 0.62, FRAC_PI_2, 1.12, 1.05);
                r.head(0.70, 0.47, -0.08);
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
                r.head(0.54, 0.37, 0.0);
                r.front_near(0.58, 0.58, 0.64, 0.67);
                r.front_far(0.45, 0.58, 0.47, 0.68);
                r.back_near(0.57, 0.73, 0.66, 0.80);
                r.back_far(0.42, 0.73, 0.45, 0.83);
                r.tail(0.37, 0.72, 2.8, 2.5, 1.7);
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
                r.hands(0.5, 0.70);
                r.torso(0.49, 0.60, FRAC_PI_2, 0.95, 1.3);
                r.head(0.76, 0.65, 0.4);
                r.front_near(0.68, 0.64, 0.75, 0.92);
                r.front_far(0.61, 0.64, 0.62, 0.89);
                r.back_near(0.30, 0.64, 0.23, 0.92);
                r.back_far(0.37, 0.64, 0.37, 0.89);
                r.tail(0.25, 0.57, 2.7, 2.1, 1.7 + 0.15 * wave);
                r.yaw = 0.2;
            }
            HoldBottom => {
                r.airborne(0.5, 0.82);
                r.hands(0.5, 0.83);
                r.torso(0.47, 0.64, 0.12, 1.12, 0.95);
                r.head(0.52, 0.36, -0.08);
                r.front_near(0.58, 0.57, 0.73, 0.66);
                r.front_far(0.48, 0.59, 0.62, 0.69);
                r.back_near(0.52, 0.76, 0.68, 0.79);
                r.back_far(0.40, 0.76, 0.52, 0.81);
                r.tail(0.33, 0.74, 2.4, 1.0, 0.2 + 0.2 * wave);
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
                r.head(0.68, 0.43 + 0.1 * twist, -0.5 * twist);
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
        if let Some(hold) = self.step.hold.filter(|_| action.is_held()) {
            r.swing = finite(hold.swing_angle).clamp(-1.2, 1.2);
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
        r.hands(0.5, 0.47);
        r.torso(0.5, 0.31 + half, 0.0, stretch.sqrt().recip(), stretch);
        r.head(0.5, 0.26, 0.0);
        r.head_scale = 0.92;
        r.front_near(0.58, 0.45, 0.76, 0.54);
        r.front_far(0.42, 0.45, 0.24, 0.54);
        r.back_near(0.55, bottom - 0.07, 0.61, (bottom + 0.08).min(0.95));
        r.back_far(0.45, bottom - 0.07, 0.39, (bottom + 0.08).min(0.95));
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

    fn polygon(&self, points: &[(f32, f32)], style: Style) -> ShapePrimitive {
        ShapePrimitive::Polygon {
            points: self.points(points),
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
            z_index: kind as i32,
            alpha: alpha.clamp(0.0, 1.0),
            shapes,
        });
    }

    fn leg(&mut self, kind: PartKind, hip: (f32, f32), paw: (f32, f32), alpha: f32) {
        let body = self.look.body;
        let colors = self.look.colors;
        let far = matches!(kind, PartKind::BackLegFar | PartKind::FrontLegFar);
        let fill = if far {
            colors.body.mix(colors.accent, 0.35)
        } else {
            colors.body
        };
        let (dx, dy) = (paw.0 - hip.0, paw.1 - hip.1);
        let length = dx.hypot(dy);
        let angle = (-dx).atan2(dy);
        let toes = Self::flat(colors.paw_pad);
        let r = body.paw_radius;
        let shapes = vec![
            self.capsule((0.0, length), body.leg_radius, self.style(fill)),
            self.ellipse(0.0, length, r, r * 0.82, self.style(fill)),
            self.ellipse(0.0, length + r * 0.22, r * 0.42, r * 0.3, toes),
            self.ellipse(-r * 0.45, length - r * 0.2, r * 0.17, r * 0.17, toes),
            self.ellipse(0.0, length - r * 0.34, r * 0.17, r * 0.17, toes),
            self.ellipse(r * 0.45, length - r * 0.2, r * 0.17, r * 0.17, toes),
        ];
        self.add(kind, hip, angle, (1.0, 1.0), alpha, shapes);
    }

    fn tail(&mut self, rig: &Rig) {
        let tail = self.look.tail;
        let colors = self.look.colors;
        let radius = tail.radius * (1.0 + 0.55 * rig.puff);
        let length = tail.segment_length;
        let mut at = (rig.tail_x, rig.tail_y);
        let segments = [
            (PartKind::TailBase, rig.tail_0, colors.body),
            (PartKind::TailMid, rig.tail_1, colors.accent),
            (PartKind::TailTip, rig.tail_2, colors.body),
        ];
        for (kind, wanted, fill) in segments {
            let inner = radius - self.look.body.outline_width / 2.0;
            let (dx, dy) = rotate(length, 0.0, wanted);
            let dx = dx.max((radius + TAIL_MARGIN - at.0).min(0.0));
            let dy = dy.min((1.0 - radius - at.1).max(0.0));
            let angle = dy.atan2(dx);
            let shapes = vec![
                self.capsule((dx.hypot(dy), 0.0), radius, self.style(fill)),
                self.ellipse(0.0, 0.0, inner, inner, Self::flat(fill)),
            ];
            self.add(kind, at, angle, (1.0, 1.0), rig.torso_alpha, shapes);
            at = (at.0 + dx, at.1 + dy);
        }
    }

    fn torso(&mut self, rig: &Rig) {
        let body = self.look.body;
        let colors = self.look.colors;
        let (rx, ry) = (body.torso_rx, body.torso_ry);
        let stripe = self.line(colors.accent, 0.026);
        let mut shapes = vec![
            self.ellipse(
                -rx * 0.55 * rig.arch,
                0.0,
                rx * (0.5 + 0.3 * rig.arch),
                ry * 0.72,
                self.style(colors.body),
            ),
            self.ellipse(0.0, 0.0, rx, ry, self.style(colors.body)),
            self.ellipse(
                rx * 0.38,
                ry * 0.05,
                rx * 0.45,
                ry * 0.68,
                Self::flat(Color {
                    r: 255,
                    g: 255,
                    b: 255,
                    a: 0.75,
                }),
            ),
        ];
        for offset in [-0.45, 0.0, 0.45] {
            shapes.push(self.polyline(
                &[
                    (-rx * 0.88, ry * offset),
                    (-rx * 0.62, ry * (offset + 0.04)),
                    (-rx * 0.36, ry * (offset + 0.02)),
                ],
                stripe,
            ));
        }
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
        let colors = self.look.colors;
        let (rx, ry) = (body.head_rx, body.head_ry);
        let at = (rig.head_x, rig.head_y);
        let scale = (rig.head_scale, rig.head_scale);
        let stripe = self.line(colors.accent, 0.022);
        let shapes = vec![
            self.ellipse(0.0, 0.0, rx, ry, self.style(colors.body)),
            self.polyline(&[(0.0, -ry * 0.88), (0.0, -ry * 0.58)], stripe),
            self.polyline(
                &[(-rx * 0.28, -ry * 0.85), (-rx * 0.22, -ry * 0.62)],
                stripe,
            ),
            self.polyline(&[(rx * 0.28, -ry * 0.85), (rx * 0.22, -ry * 0.62)], stripe),
        ];
        self.add(PartKind::Head, at, rig.head_rot, scale, 1.0, shapes);
        let sides = [
            (PartKind::EarLeft, -1.0, rig.ear_left, colors.accent),
            (PartKind::EarRight, 1.0, rig.ear_right, colors.body),
        ];
        for (kind, side, twitch, fill) in sides {
            let (dx, dy) = rotate(
                side * ears.offset_x * rig.head_scale,
                -ears.offset_y * rig.head_scale,
                rig.head_rot,
            );
            let (w, h) = (ears.half_width, ears.height);
            let shapes = vec![
                self.polygon(
                    &[
                        (-w, 0.02),
                        (-w * 0.55, -h * 0.6),
                        (side * w * 0.3, -h),
                        (w * 0.6, -h * 0.55),
                        (w, 0.02),
                    ],
                    self.style(fill),
                ),
                self.polygon(
                    &[
                        (-w * 0.5, -0.005),
                        (side * w * 0.2, -h * 0.7),
                        (w * 0.5, -0.005),
                    ],
                    Self::flat(colors.blush),
                ),
            ];
            let rotation = rig.head_rot + side * (0.3 + 1.0 * rig.ear_flat) + twitch;
            self.add(kind, (at.0 + dx, at.1 + dy), rotation, scale, 1.0, shapes);
        }
        self.face(rig);
    }

    fn face(&mut self, rig: &Rig) {
        let colors = self.look.colors;
        let (dx, dy) = rotate(rig.yaw * 0.045 * rig.head_scale, 0.0, rig.head_rot);
        let open = rig.eye_open.clamp(0.0, 1.0);
        let calm = 1.0 - rig.dizzy;
        let dot_alpha = (open * 4.0).min(1.0) * calm;
        let lid_alpha = (1.0 - open * 2.0).max(0.0) * calm;
        let grow = 1.0 + 0.3 * rig.wide;
        let mut shapes = Vec::with_capacity(20);
        for side in [-1.0f32, 1.0] {
            let x = side * 0.074;
            shapes.push(self.ellipse(
                x,
                0.008,
                0.028 * grow,
                0.038 * grow * open.max(0.1),
                Self::flat(colors.eyes.fade(dot_alpha)),
            ));
            let white = Color {
                r: 255,
                g: 255,
                b: 255,
                a: dot_alpha,
            };
            shapes.push(self.ellipse(
                x + 0.009,
                0.008 - 0.014 * open,
                0.009,
                0.01 * open.max(0.1),
                Self::flat(white),
            ));
            let bend = -0.022 * rig.happy;
            let lid = self.line(colors.eyes.fade(lid_alpha), 0.013);
            shapes.push(self.polyline(
                &[
                    (x - 0.032, 0.01),
                    (x - 0.016, 0.01 + bend * 0.75),
                    (x, 0.01 + bend),
                    (x + 0.016, 0.01 + bend * 0.75),
                    (x + 0.032, 0.01),
                ],
                lid,
            ));
            let cross = self.line(colors.eyes.fade(rig.dizzy), 0.012);
            shapes.push(self.polyline(&[(x - 0.025, -0.018), (x + 0.025, 0.032)], cross));
            shapes.push(self.polyline(&[(x - 0.025, 0.032), (x + 0.025, -0.018)], cross));
            shapes.push(self.ellipse(
                side * 0.122,
                0.058,
                0.028,
                0.017,
                Self::flat(colors.blush.fade(0.8)),
            ));
            let whisker = self.line(colors.outline.fade(0.55), 0.005);
            shapes.push(self.polyline(&[(side * 0.13, 0.038), (side * 0.205, 0.028)], whisker));
            shapes.push(self.polyline(&[(side * 0.128, 0.062), (side * 0.198, 0.074)], whisker));
        }
        shapes.push(self.polygon(
            &[(-0.015, 0.045), (0.015, 0.045), (0.0, 0.061)],
            Self::flat(colors.blush.mix(colors.outline, 0.3)),
        ));
        let mouth = self.line(colors.outline, 0.008);
        shapes.push(self.polyline(
            &[
                (-0.03, 0.074),
                (-0.015, 0.084),
                (0.0, 0.066),
                (0.015, 0.084),
                (0.03, 0.074),
            ],
            mouth,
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
        let colors = self.look.colors;
        let skin = colors.paw_pad.mix(colors.accent, 0.3);
        let at = (rig.hand_x, rig.hand_y);
        let back = vec![
            self.ellipse(0.0, 0.02, 0.27, 0.075, self.style(skin)),
            self.ellipse(-0.25, -0.015, 0.055, 0.045, self.style(skin)),
        ];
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
        let mut front: Vec<_> = [-0.11f32, -0.035, 0.04]
            .into_iter()
            .map(|x| self.ellipse(x, 0.045, 0.04, 0.058, self.style(skin)))
            .collect();
        front.push(self.ellipse(0.15, 0.06, 0.1, 0.05, self.style(skin)));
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
            rig.torso_alpha,
        );
        self.leg(
            PartKind::FrontLegFar,
            (rig.front_far_hx, rig.front_far_hy),
            (rig.front_far_px, rig.front_far_py),
            rig.front_alpha,
        );
        self.torso(rig);
        self.leg(
            PartKind::BackLegNear,
            (rig.back_near_hx, rig.back_near_hy),
            (rig.back_near_px, rig.back_near_py),
            rig.torso_alpha,
        );
        self.leg(
            PartKind::FrontLegNear,
            (rig.front_near_hx, rig.front_near_hy),
            (rig.front_near_px, rig.front_near_py),
            rig.front_alpha,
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

    let swing = -rig.swing * SWING_GAIN * ahead;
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
    let bounding_box = union_bounds(
        parts
            .iter()
            .filter(|p| p.alpha > 0.0)
            .filter_map(part_bounds),
    );
    PetVisualFrame {
        size_px: size,
        facing: step.facing,
        action: step.action,
        parts,
        foot_contact_x,
        bounding_box,
    }
}
