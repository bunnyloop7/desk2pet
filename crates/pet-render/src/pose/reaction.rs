use super::*;

impl Posing<'_> {
    pub(super) fn leap(&self, r: &mut Rig, phase: f32) {
        let lift = pulse(phase, 0.0, 0.38, 0.93);
        let land = smoothstep(((phase - 0.54) / 0.46).clamp(0.0, 1.0));
        match self.design.species() {
            PetSpecies::Cat | PetSpecies::Fox => {
                r.torso_sy += 0.32 * lift;
                r.torso_sx -= 0.13 * lift;
                r.front_near_px += 0.099 * lift;
                r.front_near_py -= 0.119 * lift;
                r.front_far_px += 0.115 * lift;
                r.front_far_py -= 0.074 * lift;
                r.back_near_px -= 0.121 * lift;
                r.back_near_py -= 0.108 * lift;
                r.back_far_px -= 0.151 * lift;
                r.back_far_py -= 0.08 * lift;
                r.tail_1 -= 0.49 * lift - 0.32 * land;
                r.ear_flat += 0.35 * lift;
            }
            PetSpecies::Dog | PetSpecies::Bear => {
                r.front_near_px -= 0.177 * lift - 0.064 * land;
                r.front_near_py -= 0.080 * lift;
                r.front_far_px += 0.084 * lift;
                r.front_far_py -= 0.056 * lift;
                r.back_near_px -= 0.12 * lift;
                r.back_far_px -= 0.058 * lift;
                r.ear_left += 0.82 * lift - 0.32 * land;
                r.ear_right -= 0.64 * lift - 0.28 * land;
                r.head_rot -= 0.096 * lift;
                r.tail_2 += 0.61 * (phase * TAU).sin();
            }
            PetSpecies::Rabbit | PetSpecies::Hamster => {
                let stretch = pulse(phase, 0.07, 0.47, 0.88);
                let gather = pulse(phase, 0.46, 0.87, 1.0);
                r.torso_sy += 0.33 * stretch;
                r.torso_sx -= 0.15 * stretch;
                r.torso_rot += 0.19 * land;
                if self.design == PetLook::Lop {
                    r.ear_left += 0.84 * stretch;
                    r.ear_right -= 0.58 * stretch;
                } else {
                    r.ear_left -= 1.19 * stretch;
                    r.ear_right -= 0.87 * stretch;
                }
                r.back_near_px = 0.33 - 0.17 * stretch + 0.14 * gather;
                r.back_far_px = r.back_near_px - 0.042;
                r.back_near_py -= 0.149 * stretch + 0.069 * gather;
                r.back_far_py = r.back_near_py;
                r.front_near_px += 0.078 * stretch - 0.093 * land;
                r.front_near_py -= 0.08 * stretch;
                r.front_far_py += 0.12 * land;
                r.tail_x -= 0.069 * stretch;
            }
        }
    }

    pub(super) fn stretch(&self, phase: f32) -> Rig {
        let bump = (PI * phase).sin().max(0.0);
        let mut bow = standing();
        match self.design.species() {
            PetSpecies::Cat | PetSpecies::Fox => {
                bow.torso(0.43, 0.68, FRAC_PI_2 + 0.45, 0.82, 1.4);
                bow.head(0.642, 0.70, -0.12);
                bow.front_near(0.62, 0.78, 0.91, 0.919);
                bow.front_far(0.56, 0.78, 0.84, 0.90);
                bow.back_near(0.28, 0.66, 0.30, GROUND);
                bow.back_far(0.35, 0.66, 0.39, 0.92);
                bow.tail(0.22, 0.54, -2.0, -1.6, -1.1);
            }
            PetSpecies::Dog | PetSpecies::Bear => {
                bow.torso(0.455, 0.713, FRAC_PI_2 - 0.27, 0.92, 1.49);
                bow.head(0.62, 0.433, -0.316);
                bow.front_near(0.57, 0.692, 0.646, GROUND);
                bow.front_far(0.54, 0.702, 0.717, GROUND);
                bow.back_near(0.32, 0.774, 0.142, GROUND);
                bow.back_far(0.36, 0.76, 0.219, GROUND);
                bow.tail(0.251, 0.75, -2.65, -2.11, -1.72);
                bow.ear_left += 0.36;
                bow.ear_right -= 0.32;
            }
            PetSpecies::Rabbit | PetSpecies::Hamster => {
                bow.torso(0.421, 0.779, FRAC_PI_2, 0.893, 1.49);
                bow.head(0.649, 0.649, 0.082);
                bow.front_near(0.61, 0.801, 0.826, GROUND);
                bow.front_far(0.56, 0.79, 0.761, 0.908);
                bow.back_near(0.32, 0.811, 0.119, 0.912);
                bow.back_far(0.35, 0.79, 0.186, 0.899);
                bow.tail_x = 0.235;
                if self.design == PetLook::Lop {
                    bow.ear_left += 0.68;
                    bow.ear_right -= 0.39;
                } else {
                    bow.ear_left -= 1.29;
                    bow.ear_right -= 1.52;
                }
            }
        }
        (bow.eye_open, bow.happy) = (0.0, 1.0);
        standing().blend(&bow, smoothstep(bump))
    }

    pub(super) fn paw_tap(&self, phase: f32) -> Rig {
        let mut r = sitting();
        let pitch = self.step.overlay.tracking.head.y;
        match self.design.species() {
            PetSpecies::Cat | PetSpecies::Fox => {
                let windup = pulse(phase, 0.0, 0.18, 0.38);
                let strike = pulse(phase, 0.12, 0.394, 0.90);
                let lift = 0.42 * pulse(phase, 0.075, 0.344, 0.93)
                    + 0.58 * pulse(phase, 0.275, 0.416, 0.68);
                let settle = pulse(phase, 0.53, 0.72, 0.99);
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
            PetSpecies::Dog | PetSpecies::Bear => {
                // Offer a paw, then rock it to the side before lowering it.
                let lift = pulse(phase, 0.025, 0.38, 0.98);
                let wave = (TAU * 2.0 * phase).sin() * lift;
                r.front_near_hx += 0.067 * lift;
                r.front_near_px += 0.274 * lift + 0.078 * wave;
                r.front_near_py -= (0.328 - 0.057 * pitch) * lift;
                r.head_rot -= 0.235 * lift;
                r.head_x -= 0.028 * lift;
                r.head_y -= 0.021 * lift;
                r.ear_left -= 0.27 * wave;
                r.ear_right += 0.17 * wave;
                r.fore_pad = lift;
                r.wide = lift * 0.54;
            }
            PetSpecies::Rabbit | PetSpecies::Hamster => {
                let up = pulse(phase, 0.0, 0.4, 0.92);
                let tap = pulse(phase, 0.11, 0.31, 0.57);
                let second = pulse(phase, 0.27, 0.53, 0.78);
                r.front_near_px += 0.212 * tap;
                r.front_near_py -= (0.178 - 0.034 * pitch) * tap + 0.091 * up;
                r.front_far_px += 0.191 * second;
                r.front_far_py -= (0.179 - 0.039 * pitch) * second + 0.097 * up;
                r.torso_rot += 0.117 * up;
                r.head_x += 0.047 * up;
                r.head_rot += 0.113 * tap - 0.14 * second;
                r.ear_left -= 0.62 * tap;
                r.ear_right -= 0.49 * second;
                r.nose_lift = 0.013 * (tap - second);
                r.fore_pad = up;
                r.paired_paws = second;
                r.wide = up;
            }
        }
        r
    }
}
