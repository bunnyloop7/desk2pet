use super::*;

impl Posing<'_> {
    pub(super) fn anatomy(&self, r: &mut Rig, action: ActionKind, phase: f32) {
        use ActionKind::*;
        if action == Splat {
            r.front_near_px -= 0.022;
            r.back_near_px += 0.022;
        }
        match self.design.species() {
            PetSpecies::Dog => self.dog(r, action, phase),
            PetSpecies::Rabbit => self.rabbit(r, action, phase),
            PetSpecies::Cat => {
                if matches!(
                    action,
                    Stand | Walk | Run | Stalk | Jump | Fly | Startle | Land
                ) {
                    r.head_x += 0.037;
                    r.head_y -= 0.022;
                    r.torso_y -= 0.028;
                    r.torso_sx *= 0.915;
                    r.head_scale *= 0.935;
                    r.yaw *= if action == Run { 1.26 } else { 1.145 };
                } else if matches!(action, Sit | LookAt | PawTap | DangleLegs) {
                    r.head_y -= if action == DangleLegs { 0.0 } else { 0.028 };
                    r.head_x += 0.019;
                    r.torso_y -= 0.037;
                    r.torso_sy *= 1.21;
                    r.head_scale *= 0.93;
                }
                if matches!(action, HoldScruff | Squirm | GrabStart | Climb | Hang) {
                    r.head_scale *= 0.93;
                    r.head_y += 0.017;
                }
                if action == Sleep {
                    r.ear_flat += 0.18;
                    r.front_far_px -= 0.067;
                }
                if matches!(action, Stand | Walk) {
                    let u = phase * TAU;
                    r.tail_0 -= 0.170;
                    r.tail_1 += 0.082;
                    r.tail_2 += 0.12 - 0.21 * (u - 1.2).cos();
                }
                let upright = matches!(action, Stand | Walk | Run | Stalk | Sit | LookAt | PawTap);
                match self.design {
                    PetLook::Ginger if upright => {
                        r.torso_sx *= 1.09;
                        r.torso_y += if action.is_stride_locked() || action == Stand {
                            0.011
                        } else {
                            -0.004
                        };
                        r.head_y += 0.036;
                        r.head_rot += 0.043;
                        r.tail_1 -= 0.12;
                        r.tail_2 += 0.55;
                    }
                    PetLook::Calico if upright => {
                        r.torso_sx *= 0.938;
                        r.head_y -= 0.019;
                        r.head_rot -= 0.087;
                        r.tail_0 -= 0.222;
                        r.tail_1 -= 0.207;
                        r.tail_2 -= 0.51;
                    }
                    _ => {}
                }
            }
        }
    }

    fn dog(&self, r: &mut Rig, action: ActionKind, phase: f32) {
        use ActionKind::*;
        let long = self.design == PetLook::Dachshund;
        let corgi = self.design == PetLook::Corgi;
        let angle = TAU * phase;
        let walk = action.is_stride_locked();
        let wag = if walk {
            angle.sin()
        } else {
            (angle * 3.0).sin()
        };
        let beat = (angle - 0.62).sin();
        let height = if long {
            0.071
        } else if corgi {
            0.046
        } else {
            0.0
        };
        if walk || matches!(action, Stand | Land | Startle) {
            r.torso_x += 0.008;
            r.torso_sx *= if long {
                0.82
            } else if corgi {
                0.96
            } else {
                0.996
            };
            r.torso_sy *= if long { 1.14 } else { 1.02 };
            r.torso_y += height;
            r.head_x += if long { 0.043 } else { 0.019 };
            r.head_y += height - 0.037;
            r.front_near_hy += height;
            r.front_far_hy += height;
            r.back_near_hy += height;
            r.back_far_hy += height;
            r.front_near_hx += if long { 0.083 } else { 0.025 };
            r.front_far_hx += if long { 0.082 } else { 0.025 };
            r.back_near_hx -= height * 0.82;
            r.back_far_hx -= height * 0.82;
            r.front_near_px += height * 0.49;
            r.front_far_px += height * 0.706;
            r.back_near_px -= height * 0.59;
            r.back_far_px -= height * 0.70;
            r.tail_x -= height * 0.88;
            r.tail_y += height - 0.051;
            r.tail_0 = -2.32 + 0.3 * wag;
            r.tail_1 = -1.95 + 0.54 * beat;
            r.tail_2 = -1.75 + 0.54 * beat;
        }
        if matches!(action, Sit | LookAt | PawTap | DangleLegs) {
            r.torso_sy *= 1.17;
            r.torso_y -= 0.034;
            r.head_y -= if corgi { 0.035 } else { 0.046 };
            r.front_near_px -= 0.062;
            r.front_near_hx -= 0.06;
            r.front_far_px -= 0.025;
            r.back_near_px -= 0.066;
            r.tail_1 += 0.38 * wag;
            r.tail_2 += 0.64 * wag;
        }
        if matches!(action, Sleep | Loaf) {
            r.head_y -= if action == Sleep { 0.017 } else { 0.042 };
            r.head_rot *= 0.54;
        }
        if matches!(
            action,
            GrabStart | HoldScruff | Hang | Climb | DangleLegs | Squirm
        ) {
            r.head_scale *= 0.89;
            r.head_y += 0.03;
        }
        if long {
            r.head_scale *= 0.92;
        }
        if walk {
            r.ear_left += 0.253 * beat;
            r.ear_right -= 0.24 * beat;
            r.head_rot += 0.03 * beat;
            r.gape = r.gape.max(0.46 + 0.066 * beat);
        }
        if action.is_held() {
            r.tail_0 += 0.4 * wag;
            r.tail_1 += 0.77 * wag;
            r.tail_2 += 0.73 * wag;
        }
        match action {
            HoldArmpits => {
                r.back_near_px += 0.072;
                r.back_far_px -= 0.079;
            }
            HoldBelly => {
                let paddle = (angle * 2.0).sin();
                r.front_near_px += paddle * 0.07;
                r.front_far_px -= paddle * 0.067;
                r.back_near_px -= paddle * 0.071;
                r.back_far_px += paddle * 0.068;
                r.front_near_py -= 0.045 + 0.04 * wag;
                r.back_near_py -= 0.045 - 0.04 * wag;
            }
            HoldBottom => {
                r.gape = 0.55 + 0.43 * wag;
                r.head_y -= 0.013 * wag;
                r.head_rot += 0.066 * beat;
                r.head_scale *= 1.04;
            }
            _ => {}
        }
    }

    fn rabbit(&self, r: &mut Rig, action: ActionKind, phase: f32) {
        use ActionKind::*;
        let angle = phase * TAU;
        let hop = (angle.sin()).powi(2);
        let leap = action == Run;
        r.head_scale *= if self.design == PetLook::Lop {
            0.981
        } else {
            0.936
        };
        if self.design == PetLook::Dutch {
            r.torso_sx *= 0.949;
            r.head_rot -= 0.073;
        }
        r.head_y += 0.031;
        r.gape = 0.0;
        if action.is_stride_locked() || matches!(action, Stand | Land | Startle) {
            r.torso_y -= 0.025;
            r.torso_sx *= 1.15;
            r.torso_sy *= 0.897;
            r.torso_x += 0.032;
            r.torso_rot += 0.24;
            r.back_near_hx += 0.035;
            r.back_far_hx += 0.02;
            r.head_x -= 0.02;
            r.tail_x += 0.022;
            r.tail_y += 0.033;
            if action.is_stride_locked() {
                let gait = Stride {
                    length: self.profile.stride_for(action) / self.size,
                    lift: if leap { 0.12 } else { 0.079 },
                    front: 0.633,
                    back: 0.36,
                };
                (r.front_near_px, r.front_near_py) = gait.paw(gait.front, phase, GROUND);
                (r.front_far_px, r.front_far_py) = gait.paw(gait.front + 0.069, phase, 0.883);
                (r.back_near_px, r.back_near_py) = gait.paw(gait.back, phase + 0.5, GROUND);
                (r.back_far_px, r.back_far_py) = gait.paw(gait.back - 0.057, phase + 0.5, 0.895);
                let rise = hop * if leap { 0.067 } else { 0.047 };
                r.torso_y -= rise;
                r.head_y -= 0.75 * rise;
                r.torso_rot -= angle.sin() * 0.14;
                r.tail_y -= rise + angle.sin() * 0.028;
                r.ear_left += 0.25 * (angle - 0.97).sin();
                r.ear_right -= 0.181 * (angle - 0.54).sin();
            }
        }
        if matches!(action, Sit | PawTap | LookAt) {
            r.torso_sx *= 1.067;
            r.torso_sy *= 1.11;
            r.torso_y -= 0.013;
            r.head_y += 0.021;
            r.front_near_px -= 0.035;
            r.front_near_hx -= 0.032;
            r.front_far_px -= 0.039;
            r.back_near_px -= 0.092;
            r.tail_x -= 0.122;
        }
        if matches!(
            action,
            Hang | DangleLegs
                | Jump
                | Fly
                | Climb
                | HoldArmpits
                | HoldScruff
                | GrabStart
                | Squirm
                | HoldBottom
        ) {
            r.head_y += if action == Climb { 0.062 } else { 0.047 };
            r.head_scale *= 0.894;
        }
        if action == PawTap {
            r.front_near_py += 0.074 * r.fore_pad;
            r.front_near_px += 0.025 * r.fore_pad;
        }
        if matches!(action, Loaf | Sleep) {
            r.head_y -= if action == Sleep { 0.028 } else { 0.058 };
            r.ear_flat += 0.61;
            r.tail_x -= 0.014;
        }
        match action {
            HoldArmpits => {
                r.back_near_px = 0.554;
                r.back_far_px = 0.437;
                r.back_near_py -= 0.046;
                r.back_far_py -= 0.036;
                r.fore_pad = 0.48;
            }
            HoldBelly => {
                r.torso_sx *= 1.073;
                r.torso_sy *= 0.829;
                r.front_near_px -= 0.085;
                r.front_far_px -= 0.04;
                r.back_near_px += 0.068;
                r.back_far_px += 0.064;
                r.back_near_py -= 0.089;
                r.back_far_py -= 0.074;
                r.front_near_py -= 0.074;
                r.front_far_py -= 0.078;
                r.tail_x += 0.055;
            }
            HoldBottom => {
                r.head_y += 0.054;
                r.head_rot = -0.23;
                r.ear_flat += 0.26;
                r.fore_pad = 0.0;
            }
            _ => {}
        }
    }
}
