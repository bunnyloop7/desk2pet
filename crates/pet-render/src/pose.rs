use std::f32::consts::{FRAC_PI_2, PI, TAU};

use pet_core::{
    ActionKind, BodyProfile, Facing, MotionVariant, PetConfig, PetSpecies, Point, StepOutput, Turn,
};

use crate::palette::{Color, Palette, PetAppearance};
use crate::PetLook;

mod anatomy;
mod coat;
mod gait;
mod gesture;
mod head;
mod reaction;
use crate::raster::{part_bounds, union_bounds};
use crate::scene::{PartKind, PartTransform, PetVisualFrame, ShapePrimitive, Style};

const GROUND: f32 = 0.920;
const DEFAULT_STRETCH: f32 = 1.35;
const SWING_GAIN: f32 = 0.25;
const RIM_WIDTH: f32 = 0.021;
const TAIL_MARGIN: f32 = RIM_WIDTH + 0.005;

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
        head_x, head_y, head_scale, yaw, ear_flat, nose_lift, paired_paws,
        front_near_hx, front_near_hy, front_near_px, front_near_py,
        front_far_hx, front_far_hy, front_far_px, front_far_py,
        back_near_hx, back_near_hy, back_near_px, back_near_py,
        back_far_hx, back_far_hy, back_far_px, back_far_py,
        front_alpha, travel, tail_x, tail_y, puff, curl,
        eye_open, happy, wide, dizzy, gape, fore_pad, hind_pad, hind_alpha,
        hand_alpha, hand_x, hand_y, hand_pinch, hand_underarms, hand_cradle, hand_tilt,
        blush_boost,
        shadow_alpha, shadow_x, shadow_w,
        swing, lower_swing, head_counter, pivot_x, pivot_y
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
    r.front_near(0.583, 0.738, 0.596, GROUND);
    r.front_far(0.572, 0.76, 0.706, 0.899);
    r.back_near(0.304, 0.803, 0.289, GROUND);
    r.back_far(0.354, 0.76, 0.385, 0.901);
    r.tail(0.247, 0.697, -2.33, -1.746, -1.153);
    r
}

fn sitting() -> Rig {
    let mut r = standing();
    r.torso(0.477, 0.764, 0.08, 1.134, 1.04);
    r.head(0.51, 0.515, -0.038);
    r.head_scale = 1.098;
    r.front_near(0.523, 0.795, 0.541, GROUND);
    r.front_far(0.625, 0.78, 0.666, 0.918);
    r.back_near(0.365, 0.851, 0.374, 0.920);
    r.back_far(0.412, 0.850, 0.446, 0.91);
    r.tail(0.390, 0.808, 2.69, -2.64, -1.518);
    r.yaw = 0.15;
    r
}

fn scruff() -> Rig {
    let mut r = standing();
    r.airborne(0.5, 0.22);
    r.hands(0.50, 0.26);
    r.hand_pinch = 1.0;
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

struct Posing<'a> {
    design: PetLook,
    step: &'a StepOutput,
    look: &'a PetAppearance,
    profile: BodyProfile,
    size: f32,
}

impl Posing<'_> {
    fn pose(&self, action: ActionKind, phase: f32, variation: MotionVariant) -> Rig {
        use ActionKind::*;
        let phase = if phase.is_finite() {
            phase.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let takeoff = variation.takeoff(self.design.species());
        let progress = phase;
        let phase = ((phase - takeoff) / (1.0 - takeoff)).max(0.0);
        let wave = (TAU * phase).sin();
        let bump = (PI * phase).sin().max(0.0);
        let mut r = standing();
        match action {
            Walk | Run | Stalk => self.gait(&mut r, action, phase, variation),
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
                self.leap(&mut r, phase);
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
                if variation == MotionVariant::Traverse {
                    // Six alternating grips. The supporting paw stays fixed in screen space.
                    let grip = |t: f32| {
                        let t = t.fract();
                        let slide = 0.1 - 0.4 * t.min(1.0 - t);
                        let lift = if t > 0.5 {
                            -(t * TAU).sin() * 0.075
                        } else {
                            0.0
                        };
                        (slide, lift)
                    };
                    let (dx, dy) = grip(phase * 3.0);
                    let (fx, fy) = grip(phase * 3.0 + 0.5);
                    r.head_y += 0.075;
                    r.head_scale *= 0.92;
                    r.front_near(0.65, 0.55, 0.811 + dx, 0.12 + dy);
                    r.front_far(0.35, 0.55, 0.189 + fx, 0.12 + fy);
                    r.head_rot = (phase * TAU * 3.0).sin() * 0.08;
                    r.torso_y += 0.023 * (phase * TAU * 6.0).sin();
                }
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
                let lift = self.look.body.torso_rx * breath;
                r.torso(0.411, 0.748 - lift, FRAC_PI_2, 1.18 + breath, 1.39);
                r.hind_alpha = 0.0;
                r.head(0.610, 0.756 - lift * 0.31, 0.145);
                r.front_near(0.564, 0.881, 0.719, 0.916);
                r.front_far(0.588, 0.868, 0.806, 0.904);
                r.back_near(0.36, 0.86, 0.46, GROUND);
                r.back_far(0.40, 0.85, 0.50, 0.91);
                r.tail(0.216, 0.751, 1.41, 0.11, -0.04);
                r.curl = 1.0;
                (r.eye_open, r.happy, r.yaw) = (0.0, -1.0, 0.1);
                r.shadow_w = 0.355;
            }
            Stretch => r = self.stretch(phase),
            LookAt => {
                r = sitting();
                r.head_rot = -0.255;
                r.head_x += 0.038;
                r.head_y -= 0.021;
                r.ear_right += 0.13;
                (r.yaw, r.wide) = (0.7, 0.4);
                r.tail_2 += 0.3 * wave;
            }
            PawTap => r = self.paw_tap(phase),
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
                r.hands(0.50, 0.58);
                r.hand_alpha = 0.68;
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
                r.hand_cradle = 1.0;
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
            Stretch if self.design.species() == PetSpecies::Dog => bump,
            Run | Fly => 0.72,
            _ => 0.0,
        };
        if let Some(hold) = self.step.hold.filter(|_| action.is_held()) {
            let ahead = facing_sign(self.step.facing);
            let swing = finite(hold.swing_angle).clamp(-1.2, 1.2) * ahead;
            let lower = if hold.lower_swing == 0.0 {
                swing
            } else {
                finite(hold.lower_swing).clamp(-1.35, 1.35) * ahead
            };
            let head_counter = finite(hold.head_tilt).clamp(-0.55, 0.55) * ahead;
            let bob = finite(hold.vertical_bob).clamp(-0.25, 0.25) * 0.036;
            let approach = finite(hold.approach_ledge).clamp(0.0, 1.0);
            r.swing = swing;
            r.lower_swing = lower;
            r.head_counter = head_counter;
            r.hand_tilt = finite(hold.hand_tilt).clamp(-0.38, 0.38) * ahead;
            let lag = finite(hold.limb_lag).clamp(-1.0, 1.0) * 0.044;
            r.torso_y += bob;
            r.head_y += bob * 0.65;
            r.back_near_px += lag * ahead;
            r.back_far_px += lag * ahead * 0.82;
            r.back_near_py = (r.back_near_py + bob * 1.1 + 0.042 * approach).min(0.916);
            r.back_far_py = (r.back_far_py + bob * 1.0 + 0.036 * approach).min(0.916);
            r.front_near_py = (r.front_near_py + bob * 0.6 + 0.032 * approach).min(0.90);
            r.front_far_py = (r.front_far_py + bob * 0.6 + 0.026 * approach).min(0.90);
            r.ear_left += lower * 0.14;
            r.ear_right -= lower * 0.11;
            r.tail_1 += (lower - swing) * 0.35;
            r.tail_2 += (lower - swing) * 0.65;
        }
        self.anatomy(&mut r, action, phase, variation);
        if action == Jump && takeoff > 0.0 && progress < takeoff + 0.14 {
            let mut gather = self.pose(Stand, 0.0, MotionVariant::Regular);
            let weight = smoothstep((progress / takeoff).clamp(0.0, 1.0));
            let (compression, lift) = match self.design.species() {
                PetSpecies::Cat => (0.073, 0.0),
                PetSpecies::Dog => (0.032, 0.089),
                PetSpecies::Rabbit => (0.058, 0.013),
                PetSpecies::Fox => (0.068, 0.024),
                PetSpecies::Bear => (0.044, 0.052),
                PetSpecies::Hamster => (0.062, 0.018),
            };
            gather.torso_sx -= weight * 0.16;
            gather.torso_y += weight * compression;
            gather.head_y += weight * (compression - lift);
            gather.head_rot -= weight * 0.15;
            gather.head_x -= weight * 0.025;
            gather.front_near_py -= weight * lift;
            gather.front_far_py -= weight * lift * 0.75;
            gather.ear_flat += weight * 0.43;
            gather.tail_1 += weight * 0.33;
            let release = smoothstep(((progress - takeoff + 0.06) / 0.20).clamp(0.0, 1.0));
            r = gather.blend(&r, release);
        }
        if matches!(action, Stand | Sit) {
            self.gesture(&mut r, variation, phase);
        }
        r
    }

    fn armpits(&self, r: &mut Rig) {
        let stretch = self
            .step
            .hold
            .map_or(DEFAULT_STRETCH.min(self.profile.max_stretch), |h| {
                finite(h.stretch).clamp(1.0, self.profile.max_stretch)
            });
        let half = self.look.body.torso_ry * stretch;
        let bottom = 0.31 + 2.0 * half;
        r.airborne(0.5, 0.42);
        r.hands(0.50, 0.525);
        r.hand_underarms = 1.0;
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
    design: PetLook,
    colors: Palette,
    look: &'a PetAppearance,
    eyes: Point,
    pitch: f32,
    tail_projection: f32,
    emote: pet_core::Emote,
    size: f32,
    parts: Vec<PartTransform>,
}

impl Painter<'_> {
    fn style(&self, fill: Color) -> Style {
        Style {
            fill: Some(fill),
            stroke: Some(self.colors.outline),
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
        const CURVE_SAMPLES: usize = 9;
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

    fn hands(&mut self, rig: &Rig) {
        let c = self.colors;
        let skin = Color::rgb(0xffdbc7);
        let warm = skin.mix(Color::rgb(0xf4b29c), 0.24);
        let shadow = skin.mix(c.paw_pad, 0.31);
        let at = (rig.hand_x, rig.hand_y);
        let tilt = rig.hand_tilt * 0.68;
        let crease = self.line(c.outline.mix(skin, 0.28), 0.0085);
        let (back, front) = if rig.hand_pinch >= 0.5 {
            let back = vec![self.curve(
                (-0.11, -0.045),
                &[
                    [-0.08, -0.105, 0.03, -0.102],
                    [0.12, -0.095, 0.145, -0.02],
                    [0.13, 0.055, 0.045, 0.062],
                    [-0.07, 0.062, -0.11, -0.045],
                ],
                self.style(shadow),
            )];
            let front = vec![
                self.curve(
                    (-0.085, -0.028),
                    &[
                        [-0.05, -0.082, 0.035, -0.074],
                        [0.095, -0.065, 0.118, -0.008],
                        [0.105, 0.042, 0.042, 0.048],
                        [-0.015, 0.054, -0.052, 0.028],
                        [-0.095, 0.008, -0.085, -0.028],
                    ],
                    self.style(skin),
                ),
                self.arc_line((-0.022, -0.045), &[[-0.014, -0.006, 0.008, 0.025]], crease),
                self.arc_line((0.038, -0.042), &[[0.044, -0.004, 0.055, 0.024]], crease),
            ];
            (back, front)
        } else if rig.hand_underarms >= 0.5 {
            let back = vec![self.curve(
                (-0.225, -0.028),
                &[
                    [-0.25, -0.085, -0.145, -0.082],
                    [0.0, -0.096, 0.145, -0.082],
                    [0.25, -0.085, 0.225, -0.028],
                    [0.24, 0.055, 0.14, 0.072],
                    [0.0, 0.09, -0.14, 0.072],
                    [-0.24, 0.055, -0.225, -0.028],
                ],
                self.style(shadow),
            )];
            let mut front = Vec::with_capacity(6);
            for side in [-1.0_f32, 1.0] {
                front.push(self.curve(
                    (side * 0.195, -0.035),
                    &[
                        [side * 0.125, -0.068, side * 0.088, -0.015],
                        [side * 0.076, 0.035, side * 0.118, 0.066],
                        [side * 0.175, 0.084, side * 0.22, 0.038],
                        [side * 0.238, 0.002, side * 0.195, -0.035],
                    ],
                    self.style(skin),
                ));
                front.push(self.arc_line(
                    (side * 0.145, -0.012),
                    &[[side * 0.128, 0.018, side * 0.136, 0.044]],
                    crease,
                ));
            }
            (back, front)
        } else if rig.hand_cradle >= 0.5 {
            let back = vec![self.curve(
                (-0.215, 0.012),
                &[
                    [-0.275, -0.032, -0.225, -0.078],
                    [-0.12, -0.102, 0.12, -0.098],
                    [0.245, -0.065, 0.235, 0.018],
                    [0.215, 0.095, 0.06, 0.124],
                    [-0.085, 0.132, -0.195, 0.072],
                    [-0.23, 0.045, -0.215, 0.012],
                ],
                self.style(shadow),
            )];
            let front = vec![
                self.curve(
                    (-0.175, 0.034),
                    &[
                        [-0.168, -0.012, -0.108, 0.018],
                        [-0.086, -0.018, -0.035, 0.012],
                        [-0.008, -0.025, 0.048, 0.018],
                        [0.082, 0.022, 0.135, -0.026],
                        [0.195, -0.022, 0.192, 0.038],
                        [0.186, 0.098, 0.088, 0.126],
                        [-0.018, 0.146, -0.132, 0.104],
                        [-0.182, 0.082, -0.175, 0.034],
                    ],
                    self.style(skin),
                ),
                self.ellipse(0.0, 0.088, 0.11, 0.026, Self::flat(warm.fade(0.45))),
                self.arc_line((-0.108, 0.020), &[[-0.096, 0.048, -0.074, 0.062]], crease),
                self.arc_line((-0.035, 0.014), &[[-0.026, 0.042, -0.004, 0.056]], crease),
                self.arc_line((0.052, 0.020), &[[0.042, 0.046, 0.032, 0.066]], crease),
            ];
            (back, front)
        } else {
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
            (back, front)
        };
        self.add(
            PartKind::BackHand,
            at,
            tilt,
            (1.0, 1.0),
            rig.hand_alpha,
            back,
        );
        if rig.hand_alpha <= 0.0 {
            return;
        }
        self.add(
            PartKind::FrontHand,
            at,
            tilt,
            (1.0, 1.0),
            rig.hand_alpha,
            front,
        );
    }

    fn backdrop(&mut self, rig: &Rig, facing: Facing) {
        let c = self.colors;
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
            if part.alpha <= 0.0 || matches!(part.kind, TailMid | TailTip | FaceOverlay) {
                continue;
            }
            if matches!(part.kind, EarLeft | EarRight) && self.design.species() == PetSpecies::Cat {
                continue;
            }
            let contours = match part.kind {
                Torso => 2,
                _ => 1,
            };
            for shape in part.shapes.iter().take(contours) {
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
                if matches!(
                    self.design,
                    PetLook::Snow
                        | PetLook::Calico
                        | PetLook::Panda
                        | PetLook::Polar
                        | PetLook::Pearl
                ) {
                    shapes.push(ShapePrimitive::Polyline {
                        points: points.clone(),
                        style: self.line(
                            Color::rgb(0x86615c).fade(0.34 * part.alpha),
                            2.0 * RIM_WIDTH + 0.010,
                        ),
                    });
                }
                shapes.push(ShapePrimitive::Polyline {
                    points,
                    style: Style {
                        fill: None,
                        stroke: Some(Color::rgb(0xfffcf6).fade(part.alpha)),
                        stroke_width: base + 2.0 * border,
                    },
                });
            }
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
            rig.travel,
        );
        self.leg(
            PartKind::FrontLegFar,
            (rig.front_far_hx, rig.front_far_hy),
            (rig.front_far_px, rig.front_far_py),
            rig.front_alpha,
            rig.fore_pad * rig.hind_pad.max(rig.paired_paws),
            rig.travel,
        );
        self.torso(rig);
        self.leg(
            PartKind::BackLegNear,
            (rig.back_near_hx, rig.back_near_hy),
            (rig.back_near_px, rig.back_near_py),
            rig.torso_alpha * rig.hind_alpha,
            rig.hind_pad,
            rig.travel,
        );
        self.leg(
            PartKind::FrontLegNear,
            (rig.front_near_hx, rig.front_near_hy),
            (rig.front_near_px, rig.front_near_py),
            rig.front_alpha,
            rig.fore_pad,
            rig.travel,
        );
        if rig.fore_pad > rig.hind_pad {
            for paw in &mut self.parts {
                if paw.kind == PartKind::FrontLegNear
                    || (rig.paired_paws > 0.18 && paw.kind == PartKind::FrontLegFar)
                {
                    paw.z_index = PartKind::FaceOverlay as i32 + i32::from(rig.paired_paws > 0.18);
                }
            }
        }
        self.head(rig);
        self.parts.sort_by_key(|p| p.z_index);
    }
}

pub fn build_frame(
    step: &StepOutput,
    config: &PetConfig,
    appearance: &PetAppearance,
) -> PetVisualFrame {
    build_frame_with_look(step, config, appearance, None)
}

pub fn build_frame_with_look(
    step: &StepOutput,
    config: &PetConfig,
    appearance: &PetAppearance,
    selected: Option<PetLook>,
) -> PetVisualFrame {
    let design = PetLook::resolve(config.species, selected);
    let size = if config.size_px.is_finite() && config.size_px > 0.0 {
        config.size_px
    } else {
        PetConfig::default().size_px
    };
    let posing = Posing {
        design,
        step,
        look: appearance,
        profile: config.species.body_profile(size),
        size,
    };
    let mut rig = posing.pose(step.action, step.phase, step.overlay.variation);
    let blend = step.blend.filter(|b| b.weight() < 1.0);
    if let Some(blend) = blend {
        let from = posing.pose(
            blend.from_action,
            blend.from_phase,
            step.overlay.from_variation,
        );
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
    // Feet follow the ledge exactly. The upper body trails it, with a
    // stronger response in loose ears and a counterbalancing tail.
    let sway = overlay.support_lag.x * ahead;
    let bob = overlay.support_lag.y;
    let loose = match design.species() {
        PetSpecies::Dog => 0.50,
        PetSpecies::Rabbit => 0.36,
        PetSpecies::Cat => 0.14,
        PetSpecies::Fox => 0.28,
        PetSpecies::Bear => 0.16,
        PetSpecies::Hamster => 0.22,
    };
    rig.head_x += 0.044 * sway;
    rig.head_y += 0.024 * bob;
    rig.head_rot += 0.127 * sway;
    rig.torso_rot += 0.084 * sway;
    rig.torso_x += 0.018 * sway;
    rig.ear_left += loose * (sway - 0.32 * bob);
    rig.ear_right += loose * (sway + 0.32 * bob);
    rig.tail_2 -= 0.49 * sway - 0.22 * bob;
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
    let sec = overlay.secondary;
    if !step.action.is_held() && sec.squash.abs() > 0.001 {
        let sq = finite(sec.squash).clamp(-0.22, 0.22);
        rig.torso_sx *= 1.0 - sq * 0.28;
        rig.torso_sy *= 1.0 + sq * 0.34;
        rig.torso_y += sq * 0.024;
        rig.head_y += sq * 0.030;
    }
    rig.ear_left += finite(sec.ear_bounce).clamp(-0.85, 0.85) * 0.20;
    rig.ear_right -= finite(sec.ear_bounce).clamp(-0.85, 0.85) * 0.18;
    rig.tail_1 += finite(sec.tail_follow).clamp(-0.90, 0.90) * 0.18;
    rig.tail_2 += finite(sec.tail_follow).clamp(-0.90, 0.90) * 0.34;
    rig.blush_boost = finite(sec.blush).clamp(0.0, 1.0);

    let mut painter = Painter {
        design,
        colors: design.colors(appearance.colors),
        look: appearance,
        eyes: Point::new(tracking.eyes.x * ahead, tracking.eyes.y),
        pitch: look.y,
        tail_projection: tracking.turn.map_or(1.0, |t| t.tail * ahead),
        emote: sec.emote,
        size,
        parts: Vec::with_capacity(15),
    };
    painter.paint(&rig);

    let swing = -rig.swing * SWING_GAIN;
    let lower_swing = -rig.lower_swing * SWING_GAIN;
    let head_swing = -rig.swing * (SWING_GAIN * 0.70) + rig.head_counter * 0.15;
    let pivot = (rig.pivot_x * size, rig.pivot_y * size);
    for part in &mut painter.parts {
        let angle = match part.kind {
            PartKind::Shadow | PartKind::BackHand | PartKind::FrontHand => 0.0,
            PartKind::Head | PartKind::EarLeft | PartKind::EarRight | PartKind::FaceOverlay => {
                head_swing
            }
            PartKind::BackLegNear
            | PartKind::BackLegFar
            | PartKind::TailBase
            | PartKind::TailMid
            | PartKind::TailTip => lower_swing,
            _ => swing,
        };
        if angle != 0.0 {
            let (dx, dy) = rotate(part.x - pivot.0, part.y - pivot.1, angle);
            (part.x, part.y) = (pivot.0 + dx, pivot.1 + dy);
            part.rotation_rad += angle;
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
    let foot_contact_x = if grounded && blend.is_none() && tracking.turn.is_none() {
        [
            (rig.front_near_px, rig.front_near_py),
            (rig.front_far_px, rig.front_far_py),
            (rig.back_near_px, rig.back_near_py),
            (rig.back_far_px, rig.back_far_py),
        ]
        .into_iter()
        .find(|&(_, y)| y == GROUND)
        .map(|(x, _)| match facing {
            Facing::Right => x * size,
            Facing::Left => size - x * size,
        })
    } else {
        None
    };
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
