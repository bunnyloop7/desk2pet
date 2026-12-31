use super::*;

/// A stride is measured in ground distance. During stance the paw moves exactly
/// opposite the body. At both ends of the swing the added velocity is zero.
#[derive(Clone, Copy)]
struct StepCycle {
    phase: f32,
    stride: f32,
    stance: f32,
}

impl StepCycle {
    fn paw(self, strike: f32, anchor: f32, lift: f32, sweep: f32) -> (f32, f32) {
        let t = (self.phase - strike).rem_euclid(1.0);
        let u = ((t - self.stance) / (1.0 - self.stance)).max(0.0);
        let up = (4.0 * u * (1.0 - u)).powi(2);
        let x = anchor + self.stride * (0.5 * self.stance - t + smoothstep(u));
        (x + sweep * up, GROUND - lift * up)
    }
}

impl Posing<'_> {
    pub(super) fn gait(&self, r: &mut Rig, action: ActionKind, phase: f32) {
        let stride = self.profile.stride_for(action) / self.size;
        let shape = self.look.stride;
        let run = action == ActionKind::Run;
        let stalk = action == ActionKind::Stalk;
        let a = TAU * phase;
        let reach = if run { shape.run_reach } else { 0.0 };
        let lift = if run { shape.run_lift } else { shape.walk_lift };
        r.travel = 1.0;
        r.yaw = if run { 0.784 } else { 0.68 };
        if stalk {
            r.torso(0.45, 0.76, FRAC_PI_2, 0.8, 1.35);
            r.head(0.642, 0.672, 0.045);
            r.tail(0.28, 0.712, -2.8, -2.24, -1.54);
            (r.wide, r.ear_flat) = (0.8, 0.15);
        } else if run {
            r.torso(0.45, 0.696, FRAC_PI_2, 0.93, 1.42);
            r.head(0.642, 0.557, 0.064);
            r.tail(0.297, 0.655, -2.33, -2.32, -1.83);
            r.ear_flat = 0.30;
        }

        match self.design.species() {
            PetSpecies::Cat => {
                // Lateral sequence. The hind foot follows the print of the
                // same-side forefoot. Shoulders roll under a nearly level head.
                let cycle = StepCycle {
                    phase,
                    stride,
                    stance: if run {
                        0.37
                    } else if stalk {
                        0.69
                    } else {
                        0.60
                    },
                };
                let offset = if run { 0.57 } else { 0.74 };
                let other = if run { 0.105 } else { 0.5 };
                let h = lift * if stalk { 0.68 } else { 1.13 };
                let front = shape.front_anchor - 0.054 + reach;
                let rear = shape.back_anchor + 0.007 - reach;
                (r.front_near_px, r.front_near_py) = cycle.paw(0.0, front, h, -0.017);
                (r.front_far_px, r.front_far_py) = cycle.paw(other, front - 0.022, h, -0.017);
                (r.back_near_px, r.back_near_py) = cycle.paw(offset, rear, h * 0.81, 0.016);
                (r.back_far_px, r.back_far_py) =
                    cycle.paw(offset + other, rear - 0.022, h * 0.81, 0.016);

                let roll = (a - 0.32).sin();
                let sway = if stalk { 0.58 } else { 1.0 };
                let pitch = if run {
                    0.143 * (a - 0.4).sin()
                } else {
                    0.038 * roll * sway
                };
                let bob = if run {
                    0.036 * (a - 1.4).cos()
                } else {
                    0.011 * (2.0 * a - 1.18).cos() * sway
                };
                r.torso_y += bob
                    - if self.design == PetLook::Ginger {
                        0.026
                    } else {
                        0.009
                    };
                r.torso_rot += pitch;
                r.torso_sx += 0.031 * roll * sway;
                if run {
                    r.torso_sy += 0.14 * (a + 0.09).cos();
                }
                let shoulder = r.torso_y + 0.04 + pitch * 0.14;
                let hip = r.torso_y + 0.046 - pitch * 0.14;
                let swing = 0.037 * (a + 0.6).cos();
                (r.front_near_hx, r.front_near_hy) = (0.566 + swing, shoulder - 0.019 * roll);
                (r.front_far_hx, r.front_far_hy) = (0.546 - swing, shoulder + 0.019 * roll);
                (r.back_near_hx, r.back_near_hy) = (0.33 - 0.021 * roll, hip + 0.016 * roll);
                (r.back_far_hx, r.back_far_hy) = (0.303 + 0.021 * roll, hip - 0.016 * roll);
                r.head_y += if run {
                    0.024 * (a - 1.7).cos()
                } else {
                    0.005 * (2.0 * a - 1.92).cos()
                };
                r.head_rot += 0.026 * (a - 0.62).sin() + pitch * 0.21;
                r.yaw += 0.029 * roll;
                r.ear_right += 0.073 * (a - 0.88).sin();
                r.ear_left -= 0.064 * (a - 1.36).sin();
                r.tail_y += bob - pitch * 0.17;
                r.tail_0 += 0.076 * roll;
                r.tail_1 += 0.124 * (a - 1.19).sin();
                r.tail_2 += 0.25 * (a - 2.08).sin();
            }
            PetSpecies::Dog => {
                // Diagonal pairs load and release together in a light trot.
                let cycle = StepCycle {
                    phase,
                    stride,
                    stance: if run {
                        0.39
                    } else if stalk {
                        0.61
                    } else {
                        0.50
                    },
                };
                let short = matches!(self.design, PetLook::Corgi | PetLook::Dachshund);
                let spring = if stalk {
                    0.48
                } else if short {
                    0.78
                } else {
                    1.0
                };
                let h = lift * 1.59 * spring;
                let front = shape.front_anchor - 0.03 + reach * 0.62;
                let rear = shape.back_anchor - 0.038 - reach * 0.62;
                (r.front_near_px, r.front_near_py) = cycle.paw(0.0, front, h, 0.018);
                (r.front_far_px, r.front_far_py) = cycle.paw(0.5, front - 0.026, h, 0.018);
                (r.back_near_px, r.back_near_py) = cycle.paw(0.5, rear, h * 0.86, -0.014);
                (r.back_far_px, r.back_far_py) = cycle.paw(0.0, rear - 0.026, h * 0.86, -0.014);

                let beat = 2.0 * a;
                let bounce = if run { 0.037 } else { 0.024 } * spring;
                let clearance = if short { 0.046 } else { 0.024 };
                let bob = bounce * ((beat - 2.3).cos() - 0.44) - clearance;
                r.torso_y += bob;
                r.torso_rot += 0.046 * a.sin();
                r.torso_sx -= 0.027 * (beat - 2.3).cos();
                r.head_y += bounce * ((beat - 2.95).cos() - 0.67) - clearance * 0.58;
                r.head_rot += 0.045 * (beat - 2.72).sin() * spring;
                r.tail_y += bob - 0.013 * a.sin();
                r.ear_left -= 0.26 * (beat - 2.06).sin() * spring;
                r.ear_right += 0.21 * (beat - 2.44).sin() * spring;
                let swing = 0.024 * (a + 0.43).cos();
                let shoulder = r.torso_y + 0.053;
                let hip = r.torso_y + 0.042;
                (r.front_near_hx, r.front_near_hy) = (0.567 + swing, shoulder);
                (r.front_far_hx, r.front_far_hy) = (0.544 - swing, shoulder);
                (r.back_near_hx, r.back_near_hy) = (0.302 - swing, hip);
                (r.back_far_hx, r.back_far_hy) = (0.279 + swing, hip);
            }
            PetSpecies::Rabbit => {
                // One bound per stride. Gather, push off with both hind feet,
                // fly, catch on the forefeet and bring the haunches through.
                let power = if run {
                    1.17
                } else if stalk {
                    0.53
                } else {
                    1.0
                };
                let fore = StepCycle {
                    phase,
                    stride,
                    stance: 0.435,
                };
                let hind = StepCycle {
                    phase,
                    stride,
                    stance: 0.39,
                };
                (r.front_near_px, r.front_near_py) =
                    fore.paw(0.60, 0.636, 0.177 * power, 0.046 * power);
                (r.front_far_px, r.front_far_py) =
                    fore.paw(0.635, 0.679, 0.171 * power, 0.034 * power);
                let kick = -0.19 * power * ((0.752 - phase) / 0.335).clamp(0.0, 1.25);
                (r.back_near_px, r.back_near_py) = hind.paw(0.87, 0.408, 0.19 * power, kick);
                (r.back_far_px, r.back_far_py) = hind.paw(0.87, 0.365, 0.19 * power, kick);

                let push = (PI * ((phase - 0.041) / 0.76).clamp(0.0, 1.0))
                    .sin()
                    .powi(2);
                let rise = push * power;
                let tilt = -(a - 0.05).sin() * power;
                // The body rocks back over the hind legs before thrusting
                // forward. Grounded paws remain locked to the travel path.
                let rock = -0.024 * (a + 0.18).sin() * power;
                let tuck = 1.0 - push;
                let base = if stalk { 0.755 } else { 0.726 };
                r.torso(
                    0.438 + rock,
                    base + 0.016 * tuck - 0.144 * rise,
                    FRAC_PI_2 + 0.235 * tilt,
                    1.05 - 0.143 * rise,
                    1.23 + 0.41 * rise,
                );
                r.head(
                    0.619 + 0.055 * rise + rock,
                    base - 0.184 + 0.021 * tuck - 0.121 * rise + 0.042 * tilt,
                    -0.038 + 0.12 * tilt,
                );
                r.yaw += 0.071 * rise;
                let hip = r.torso_y + 0.032 - 0.041 * tilt;
                let shoulder = r.torso_y + 0.037 + 0.044 * tilt;
                (r.back_near_hx, r.back_near_hy) = (0.365 - 0.074 * rise + rock, hip);
                (r.back_far_hx, r.back_far_hy) = (0.325 - 0.074 * rise + rock, hip);
                (r.front_near_hx, r.front_near_hy) = (0.559 + 0.045 * rise + rock, shoulder);
                (r.front_far_hx, r.front_far_hy) = (0.586 + 0.045 * rise + rock, shoulder);
                r.tail_x = 0.24 - 0.021 * rise + rock;
                r.tail_y = hip - 0.088 - 0.026 * (a - 1.02).sin();
                r.shadow_alpha = 1.0 - 0.54 * rise;
                r.shadow_w = 0.306 - 0.061 * rise;
                let lag = (a - 1.73).sin();
                if self.design == PetLook::Lop {
                    r.ear_left -= 0.40 * lag;
                    r.ear_right += 0.27 * lag;
                } else {
                    r.ear_left -= 0.86 * rise + 0.21 * lag;
                    r.ear_right -= 0.68 * rise + 0.17 * (a - 1.52).sin();
                }
            }
        }
    }
}
