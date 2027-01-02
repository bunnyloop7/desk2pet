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
    pub(super) fn gait(
        &self,
        r: &mut Rig,
        action: ActionKind,
        phase: f32,
        variation: MotionVariant,
    ) {
        let run = action == ActionKind::Run;
        let stalk = action == ActionKind::Stalk;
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
            PetSpecies::Cat => self.cat_gait(r, action, phase, variation),
            PetSpecies::Dog => self.dog_gait(r, action, phase, variation),
            PetSpecies::Rabbit => self.rabbit_gait(r, action, phase, variation),
            PetSpecies::Fox => self.cat_gait(r, action, phase, variation),
            PetSpecies::Bear => self.dog_gait(r, action, phase, variation),
            PetSpecies::Hamster => self.hamster_gait(r, action, phase, variation),
        }
    }

    fn hamster_gait(&self, r: &mut Rig, action: ActionKind, phase: f32, variation: MotionVariant) {
        use MotionVariant::*;
        let run = action == ActionKind::Run;
        let stride = variation.stride(self.profile, action) / self.size;
        let a = TAU * phase;
        let (stance, lift) = match variation {
            ShortHop => (0.46, 0.095),
            SniffTrail => (0.64, 0.044),
            Scamper => (0.42, 0.092),
            Dash => (0.40, 0.082),
            _ if run => (0.46, 0.072),
            _ => (0.56, 0.054),
        };
        let cycle = StepCycle {
            phase,
            stride,
            stance,
        };
        let front = 0.61;
        let rear = 0.37;
        (r.front_near_px, r.front_near_py) = cycle.paw(0.0, front, lift, 0.014);
        (r.front_far_px, r.front_far_py) = cycle.paw(0.50, front - 0.022, lift, 0.014);
        (r.back_near_px, r.back_near_py) = cycle.paw(0.50, rear, lift * 0.88, -0.012);
        (r.back_far_px, r.back_far_py) = cycle.paw(0.0, rear - 0.022, lift * 0.88, -0.012);
        let bounce = if variation == ShortHop {
            0.032
        } else if run {
            0.020
        } else {
            0.013
        };
        let bob = bounce * (2.0 * a).cos();
        r.torso_y += bob;
        r.torso_rot += 0.036 * a.sin();
        r.head_y += bob * 0.85;
        match variation {
            ShortHop => {
                let hop = 0.5 + 0.5 * (2.0 * a).sin();
                r.torso_y -= 0.068 * hop;
                r.head_y -= 0.075 * hop;
                r.head_rot -= 0.14 * hop;
                r.torso_rot -= 0.15 * hop;
                r.ear_left += 0.28 * hop;
                r.ear_right -= 0.28 * hop;
            }
            SniffTrail => {
                r.head_x += 0.042;
                r.head_y += 0.066;
                r.head_rot += 0.34;
                r.torso_rot += 0.16;
                r.nose_lift = 0.016 * (3.0 * a).sin().abs();
            }
            Scamper => {
                let perk = 0.5 + 0.5 * (2.0 * a).cos();
                r.torso_y -= 0.046 * perk;
                r.head_y -= 0.056 * perk;
                r.head_x -= 0.032;
                r.head_rot -= 0.18;
                r.torso_sx *= 1.06;
                r.ear_left += 0.35 * a.sin();
                r.ear_right -= 0.35 * a.sin();
            }
            Dash => {
                r.torso_sy += 0.14;
                r.torso_sx *= 0.84;
                r.torso_y += 0.018;
                r.head_x += 0.042;
                r.head_y += 0.036;
                r.head_rot += 0.22;
                r.ear_flat += 0.75;
            }
            _ => {}
        }
        r.head_rot += 0.032 * (a - 0.4).sin();
        r.ear_left += 0.14 * a.sin();
        r.ear_right -= 0.14 * a.sin();
        let shoulder = r.torso_y + 0.048;
        let hip = r.torso_y + 0.046;
        let swing = 0.018 * a.cos();
        (r.front_near_hx, r.front_near_hy) = (0.56 + swing, shoulder);
        (r.front_far_hx, r.front_far_hy) = (0.54 - swing, shoulder);
        (r.back_near_hx, r.back_near_hy) = (0.34 - swing, hip);
        (r.back_far_hx, r.back_far_hy) = (0.32 + swing, hip);
    }

    fn cat_gait(&self, r: &mut Rig, action: ActionKind, phase: f32, variation: MotionVariant) {
        use MotionVariant::*;
        let run = action == ActionKind::Run;
        let stalk = action == ActionKind::Stalk;
        let stride = variation.stride(self.profile, action) / self.size;
        let a = TAU * phase;
        let shape = self.look.stride;
        let reach = if run { shape.run_reach } else { 0.0 };
        let lift = if run { shape.run_lift } else { shape.walk_lift };
        // Lateral sequence. The hind foot follows the print of the
        // same-side forefoot. Shoulders roll under a nearly level head.
        // The same four footfalls change order in a diagonal dash and
        // converge in pairs for the longer airborne part of a pounce.
        let (stance, offset, other, height, sweep) = match variation {
            Prowl => (0.68, 0.78, 0.50, 0.69, -0.008),
            HighStep => (0.56, 0.70, 0.50, 2.04, 0.035),
            Scamper => (0.42, 0.50, 0.50, 1.16, -0.033),
            Pounce => (0.35, 0.41, 0.044, 1.84, 0.069),
            _ if run => (0.37, 0.57, 0.105, 1.13, -0.017),
            _ if stalk => (0.69, 0.74, 0.5, 0.68, -0.017),
            _ => (0.60, 0.74, 0.5, 1.13, -0.017),
        };
        let cycle = StepCycle {
            phase,
            stride,
            stance,
        };
        let h = lift * height;
        let front = shape.front_anchor - 0.054 + reach;
        let rear = shape.back_anchor + 0.007 - reach;
        let kick = if variation == Pounce { -0.058 } else { 0.016 };
        (r.front_near_px, r.front_near_py) = cycle.paw(0.0, front, h, sweep);
        (r.front_far_px, r.front_far_py) = cycle.paw(other, front - 0.022, h, sweep);
        (r.back_near_px, r.back_near_py) = cycle.paw(offset, rear, h * 0.81, kick);
        (r.back_far_px, r.back_far_py) = cycle.paw(offset + other, rear - 0.022, h * 0.81, kick);

        let roll = (a - 0.32).sin();
        let sway = if stalk || variation == Prowl {
            0.58
        } else {
            1.0
        };
        let (pitch, bob) = match variation {
            Prowl => {
                r.torso_sx *= 0.84;
                r.head(0.646, 0.649 + 0.008 * a.cos(), 0.092);
                r.tail(0.276, 0.706, -3.37, -2.63, -1.89);
                r.wide = 0.51;
                r.ear_flat = 0.14;
                (0.061 + 0.024 * roll, 0.052 + 0.005 * (2.0 * a).cos())
            }
            HighStep => {
                r.head(0.584, 0.482, -0.154);
                r.tail(0.26, 0.699, -2.045, -1.639, -1.23);
                r.yaw = 0.46;
                (
                    -0.10 + 0.061 * roll,
                    -0.028 + 0.015 * (2.0 * a - 1.18).cos(),
                )
            }
            Scamper => {
                r.tail(0.283, 0.656, -2.86, -2.64, -1.91);
                r.ear_flat = 0.45;
                r.torso_sx *= 0.92;
                (0.056 * roll, 0.017 * (2.0 * a - 2.42).cos())
            }
            Pounce => {
                let spring = 0.5 + 0.5 * (a + 0.88).cos();
                r.torso_sy += 0.30 * spring - 0.12;
                r.head_y += 0.06 - 0.156 * spring;
                r.tail_0 += 0.29 * roll;
                r.tail_2 -= 0.43 * (a - 1.52).sin();
                r.shadow_alpha -= 0.42 * spring;
                r.shadow_w -= 0.065 * spring;
                (0.24 * (a + 0.33).cos(), 0.04 - 0.154 * spring)
            }
            _ if run => (0.143 * (a - 0.4).sin(), 0.036 * (a - 1.4).cos()),
            _ => (0.038 * roll * sway, 0.011 * (2.0 * a - 1.18).cos() * sway),
        };
        r.torso_y += bob
            - if self.design == PetLook::Ginger {
                0.026
            } else {
                0.009
            };
        r.torso_rot += pitch;
        r.torso_sx += 0.031 * roll * sway;
        if run && variation == Regular {
            r.torso_sy += 0.14 * (a + 0.09).cos();
        }
        let shoulder = r.torso_y + 0.04 + pitch * 0.14;
        let hip = r.torso_y + 0.046 - pitch * 0.14;
        let swing = 0.037 * (a + 0.6).cos();
        (r.front_near_hx, r.front_near_hy) = (0.566 + swing, shoulder - 0.019 * roll);
        (r.front_far_hx, r.front_far_hy) = (0.546 - swing, shoulder + 0.019 * roll);
        (r.back_near_hx, r.back_near_hy) = (0.33 - 0.021 * roll, hip + 0.016 * roll);
        (r.back_far_hx, r.back_far_hy) = (0.303 + 0.021 * roll, hip - 0.016 * roll);
        r.head_y += if variation == Scamper {
            bob * 0.6
        } else if run {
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

    fn dog_gait(&self, r: &mut Rig, action: ActionKind, phase: f32, variation: MotionVariant) {
        use MotionVariant::*;
        let run = action == ActionKind::Run;
        let stalk = action == ActionKind::Stalk;
        let stride = variation.stride(self.profile, action) / self.size;
        let a = TAU * phase;
        let shape = self.look.stride;
        let reach = if run { shape.run_reach } else { 0.0 };
        let lift = if run { shape.run_lift } else { shape.walk_lift };
        // The nose-down walk has four distinct beats. At speed a leading
        // foreleg breaks the symmetry, or both front paws reach together.
        let (stance, far_front, near_hind, far_hind) = match variation {
            SniffTrail => (0.66, 0.50, 0.73, 0.23),
            Prance => (0.45, 0.50, 0.50, 0.0),
            Gallop => (0.35, 0.14, 0.56, 0.44),
            PlayBound => (0.37, 0.045, 0.48, 0.52),
            _ if run => (0.39, 0.50, 0.50, 0.0),
            _ if stalk => (0.61, 0.50, 0.50, 0.0),
            _ => (0.50, 0.50, 0.50, 0.0),
        };
        let cycle = StepCycle {
            phase,
            stride,
            stance,
        };
        let short = matches!(self.design, PetLook::Corgi | PetLook::Dachshund);
        let spring = if stalk {
            0.48
        } else if short {
            0.78
        } else {
            1.0
        };
        let (height, sweep, kick) = match variation {
            SniffTrail => (0.86, -0.012, 0.02),
            Prance => (2.31, 0.061, -0.047),
            Gallop if short => (1.51, 0.048, -0.034),
            Gallop => (1.51, 0.065, -0.072),
            PlayBound => (2.18, -0.065, 0.03),
            _ => (1.59, 0.018, -0.014),
        };
        let h = lift * height * spring;
        let front = shape.front_anchor - 0.03 + reach * 0.62;
        let rear = shape.back_anchor - 0.038 - reach * 0.62
            + if short && variation == Gallop {
                0.029
            } else {
                0.0
            };
        (r.front_near_px, r.front_near_py) = cycle.paw(0.0, front, h, sweep);
        (r.front_far_px, r.front_far_py) = cycle.paw(far_front, front - 0.026, h, sweep);
        (r.back_near_px, r.back_near_py) = cycle.paw(near_hind, rear, h * 0.86, kick);
        (r.back_far_px, r.back_far_py) = cycle.paw(far_hind, rear - 0.026, h * 0.86, kick);

        let beat = 2.0 * a;
        let clearance = if short { 0.046 } else { 0.024 };
        let bob = match variation {
            SniffTrail => {
                let dip = if self.design.species() == PetSpecies::Bear {
                    0.155
                } else {
                    0.214
                };
                r.head_x += 0.037 + 0.014 * a.sin();
                r.head_y += dip + 0.021 * beat.cos() - clearance;
                r.head_rot += 0.448 + 0.068 * (beat - 0.52).sin();
                r.yaw += 0.20 * (a - 0.5).sin();
                r.torso_rot += 0.234;
                r.ear_left += 0.30 * a.sin();
                r.ear_right -= 0.21 * (a - 0.37).sin();
                0.034 + 0.012 * (beat - 2.2).cos()
            }
            Gallop | PlayBound => {
                let play = variation == PlayBound;
                let rise = 0.5 + 0.5 * (a + 0.83).cos();
                let pitch = (a - 0.24).cos() * if play { 0.23 } else { 0.14 };
                let lift = rise * if play { 0.147 } else { 0.077 };
                r.torso_rot += pitch;
                r.torso_sy += (rise - 0.5) * if play { 0.16 } else { 0.49 };
                r.head_y += pitch * 0.17 - lift - if play { 0.042 } else { 0.0 };
                r.head_rot += pitch * 0.81;
                r.ear_left += 0.59 * (a - 0.7).sin();
                r.ear_right -= 0.46 * (a - 0.86).sin();
                r.shadow_w -= lift * 0.46;
                r.shadow_alpha -= lift * 2.32;
                0.024 - lift
            }
            _ => {
                let bounce = if variation == Prance {
                    r.head_y -= 0.048;
                    r.head_rot -= 0.15;
                    r.torso_rot -= 0.10;
                    0.046
                } else if run {
                    0.037
                } else {
                    0.024
                } * spring;
                r.torso_rot += 0.046 * a.sin();
                r.torso_sx -= 0.027 * (beat - 2.3).cos();
                r.head_y += bounce * ((beat - 2.95).cos() - 0.67) - clearance * 0.58;
                r.head_rot += 0.045 * (beat - 2.72).sin() * spring;
                r.ear_left -= 0.26 * (beat - 2.06).sin() * spring;
                r.ear_right += 0.21 * (beat - 2.44).sin() * spring;
                bounce * ((beat - 2.3).cos() - 0.44)
            }
        } - clearance;
        r.torso_y += bob;
        r.tail_y += bob - 0.013 * a.sin() - (r.torso_rot - FRAC_PI_2) * 0.15;
        let swing = 0.024 * (a + 0.43).cos();
        let shoulder = r.torso_y + 0.053 + (r.torso_rot - FRAC_PI_2) * 0.16;
        let hip = r.torso_y + 0.042 - (r.torso_rot - FRAC_PI_2) * 0.16;
        (r.front_near_hx, r.front_near_hy) = (0.567 + swing, shoulder);
        (r.front_far_hx, r.front_far_hy) = (0.544 - swing, shoulder);
        (r.back_near_hx, r.back_near_hy) = (0.302 - swing, hip);
        (r.back_far_hx, r.back_far_hy) = (0.279 + swing, hip);
    }

    fn rabbit_gait(&self, r: &mut Rig, action: ActionKind, phase: f32, variation: MotionVariant) {
        use MotionVariant::*;
        let run = action == ActionKind::Run;
        let stalk = action == ActionKind::Stalk;
        let stride = variation.stride(self.profile, action) / self.size;
        let a = TAU * phase;
        // One bound per stride. Gather, push off with both hind feet,
        // fly, catch on the forefeet and bring the haunches through.
        let (power, catch, support, gather) = match variation {
            ShortHop => (0.47, 0.55, 0.52, 0.46),
            AlertHop => (1.15, 0.67, 0.38, 0.37),
            Dash => (0.81, 0.61, 0.41, 0.35),
            Binky => (1.31, 0.68, 0.37, 0.35),
            _ if run => (1.17, 0.60, 0.435, 0.39),
            _ if stalk => (0.53, 0.60, 0.435, 0.39),
            _ => (1.0, 0.60, 0.435, 0.39),
        };
        let fore = StepCycle {
            phase,
            stride,
            stance: support,
        };
        let hind = StepCycle {
            phase,
            stride,
            stance: gather,
        };
        let reach = if variation == Dash { 0.072 } else { 0.0 };
        (r.front_near_px, r.front_near_py) =
            fore.paw(catch, 0.636, 0.177 * power, 0.046 * power + reach);
        (r.front_far_px, r.front_far_py) =
            fore.paw(catch + 0.035, 0.679, 0.171 * power, 0.034 * power + reach);
        let kick = -(0.19 * power + reach) * ((0.752 - phase) / 0.335).clamp(0.0, 1.25);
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
        match variation {
            ShortHop => {
                r.head_y += 0.061 - 0.014 * a.sin();
                r.head_rot += 0.128;
                r.ear_right += 0.23 * (a - 1.2).sin();
            }
            AlertHop => {
                let listen = pulse(phase, 0.57, 0.84, 1.0);
                r.head_y -= 0.070 * listen;
                r.head_x -= 0.05 * listen;
                r.head_rot -= 0.25 * listen;
                r.ear_left += 0.29 * listen;
                r.ear_right -= 0.16 * listen;
                r.wide = 0.72 * listen;
                r.torso_rot -= 0.21 * listen;
            }
            Dash => {
                r.torso_sy += 0.30 * push;
                r.torso_sx -= 0.18 * push;
                r.head_y += 0.073;
                r.ear_flat += 0.41;
                r.ear_left -= 0.37;
                r.ear_right -= 0.35;
            }
            Binky => {
                // The hind feet separate only in flight and meet again before landing.
                let twist = pulse(phase, 0.23, 0.44, 0.68);
                let flick = pulse(phase, 0.34, 0.55, 0.74);
                r.torso_rot -= 0.37 * twist;
                r.head_rot += 0.46 * twist - 0.34 * flick;
                r.head_x -= 0.051 * twist;
                r.yaw -= 1.07 * twist;
                r.back_near_py -= 0.091 * twist;
                r.back_far_px += 0.175 * twist;
                r.front_near_px -= 0.118 * twist;
                r.ear_left -= 0.52 * flick;
                r.ear_right += 0.68 * twist;
                r.happy = twist;
                r.eye_open = 1.0 - twist;
            }
            _ => {}
        }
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
