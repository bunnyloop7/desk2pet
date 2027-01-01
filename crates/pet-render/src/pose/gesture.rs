use super::*;

impl Posing<'_> {
    pub(super) fn gesture(&self, r: &mut Rig, variation: MotionVariant, phase: f32) {
        use MotionVariant::*;
        if variation == Regular {
            return;
        }
        // Let the feet and head settle independently, then return all the
        // way to the still pose before the host stops requesting frames.
        let a = phase * TAU;
        let hold = smoothstep((phase.min(1.0 - phase) * 4.0).clamp(0.0, 1.0));
        let reach = |v: &mut f32, target: f32| *v += (target - *v) * hold;
        let nod = pulse(phase, 0.16, 0.33, 0.54) + pulse(phase, 0.50, 0.67, 0.86);
        match variation {
            WashPaw => {
                r.head_y += 0.034 * hold + 0.053 * nod;
                r.head_rot += 0.16 * hold;
                r.gape = nod;
                r.eye_open -= (1.45 * nod).min(1.0);
                r.happy = hold;
                r.fore_pad = 0.76 * hold;
                reach(&mut r.front_near_px, r.head_x + 0.045);
                reach(&mut r.front_near_py, r.head_y + 0.161 - 0.046 * nod);
                r.ear_right += 0.20 * nod;
            }
            Knead => {
                let press = (a * 2.0).sin();
                let left = hold * press.max(0.0).powi(2);
                let right = hold * press.min(0.0).powi(2);
                r.front_near_py -= 0.102 * left;
                r.front_far_py -= 0.10 * right;
                r.front_near_px += 0.061 * left;
                r.front_far_px += 0.065 * right;
                r.torso_rot -= 0.053 * press * hold;
                r.head_rot -= 0.093 * press * hold;
                r.head_y += 0.054 * hold - 0.018 * (left + right);
                r.eye_open -= hold;
                r.happy = hold;
                r.tail_2 -= 0.37 * hold;
            }
            RubCheek => {
                let rub = pulse(phase, 0.18, 0.40, 0.77);
                r.yaw *= 1.0 - hold;
                r.head_x -= 0.055 * rub;
                r.head_rot -= 0.364 * rub;
                r.ear_left += 0.38 * rub;
                r.eye_open -= hold;
                r.happy = hold;
                r.fore_pad = 0.48 * hold;
                reach(&mut r.front_near_px, r.head_x - 0.134);
                reach(&mut r.front_near_py, r.head_y + 0.126 - 0.115 * rub);
            }
            SniffAir => {
                r.head_y -= 0.064 * hold + 0.025 * nod;
                r.head_rot -= 0.34 * hold + 0.105 * nod;
                r.head_x += 0.025 * hold;
                r.yaw += 0.30 * hold;
                r.ear_left += 0.17 * hold;
                r.ear_right -= 0.31 * nod;
                r.front_near_py -= 0.095 * hold;
                r.front_near_px += 0.075 * hold;
                r.wide = 0.64 * hold;
            }
            ShakeOff => {
                // Loose ears and the tip of the tail trail the head.
                let shake = 2.5 * a;
                r.yaw += 0.86 * shake.sin() * hold;
                r.head_x += 0.05 * shake.sin() * hold;
                r.head_rot += 0.32 * (shake - 0.47).sin() * hold;
                r.ear_left += 0.87 * (shake - 1.39).sin() * hold;
                r.ear_right -= 0.84 * (shake - 1.66).sin() * hold;
                r.torso_rot -= 0.088 * (shake - 1.9).sin() * hold;
                r.tail_2 += 0.70 * (shake - 2.3).sin() * hold;
                r.eye_open -= hold;
                r.ear_flat = 0.20 * hold;
            }
            PlayBow => {
                let bounce = 0.043 * nod;
                let mut bow = *r;
                bow.torso(0.443, 0.683 + bounce, FRAC_PI_2 + 0.5, 0.93, 1.49);
                bow.head(0.632, 0.604 + bounce, -0.16 + 0.09 * nod);
                bow.front_near(0.60, 0.78 + bounce, 0.847, GROUND);
                bow.front_far(0.57, 0.78 + bounce, 0.773, GROUND);
                bow.back_near(0.296, 0.643, 0.251, GROUND);
                bow.back_far(0.322, 0.649, 0.358, GROUND);
                bow.tail(0.285, 0.53, -2.32, -1.78, -1.35);
                bow.tail_0 += 0.61 * (3.0 * a).sin();
                bow.tail_1 += 0.73 * (3.0 * a - 0.73).sin();
                bow.tail_2 += 0.97 * (3.0 * a - 1.17).sin();
                bow.ear_left += 0.41 * nod;
                bow.ear_right -= 0.33 * nod;
                bow.gape = 0.84;
                bow.yaw = 0.33;
                *r = r.blend(&bow, hold);
            }
            Listen => {
                let turn = pulse(phase, 0.25, 0.66, 0.94);
                r.head_y -= 0.063 * hold;
                r.head_rot += 0.171 * hold - 0.32 * turn;
                r.yaw -= 0.71 * turn;
                r.ear_left += 0.77 * pulse(phase, 0.0, 0.24, 0.71);
                r.ear_right += 0.65 * turn;
                r.front_near_py -= 0.093 * hold;
                r.front_far_py -= 0.091 * hold;
                r.front_near_px -= 0.046 * hold;
                r.front_far_px -= 0.057 * hold;
                r.torso_y -= 0.035 * hold;
                r.wide = 0.56 * hold;
            }
            WashFace => {
                r.yaw *= 1.0 - hold;
                r.head_y += 0.052 * hold - 0.028 * nod;
                r.head_rot += 0.052 * nod;
                r.eye_open -= hold;
                r.happy = hold;
                r.ear_flat += 0.37 * nod;
                r.paired_paws = hold;
                r.fore_pad = 0.81 * hold;
                let spread = 0.051 + 0.052 * nod;
                let y = r.head_y + 0.125 - 0.140 * nod;
                reach(&mut r.front_near_px, r.head_x - spread);
                reach(&mut r.front_near_py, y);
                reach(&mut r.front_far_px, r.head_x + spread);
                reach(&mut r.front_far_py, y + 0.015);
            }
            NoseWiggle => {
                let twitch = (3.0 * a).sin() * hold;
                r.nose_lift = 0.017 * twitch;
                r.head_x += 0.044 * hold + 0.011 * twitch;
                r.head_y += 0.039 * hold - 0.008 * twitch;
                r.ear_left += 0.18 * twitch;
                r.ear_right -= 0.39 * pulse(phase, 0.41, 0.73, 0.89);
                r.head_rot += 0.122 * hold;
                r.wide = 0.4 * hold;
            }
            _ => {}
        }
    }
}
