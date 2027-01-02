use super::*;

impl Painter<'_> {
    pub(super) fn head(&mut self, rig: &Rig) {
        let turn = rig.yaw.clamp(-1.0, 1.0);
        let (width, height) = match self.design {
            PetLook::Ginger => (1.092, 0.969),
            PetLook::Calico => (0.956, 1.016),
            PetLook::RedFox => (1.04, 0.92),
            PetLook::Fennec => (0.98, 0.91),
            PetLook::RedPanda => (1.12, 0.96),
            PetLook::Panda => (1.14, 1.04),
            PetLook::Teddy => (1.08, 1.02),
            PetLook::Polar => (1.00, 1.06),
            PetLook::Golden => (1.20, 0.96),
            PetLook::Pearl => (1.12, 0.94),
            PetLook::Capybara => (1.16, 0.92),
            _ => (1.0, 1.0),
        };
        let scale = (
            width * rig.head_scale * self.look.body.head_rx / 0.247 * (1.0 - 0.075 * turn.abs()),
            height * rig.head_scale * self.look.body.head_ry / 0.196,
        );
        if self.design.species() == PetSpecies::Cat {
            self.cat_head(rig, scale, turn);
        } else {
            self.companion_head(rig, scale, turn);
        }
        self.face(rig, scale, turn);
    }

    fn cat_head(&mut self, rig: &Rig, scale: (f32, f32), turn: f32) {
        let c = self.colors;
        let e = self.look.ears;
        let ear = |side: f32, twitch: f32| {
            let far = (side * turn).max(0.0);
            let (height, lean) = match self.design {
                PetLook::Ginger if side < 0.0 => (0.81, -0.16),
                PetLook::Ginger => (0.86, 0.089),
                PetLook::Calico if side < 0.0 => (0.99, 0.08),
                PetLook::Calico => (0.90, 0.226),
                _ => (0.91, side * 0.062),
            };
            let tilt = lean + side * 0.71 * rig.ear_flat + twitch * 0.53;
            let (dx, dy) = rotate(
                side * 0.029,
                -height * e.height * (1.0 - 0.25 * rig.ear_flat - 0.31 * far * far),
                tilt,
            );
            let x = side * (e.offset_x + 0.007) + dx - 0.046 * turn - side * 0.099 * far * far;
            let y = -e.offset_y + dy;
            let inner = side * (0.159 - e.half_width) - turn * 0.068;
            let outer = side * 0.217 - 0.012 * turn;
            let outer_y = -0.152;
            let middle = inner + (x - inner) * 0.346;
            let middle_y = -0.207 + 0.057 * rig.ear_flat + 0.027 * far;
            // Cut the tip along its two tangents, keeping the cheek continuous as the ear folds.
            let peak = y - 0.045;
            let round = 0.54;
            let top = [
                [
                    outer,
                    outer_y,
                    x + (outer - x) * round,
                    peak + (outer_y - peak) * round,
                ],
                [
                    x,
                    peak,
                    x + (middle - x) * round,
                    peak + (middle_y - peak) * round,
                ],
                [middle, middle_y, inner, -0.172],
            ];
            (top, (x, y), tilt)
        };
        let (left, l, la) = ear(-1.0, rig.ear_left);
        let (right, r, ra) = ear(1.0, rig.ear_right);
        let cheek = 0.025 * turn;
        let contour = [
            [-0.225, -0.004, -0.218 - 0.009 * turn, -0.065],
            left[0],
            left[1],
            left[2],
            [-0.072 * turn, -0.159, right[2][2], right[2][3]],
            [right[2][0], right[2][1], right[1][2], right[1][3]],
            [right[1][0], right[1][1], right[0][2], right[0][3]],
            [right[0][0], right[0][1], 0.218 - 0.009 * turn, -0.065],
            [0.225, -0.004, 0.238 + cheek * 0.23, 0.044],
            [0.248 + cheek * 0.28, 0.102, 0.189, 0.133],
            [0.148, 0.159, 0.098 + cheek, 0.171],
            [cheek, 0.201, -0.098 + cheek, 0.171],
            [-0.155, 0.159, -0.189, 0.133],
            [-0.248 + cheek * 0.28, 0.102, -0.238 + cheek * 0.23, 0.044],
        ];
        let mut shapes =
            vec![self.curve((-0.238 + cheek * 0.23, 0.044), &contour, Self::flat(c.body))];
        if self.design == PetLook::Calico {
            shapes.push(self.curve(
                (-0.218 - 0.009 * turn, -0.065),
                &[
                    left[0],
                    left[1],
                    left[2],
                    [-0.079, 0.094, -0.211, 0.035],
                    [-0.231, 0.015, -0.218 - 0.009 * turn, -0.065],
                ],
                Self::flat(c.outline),
            ));
            shapes.push(self.curve(
                (right[2][2], right[2][3]),
                &[
                    contour[5],
                    contour[6],
                    contour[7],
                    [0.238, 0.002, 0.187, 0.032],
                    [0.055, 0.071, right[2][2], right[2][3]],
                ],
                Self::flat(c.accent),
            ));
        }
        for (kind, side, tip, tilt) in [
            (PartKind::EarLeft, -1.0, l, la),
            (PartKind::EarRight, 1.0, r, ra),
        ] {
            let (dx, dy) = rotate(tip.0 * scale.0, tip.1 * scale.1, rig.head_rot);
            let far = (turn * side).max(0.0);
            let tint = if self.design == PetLook::Ink {
                Color::rgb(0xbb8187)
            } else {
                c.paw_pad.mix(c.accent, 0.25)
            };
            let inner = self.curve(
                (-0.008, 0.051),
                &[
                    [0.004, 0.063, 0.006, 0.121],
                    [-0.017, 0.088, -0.057, 0.117],
                    [-0.035, 0.075, -0.008, 0.051],
                ],
                Self::flat(tint.fade(if self.design == PetLook::Ink {
                    0.55
                } else {
                    0.81
                })),
            );
            self.add(
                kind,
                (rig.head_x + dx, rig.head_y + dy),
                rig.head_rot + tilt,
                (
                    side * scale.0 * (1.0 - 0.34 * far),
                    scale.1 * (1.0 - 0.15 * far - 0.17 * rig.ear_flat),
                ),
                1.0,
                vec![inner],
            );
        }
        if self.design == PetLook::Ginger {
            for k in [-1.0, 0.0, 1.0] {
                let x = turn * 0.074 + k * 0.059;
                let h = 0.114 - k.abs() * 0.036;
                shapes.push(self.curve(
                    (x - 0.034 * turn, -0.135),
                    &[
                        [x + 0.024, -0.13, x + 0.018 * turn, -0.135 + h],
                        [x - 0.027, -0.064, x - 0.034 * turn, -0.135],
                    ],
                    Self::flat(c.outline),
                ));
            }
        }
        self.add(
            PartKind::Head,
            (rig.head_x, rig.head_y),
            rig.head_rot,
            scale,
            1.0,
            shapes,
        );
    }

    fn companion_head(&mut self, r: &Rig, scale: (f32, f32), turn: f32) {
        use PetLook::*;
        let c = self.colors;
        let at = (r.head_x, r.head_y);
        let dog = matches!(self.design.species(), PetSpecies::Dog | PetSpecies::Bear);
        let fluff = match self.design {
            Golden => 0.275,
            Pearl => 0.252,
            Capybara => 0.242,
            RedFox | Fennec => 0.248,
            RedPanda => 0.258,
            Panda | Teddy => 0.254,
            _ if dog => 0.234,
            _ => 0.221,
        };
        let mut shapes = if self.design == Capybara {
            vec![self.curve(
                (0.0, -0.178),
                &[
                    [0.185, -0.182, 0.225, -0.055],
                    [0.252, 0.045, 0.238, 0.132],
                    [0.185, 0.194, 0.0, 0.192],
                    [-0.185, 0.194, -0.238, 0.132],
                    [-0.252, 0.045, -0.225, -0.055],
                    [-0.185, -0.182, 0.0, -0.178],
                ],
                Self::flat(c.body),
            )]
        } else {
            vec![self.curve(
                (0.0, -0.204),
                &[
                    [0.191, -0.215, 0.208, -0.041],
                    [0.266, 0.071, fluff * 0.875, 0.126],
                    [0.146, 0.202, 0.0, 0.199],
                    [-0.146, 0.202, -fluff * 0.875, 0.126],
                    [-0.266, 0.071, -0.208, -0.041],
                    [-0.191, -0.215, 0.0, -0.204],
                ],
                Self::flat(c.body),
            )]
        };
        if matches!(self.design, RedFox | Fennec) {
            let x = turn * 0.095;
            shapes.push(self.curve(
                (-0.215 + x * 0.15, 0.048),
                &[
                    [-0.105 + x * 0.45, 0.025, x, 0.068],
                    [0.105 + x * 0.45, 0.025, 0.215 + x * 0.15, 0.048],
                    [0.185, 0.188, 0.0, 0.199],
                    [-0.185, 0.188, -0.215 + x * 0.15, 0.048],
                ],
                Self::flat(c.accent),
            ));
        }
        if self.design == RedPanda {
            let x = turn * 0.10;
            for side in [-1.0_f32, 1.0] {
                shapes.push(self.ellipse(
                    x + side * 0.115,
                    0.092,
                    0.088,
                    0.064,
                    Self::flat(c.accent),
                ));
                shapes.push(self.ellipse(
                    x + side * 0.082,
                    -0.062,
                    0.036,
                    0.022,
                    Self::flat(c.accent),
                ));
            }
            shapes.push(self.ellipse(x, 0.108, 0.092, 0.068, Self::flat(c.accent)));
        }
        if self.design == Golden {
            let x = turn * 0.08;
            shapes.push(self.ellipse(x, 0.118, 0.165, 0.075, Self::flat(c.accent)));
        }
        if self.design == Capybara {
            // Iconic tiny tangerine balanced peacefully on top of the capybara's head.
            let tx = turn * 0.035;
            shapes.push(self.ellipse(tx, -0.205, 0.058, 0.048, Self::flat(Color::rgb(0xf28d35))));
            shapes.push(self.ellipse(
                tx - 0.016,
                -0.220,
                0.016,
                0.010,
                Self::flat(Color::rgb(0xffbe6b)),
            ));
            shapes.push(self.ellipse(
                tx + 0.024,
                -0.252,
                0.028,
                0.013,
                Self::flat(Color::rgb(0x5b9b56)),
            ));
        }
        if matches!(self.design, Corgi | Beagle | Dutch) {
            let x = turn * 0.115;
            let top = if self.design == PetLook::Beagle {
                -0.122
            } else {
                -0.185
            };
            let (a, b) = (0.185 + x * 0.26, -0.185 + x * 0.26);
            shapes.push(self.curve(
                (x * 0.60, top),
                &[
                    [x + 0.055, top + 0.012, x + 0.044, -0.037],
                    [x + 0.03, 0.068, a, 0.097],
                    [a - 0.043, 0.187, 0.0, 0.196],
                    [b + 0.03, 0.184, b, 0.096],
                    [x - 0.032, 0.068, x - 0.047, -0.022],
                    [x - 0.06, top + 0.018, x * 0.6, top],
                ],
                Self::flat(c.accent),
            ));
        }
        if self.design == Snow {
            for side in [-1.0, 1.0] {
                shapes.push(self.ellipse(
                    side * 0.15,
                    0.08,
                    0.038,
                    0.019,
                    Self::flat(c.accent.fade(0.56)),
                ));
            }
        }
        self.add(PartKind::Head, at, r.head_rot, scale, 1.0, shapes);
        for (kind, side, twitch) in [
            (PartKind::EarLeft, -1.0, r.ear_left),
            (PartKind::EarRight, 1.0, r.ear_right),
        ] {
            let far = (turn * side).max(0.0);
            let fold = 0.82 * r.ear_flat;
            let ear_turn = side * twitch;
            let (x, y, angle, sx, sy, ears, behind) = match self.design {
                Beagle | Dachshund | Lop => {
                    let long = self.design != Beagle;
                    let base = if self.design == Lop {
                        c.outline.mix(c.body, 0.35)
                    } else {
                        c.outline
                    };
                    let ear = self.curve(
                        (0.0, 0.0),
                        &[
                            [0.129, -0.004, 0.14, 0.138],
                            [0.147, 0.193, 0.175, 0.246],
                            [0.194, 0.302, 0.108, 0.319],
                            [0.016, 0.342, 0.007, 0.243],
                            [0.0, 0.115, -0.033, 0.066],
                            [-0.060, 0.026, 0.0, 0.0],
                        ],
                        Self::flat(base),
                    );
                    let mut ears = vec![ear];
                    if self.design == Lop {
                        ears.push(self.curve(
                            (0.024, 0.066),
                            &[
                                [0.043, 0.133, 0.082, 0.212],
                                [0.129, 0.299, 0.05, 0.282],
                                [0.021, 0.25, 0.024, 0.066],
                            ],
                            Self::flat(c.blush.fade(0.5)),
                        ));
                    }
                    (
                        0.135,
                        -0.167,
                        ear_turn * 0.71 - fold * 0.29,
                        0.93,
                        if long { 1.085 } else { 0.98 },
                        ears,
                        false,
                    )
                }
                Corgi => {
                    let ear = self.curve(
                        (-0.105, -0.027),
                        &[
                            [-0.008, -0.192, 0.09, -0.203],
                            [0.16, -0.213, 0.141, -0.086],
                            [0.136, 0.05, 0.057, 0.11],
                            [-0.022, 0.101, -0.105, -0.027],
                        ],
                        Self::flat(c.body),
                    );
                    let center = self.curve(
                        (-0.043, -0.051),
                        &[
                            [0.097, -0.216, 0.101, -0.12],
                            [0.119, -0.052, 0.063, 0.031],
                            [0.027, -0.03, -0.043, -0.051],
                        ],
                        Self::flat(Color::rgb(0xea8070)),
                    );
                    (
                        0.135,
                        -0.142,
                        0.5 * ear_turn + fold,
                        1.0,
                        1.0,
                        vec![ear, center],
                        true,
                    )
                }
                RedFox => {
                    let ear = self.curve(
                        (-0.10, -0.01),
                        &[
                            [-0.015, -0.24, 0.095, -0.255],
                            [0.165, -0.265, 0.145, -0.08],
                            [0.135, 0.06, 0.055, 0.105],
                            [-0.02, 0.095, -0.10, -0.01],
                        ],
                        Self::flat(c.body),
                    );
                    let tip = self.curve(
                        (0.015, -0.155),
                        &[
                            [0.085, -0.255, 0.125, -0.225],
                            [0.152, -0.185, 0.135, -0.115],
                            [0.075, -0.135, 0.015, -0.155],
                        ],
                        Self::flat(c.outline),
                    );
                    let center = self.curve(
                        (-0.04, -0.04),
                        &[
                            [0.075, -0.195, 0.085, -0.11],
                            [0.095, -0.045, 0.055, 0.03],
                            [0.02, -0.025, -0.04, -0.04],
                        ],
                        Self::flat(c.accent),
                    );
                    (
                        0.132,
                        -0.148,
                        0.55 * ear_turn + fold,
                        1.06,
                        1.08,
                        vec![ear, tip, center],
                        true,
                    )
                }
                Fennec => {
                    let ear = self.curve(
                        (-0.075, 0.02),
                        &[
                            [0.03, -0.24, 0.185, -0.245],
                            [0.255, -0.235, 0.205, -0.04],
                            [0.155, 0.085, 0.045, 0.095],
                            [-0.03, 0.085, -0.075, 0.02],
                        ],
                        Self::flat(c.body),
                    );
                    let center = self.curve(
                        (-0.02, 0.0),
                        &[
                            [0.065, -0.185, 0.165, -0.185],
                            [0.195, -0.155, 0.145, -0.025],
                            [0.095, 0.045, -0.02, 0.0],
                        ],
                        Self::flat(Color::rgb(0xf2b1a3)),
                    );
                    (
                        0.128,
                        -0.132,
                        0.16 + 0.45 * ear_turn + fold * 0.7,
                        0.96,
                        0.96,
                        vec![ear, center],
                        true,
                    )
                }
                RedPanda => {
                    let rim = self.ellipse(0.03, -0.05, 0.095, 0.105, Self::flat(c.accent));
                    let inner = self.ellipse(0.03, -0.042, 0.062, 0.072, Self::flat(c.body));
                    (
                        0.148,
                        -0.142,
                        0.45 * ear_turn + fold * 0.6,
                        1.0,
                        1.0,
                        vec![rim, inner],
                        true,
                    )
                }
                Panda | Teddy | Polar => {
                    let outer_color = if self.design == Panda {
                        c.accent
                    } else {
                        c.body
                    };
                    let inner_color = if self.design == Panda {
                        c.accent
                    } else if self.design == Polar {
                        Color::rgb(0xe8b5b2)
                    } else {
                        c.accent
                    };
                    let rx = if self.design == Polar { 0.074 } else { 0.088 };
                    let ry = if self.design == Polar { 0.076 } else { 0.086 };
                    let mut parts = vec![self.ellipse(0.0, -0.02, rx, ry, Self::flat(outer_color))];
                    if self.design != Panda {
                        parts.push(self.ellipse(
                            0.005,
                            -0.015,
                            rx * 0.56,
                            ry * 0.56,
                            Self::flat(inner_color),
                        ));
                    }
                    let (ex, ey) = match self.design {
                        Panda => (0.165, -0.155),
                        Teddy => (0.178, -0.145),
                        _ => (0.145, -0.155),
                    };
                    (ex, ey, 0.35 * ear_turn + fold * 0.4, 1.0, 1.0, parts, true)
                }
                Golden | Pearl | Capybara => {
                    let (rx, ry, ex, ey) = match self.design {
                        Capybara => (0.048, 0.056, 0.142, -0.145),
                        Pearl => (0.056, 0.054, 0.152, -0.148),
                        _ => (0.068, 0.064, 0.164, -0.150),
                    };
                    let outer = self.ellipse(0.0, -0.01, rx, ry, Self::flat(c.body));
                    let inner = self.ellipse(
                        0.0,
                        -0.008,
                        rx * 0.55,
                        ry * 0.55,
                        Self::flat(if self.design == Capybara {
                            c.outline
                        } else {
                            Color::rgb(0xf2a7a1)
                        }),
                    );
                    (
                        ex,
                        ey,
                        0.38 * ear_turn + fold * 0.5,
                        1.0,
                        1.0,
                        vec![outer, inner],
                        true,
                    )
                }
                _ => {
                    let ear = self.curve(
                        (-0.065, 0.03),
                        &[
                            [-0.106, -0.274, -0.013, -0.327],
                            [0.09, -0.361, 0.08, -0.179],
                            [0.074, -0.058, 0.049, 0.050],
                            [-0.019, 0.08, -0.065, 0.03],
                        ],
                        Self::flat(c.body),
                    );
                    let center = self.curve(
                        (-0.031, -0.037),
                        &[
                            [-0.047, -0.28, -0.005, -0.291],
                            [0.045, -0.301, 0.036, -0.174],
                            [0.032, -0.054, 0.011, -0.017],
                            [-0.011, -0.006, -0.031, -0.037],
                        ],
                        Self::flat(c.paw_pad.mix(c.eyes, 0.36)),
                    );
                    let dutch = self.design == Dutch;
                    let tilt = if dutch {
                        if side < 0.0 {
                            0.49
                        } else {
                            -0.098
                        }
                    } else if side < 0.0 {
                        0.24
                    } else {
                        0.033
                    };
                    (
                        0.088,
                        -0.145,
                        tilt + 0.72 * ear_turn + fold + turn * 0.15,
                        if dutch { 1.08 } else { 0.94 },
                        if dutch { 0.82 } else { 1.0 },
                        vec![ear, center],
                        true,
                    )
                }
            };
            let (dx, dy) = rotate(
                (x * side - turn * 0.046 + if behind { 0.0 } else { side * 0.11 * far }) * scale.0,
                y * scale.1,
                r.head_rot,
            );
            self.add(
                kind,
                (at.0 + dx, at.1 + dy),
                r.head_rot + side * angle,
                (
                    scale.0 * side * sx * (1.0 - if behind { 0.41 } else { 0.86 } * far),
                    scale.1 * sy * (1.0 - 0.13 * far),
                ),
                1.0,
                ears,
            );
            let ear_part = self.parts.last_mut().unwrap();
            if behind {
                ear_part.z_index = PartKind::FrontLegNear as i32;
            }
            // Fold at the ear root near the canvas edge. Moving the whole pose would slide planted feet.
            let bounds = part_bounds(ear_part).expect("visible ear");
            // The long ears share the sprite with the thicker rim around
            // Snow's seated hind paws, including the slight baseline offset.
            let foot_room = if self.design == PetLook::Snow {
                0.012 * (1.0 - r.travel)
            } else {
                0.0
            };
            let pad = self.size * (RIM_WIDTH + 0.008 + foot_room);
            let mut factor = 1.0_f32;
            for (pivot, edge) in [
                (ear_part.x, bounds.x),
                (ear_part.y, bounds.y),
                (self.size - ear_part.x, self.size - bounds.right()),
                (self.size - ear_part.y, self.size - bounds.bottom()),
            ] {
                if edge < pad && pivot > pad {
                    factor = factor.min((pivot - pad) / (pivot - edge));
                }
            }
            ear_part.scale_x *= factor;
            ear_part.scale_y *= factor;
        }
    }

    fn muzzle(&self, shapes: &mut Vec<ShapePrimitive>, r: &Rig, turn: f32) {
        use PetLook::*;
        let c = self.colors;
        let ink = Color::rgb(0x30232C);
        let snout = turn
            * if self.design == Dachshund {
                0.060
            } else {
                0.032
            };
        let mask = if self.design == Dachshund {
            c.accent
        } else {
            Color::rgb(0xffeedb)
        };
        shapes.push(self.ellipse(snout, 0.109, 0.104, 0.08, Self::flat(mask)));
        let pink = Color::rgb(0xf07779);
        if r.gape > 0.01 {
            let length = 0.065 * r.gape;
            shapes.push(self.ellipse(
                snout,
                0.142 + length * 0.48,
                0.039,
                length,
                Self::flat(pink),
            ));
            shapes.push(self.polyline(
                &[(snout, 0.136), (snout, 0.14 + length * 0.78)],
                self.line(Color::rgb(0xc35d63), 0.007),
            ));
        }
        shapes.push(self.arc_line(
            (snout - 0.047, 0.125),
            &[
                [snout - 0.018, 0.146, snout, 0.116],
                [snout + 0.018, 0.146, snout + 0.047, 0.125],
            ],
            self.line(ink, 0.009),
        ));
        shapes.push(self.curve(
            (snout - 0.043, 0.074),
            &[
                [snout - 0.043, 0.047, snout, 0.049],
                [snout + 0.046, 0.046, snout + 0.043, 0.072],
                [snout + 0.043, 0.105, snout, 0.119],
                [snout - 0.035, 0.111, snout - 0.043, 0.074],
            ],
            Self::flat(ink),
        ));
    }

    fn face(&mut self, rig: &Rig, scale: (f32, f32), turn: f32) {
        let c = self.colors;
        let ink = Color::rgb(0x15131c);
        let dark = self.design == PetLook::Ink;
        let species = self.design.species();
        let offset = turn
            * match species {
                PetSpecies::Cat => 0.136 + 0.023 * turn * turn,
                PetSpecies::Dog => 0.109,
                PetSpecies::Rabbit => 0.125,
                PetSpecies::Fox => 0.128,
                PetSpecies::Bear => 0.105,
                PetSpecies::Hamster => 0.118,
            };
        let (dx, dy) = rotate(offset * scale.0, self.pitch * 0.028 * scale.1, rig.head_rot);
        let open = rig.eye_open.clamp(0.0, 1.0);
        let lid = (1.0 - open * 4.5).clamp(0.0, 1.0);
        let mut shapes = Vec::with_capacity(12);
        for side in [-1.0, 1.0] {
            let far = (side * turn).max(0.0);
            let foreshorten = 1.0 - 0.595 * far * far;
            let x = side * 0.099 * (1.0 - 0.315 * turn * turn);
            let y = if species == PetSpecies::Dog {
                0.016
            } else {
                0.034
            } - 0.009 * rig.wide;
            let grow = (1.0 + 0.13 * rig.wide)
                * match species {
                    PetSpecies::Rabbit => 0.78,
                    PetSpecies::Hamster => 0.84,
                    PetSpecies::Bear => 0.90,
                    _ => 1.0,
                };
            if self.design == PetLook::Panda {
                shapes.push(ShapePrimitive::Ellipse {
                    cx: (x * self.size),
                    cy: ((y + 0.010) * self.size),
                    rx: (0.068 * foreshorten * self.size),
                    ry: (0.058 * self.size),
                    rotation: side * -0.32,
                    style: Self::flat(c.accent),
                });
            }
            if matches!(self.design, PetLook::Dachshund | PetLook::Beagle) {
                let color = c.accent;
                shapes.push(self.ellipse(x, -0.059, 0.032 * foreshorten, 0.016, Self::flat(color)));
            }
            let w = 0.050 * grow * foreshorten;
            let h = 0.05 * grow * open;
            let visibility =
                (1.0 - rig.dizzy) * (1.0 - smoothstep(((far - 0.805) / 0.135).clamp(0.0, 1.0)));
            let alpha = (1.0 - lid) * visibility;
            if alpha > 0.0 {
                let pupil_x = x + w * (self.eyes.x * 0.18 + 0.07 * turn);
                let pupil_y = y + h * self.eyes.y * 0.16;
                let rim = if self.design == PetLook::Panda {
                    0.82
                } else {
                    1.0
                };
                shapes.push(self.ellipse(x, y, w * rim, h * rim, Self::flat(c.eyes.fade(alpha))));
                shapes.push(self.ellipse(
                    pupil_x,
                    pupil_y,
                    w * (0.733 + 0.048 * rig.wide - 0.168 * far * far),
                    h * (0.772 + 0.047 * rig.wide),
                    Self::flat(ink.fade(alpha)),
                ));
                // Two soft catchlights give the eyes depth and dim smoothly under the eyelid.
                shapes.push(self.ellipse(
                    pupil_x - w * 0.21,
                    pupil_y - h * 0.25,
                    w * 0.175,
                    h * 0.185,
                    Self::flat(Color::rgb(0xfff6e2).fade(alpha * open * 0.94)),
                ));
                shapes.push(self.ellipse(
                    pupil_x + w * 0.21,
                    pupil_y + h * 0.22,
                    w * 0.088,
                    h * 0.092,
                    Self::flat(Color::rgb(0xfff8ec).fade(alpha * open * 0.72)),
                ));
            }
            let blush_alpha = ((if dark { 0.18 } else { 0.24 })
                + 0.44 * rig.blush_boost.max(rig.happy.max(0.0) * 0.55))
                * visibility;
            if blush_alpha > 0.02 && self.design != PetLook::Snow {
                shapes.push(self.ellipse(
                    x + side * 0.044 * foreshorten,
                    y + 0.056,
                    0.032 * foreshorten,
                    0.016,
                    Self::flat(c.blush.fade(blush_alpha.min(0.75))),
                ));
            }
            let pen = if dark { c.eyes } else { ink };
            if lid > 0.0 {
                let arch = 0.014 - 0.037 * rig.happy;
                shapes.push(self.arc_line(
                    (x - w * 0.82, y),
                    &[[x, y + arch, x + w * 0.82, y]],
                    self.line(pen.fade(lid * visibility), 0.012),
                ));
            }
            if rig.dizzy > 0.0 {
                let stroke = self.line(pen.fade(rig.dizzy), 0.013);
                for sign in [-1.0, 1.0] {
                    shapes.push(self.polyline(
                        &[(x - 0.021, y - sign * 0.021), (x + 0.021, y + sign * 0.021)],
                        stroke,
                    ));
                }
            }
            if species != PetSpecies::Cat {
                continue;
            }
            let edge = side * 0.216 - offset;
            let nick = if dark {
                Color::rgb(0x535368)
            } else {
                c.outline
            };
            for n in [0.0, 1.0] {
                let length = (0.073 - 0.018 * n) * (1.0 - smoothstep((far * 3.0).min(1.0)));
                let y = 0.053 + n * 0.034;
                if length < 0.009 {
                    continue;
                }
                shapes.push(self.curve(
                    (edge - side * 0.008, y),
                    &[
                        [
                            edge - side * length * 0.6,
                            y - 0.006,
                            edge - side * length,
                            y + 0.013,
                        ],
                        [
                            edge - side * length * 0.32,
                            y + 0.017,
                            edge - side * 0.008,
                            y,
                        ],
                    ],
                    Self::flat(nick.fade(0.80 * (1.0 - far))),
                ));
            }
        }
        match species {
            PetSpecies::Dog => self.muzzle(&mut shapes, rig, turn),
            PetSpecies::Bear => {
                let snout = turn * 0.028;
                let mask = match self.design {
                    PetLook::Teddy => c.accent,
                    PetLook::Polar => Color::rgb(0xffffff),
                    _ => Color::rgb(0xf4ece2),
                };
                if self.design != PetLook::Panda {
                    shapes.push(self.ellipse(snout, 0.104, 0.095, 0.072, Self::flat(mask)));
                }
                shapes.push(self.arc_line(
                    (snout - 0.044, 0.118),
                    &[
                        [snout - 0.018, 0.138, snout, 0.108],
                        [snout + 0.018, 0.138, snout + 0.044, 0.118],
                    ],
                    self.line(ink, 0.009),
                ));
                shapes.push(self.ellipse(snout, 0.072, 0.036, 0.024, Self::flat(ink)));
            }
            PetSpecies::Fox => {
                let snout = turn * 0.034;
                shapes.push(self.arc_line(
                    (snout - 0.034, 0.104),
                    &[
                        [snout - 0.015, 0.120, snout, 0.096],
                        [snout + 0.015, 0.120, snout + 0.034, 0.104],
                    ],
                    self.line(ink, 0.0085),
                ));
                shapes.push(self.curve(
                    (snout - 0.022, 0.070),
                    &[
                        [snout - 0.016, 0.056, snout + 0.018, 0.062],
                        [snout + 0.024, 0.072, snout, 0.088],
                        [snout - 0.016, 0.084, snout - 0.022, 0.070],
                    ],
                    Self::flat(ink),
                ));
            }
            PetSpecies::Hamster => {
                let snout = turn
                    * if self.design == PetLook::Capybara {
                        0.046
                    } else {
                        0.020
                    };
                if self.design == PetLook::Capybara {
                    shapes.push(self.ellipse(
                        snout,
                        0.096,
                        0.108,
                        0.068,
                        Self::flat(c.outline.mix(c.body, 0.36)),
                    ));
                    shapes.push(self.arc_line(
                        (snout - 0.042, 0.118),
                        &[
                            [snout - 0.014, 0.132, snout, 0.108],
                            [snout + 0.014, 0.132, snout + 0.042, 0.118],
                        ],
                        self.line(ink, 0.009),
                    ));
                    for side in [-1.0_f32, 1.0] {
                        shapes.push(self.ellipse(
                            snout + side * 0.032,
                            0.076,
                            0.013,
                            0.009,
                            Self::flat(ink),
                        ));
                    }
                } else {
                    shapes.push(self.arc_line(
                        (snout - 0.028, 0.102),
                        &[
                            [snout - 0.015, 0.116, snout, 0.088],
                            [snout + 0.015, 0.116, snout + 0.028, 0.102],
                        ],
                        self.line(ink, 0.0085),
                    ));
                    shapes.push(self.ellipse(
                        snout,
                        0.078 - rig.nose_lift,
                        0.019,
                        0.013,
                        Self::flat(Color::rgb(0xdf8488)),
                    ));
                }
            }
            PetSpecies::Rabbit => {
                let line = self.line(ink, 0.0085);
                shapes.push(self.arc_line(
                    (-0.027, 0.102),
                    &[[-0.017, 0.111, 0.0, 0.079], [0.017, 0.111, 0.027, 0.102]],
                    line,
                ));
                shapes.push(self.ellipse(
                    0.0,
                    0.074 - rig.nose_lift,
                    0.018 + rig.nose_lift * 0.21,
                    0.012,
                    Self::flat(Color::rgb(0xcb7476)),
                ));
            }
            PetSpecies::Cat => {
                let nose = if dark {
                    Color::rgb(0xb38586)
                } else {
                    Color::rgb(0x704034)
                };
                let gape = rig.gape;
                if rig.happy > 0.0 && gape < 0.2 {
                    let pen = if dark { Color::rgb(0xffe5ca) } else { nose };
                    shapes.push(self.arc_line(
                        (-0.031, 0.091),
                        &[[-0.023, 0.108, 0.0, 0.084], [0.023, 0.108, 0.031, 0.091]],
                        self.line(pen.fade(rig.happy * (1.0 - gape * 5.0)), 0.008),
                    ));
                }
                if gape > 0.0 {
                    shapes.push(self.ellipse(
                        0.0,
                        0.10,
                        0.022 * gape,
                        0.025 * gape,
                        Self::flat(ink),
                    ));
                    shapes.push(self.ellipse(
                        0.0,
                        0.111,
                        0.014 * gape,
                        0.011 * gape,
                        Self::flat(c.blush),
                    ));
                }
                shapes.push(self.curve(
                    (-0.013, 0.066),
                    &[
                        [-0.010, 0.059, 0.012, 0.064],
                        [0.019, 0.066, 0.0, 0.079],
                        [-0.007, 0.077, -0.013, 0.066],
                    ],
                    Self::flat(nose),
                ));
            }
        }
        match self.emote {
            pet_core::Emote::Heart(t) if (0.0..=1.0).contains(&t) => {
                let fade = (t * PI).sin().max(0.0);
                let lift = -0.195 - 0.045 * t;
                let hx = 0.135 + 0.018 * (t * TAU).sin();
                let s = 0.025 * (0.75 + 0.35 * fade);
                let heart = Self::flat(Color::rgb(0xf26f82).fade(0.88 * fade));
                shapes.push(self.ellipse(hx - s * 0.52, lift, s * 0.58, s * 0.56, heart));
                shapes.push(self.ellipse(hx + s * 0.52, lift, s * 0.58, s * 0.56, heart));
                shapes.push(self.curve(
                    (hx - s * 1.02, lift + s * 0.20),
                    &[
                        [hx - s * 0.52, lift + s * 0.86, hx, lift + s * 1.24],
                        [
                            hx + s * 0.52,
                            lift + s * 0.86,
                            hx + s * 1.02,
                            lift + s * 0.20,
                        ],
                    ],
                    heart,
                ));
            }
            pet_core::Emote::SleepZ(t) if (0.0..=1.0).contains(&t) => {
                let fade = (t * PI).sin().max(0.0);
                let zx = 0.09 + 0.02 * t;
                let zy = -0.135 - 0.055 * t;
                let sz = 0.022;
                let ink_z = self.line(
                    c.outline.mix(Color::rgb(0x7c8aa6), 0.55).fade(0.72 * fade),
                    0.0085,
                );
                shapes.push(self.polyline(
                    &[
                        (zx - sz, zy - sz),
                        (zx + sz, zy - sz),
                        (zx - sz, zy + sz),
                        (zx + sz, zy + sz),
                    ],
                    ink_z,
                ));
            }
            _ => {}
        }
        self.add(
            PartKind::FaceOverlay,
            (rig.head_x + dx, rig.head_y + dy),
            rig.head_rot,
            scale,
            1.0,
            shapes,
        );
    }
}
