use super::*;

impl Painter<'_> {
    pub(super) fn leg(
        &mut self,
        kind: PartKind,
        hip: (f32, f32),
        paw: (f32, f32),
        alpha: f32,
        pads: f32,
        travel: f32,
    ) {
        let b = self.look.body;
        let c = self.colors;
        let far = matches!(kind, PartKind::BackLegFar | PartKind::FrontLegFar);
        let fill = if far {
            if self.design == PetLook::Panda {
                c.accent.mix(c.outline, 0.25)
            } else if self.design == PetLook::RedPanda {
                c.outline.mix(c.body, 0.15)
            } else {
                c.body.mix(c.outline, 0.35 + 0.073 * travel - 0.24 * pads)
            }
        } else if self.design == PetLook::Panda {
            c.accent
        } else if self.design == PetLook::RedPanda {
            c.outline
        } else if self.design == PetLook::Ink {
            c.body.mix(c.accent, 0.135 * pads)
        } else {
            c.body
        };
        let (dx, dy) = (paw.0 - hip.0, paw.1 - hip.1);
        // Keep the sole level on the ground. As a stride blends out, return
        // to the limb-local frame used by the hanging and paw-pad poses.
        let angle = (-dx).atan2(dy) * (1.0 - travel);
        let (x, y) = rotate(dx, dy, -angle);
        let back = matches!(kind, PartKind::BackLegNear | PartKind::BackLegFar);
        let rabbit = self.design.species() == PetSpecies::Rabbit;
        let (r, w) = match self.design.species() {
            PetSpecies::Rabbit if back => (b.paw_radius * 1.07, b.leg_radius * 1.45),
            PetSpecies::Dog => (b.paw_radius * 1.023, b.leg_radius * 1.04),
            PetSpecies::Fox => (b.paw_radius * 0.94, b.leg_radius * 0.96),
            PetSpecies::Bear => (b.paw_radius * 1.02, b.leg_radius * 1.16),
            PetSpecies::Hamster => (b.paw_radius * 0.90, b.leg_radius * 0.95),
            _ => (b.paw_radius, b.leg_radius * if back { 1.14 } else { 1.06 }),
        };
        let sock = if self.design == PetLook::Ink {
            fill.mix(c.accent, 0.070 * travel)
        } else if self.design == PetLook::RedFox {
            c.outline.mix(c.body, if far { 0.25 } else { 0.06 })
        } else if matches!(
            self.design,
            PetLook::Calico
                | PetLook::Snow
                | PetLook::Panda
                | PetLook::Polar
                | PetLook::RedPanda
                | PetLook::Capybara
        ) {
            fill
        } else if matches!(self.design, PetLook::Golden | PetLook::Pearl) {
            Color::rgb(0xf4b6b0).mix(fill, if far { 0.35 } else { 0.12 })
        } else {
            c.accent.mix(c.body, if far { 0.20 } else { 0.02 })
        };
        let up = ((GROUND - paw.1) * 9.0).clamp(0.0, 1.0);
        let heel = if back && rabbit { 1.53 } else { 1.0 };
        let haunch = if back && rabbit { 1.24 } else { 1.0 };
        let flex = w * travel * (y / 0.15).clamp(0.0, 1.0);
        let knee = x * 0.35 + flex * if back { 0.36 } else { -0.19 };
        let ankle = x * 0.70 - flex * (if back { 0.49 } else { 0.13 } + 0.24 * up);
        let shin = w * (1.0 - 0.32 * travel);
        let thigh = w * (1.0 + (haunch - 1.0) * travel);
        let sole = r * (1.0 - 0.14 * travel);
        let toe = r * (1.0 + 0.13 * travel);
        let rear = r * (1.0 + (heel - 1.0) * travel);
        let start = (-thigh, 0.0);
        let curve = [
            [
                knee - thigh,
                y * 0.32,
                0.5 * (knee - thigh + ankle - shin),
                y * 0.52,
            ],
            [ankle - shin, y * 0.72, x - rear, y - sole * 0.27],
            [
                x - rear * 1.17,
                y + sole * 0.89,
                x - r * 0.025,
                y + sole * 0.935,
            ],
            [x + toe * 1.15, y + sole * 0.89, x + toe, y - sole * 0.17],
            [
                ankle + shin,
                y * 0.71,
                0.5 * (knee + thigh + ankle + shin),
                y * 0.50,
            ],
            [knee + thigh, y * 0.29, thigh, 0.0],
            [thigh * 0.95, -thigh * 0.87, 0.0, -thigh * 0.83],
            [-thigh, -thigh * 0.83, -thigh, 0.0],
        ];
        let mut shapes = vec![
            self.curve(start, &curve, Self::flat(fill)),
            self.ellipse(
                x,
                y,
                r * 0.90,
                sole * 0.84,
                Self::flat(fill.mix(sock, pads)),
            ),
        ];
        if fill != sock {
            shapes.push(self.curve(
                (x - rear, y - sole * 0.27),
                &[
                    curve[2],
                    curve[3],
                    [
                        x + toe * 0.83,
                        y - sole * 0.23,
                        x + toe * 0.72,
                        y - sole * 0.17,
                    ],
                    [
                        x + r * 0.37,
                        y + sole * 0.18,
                        x + r * 0.06,
                        y + sole * 0.063,
                    ],
                    [x - rear * 0.42, y - sole * 0.13, x - rear, y - sole * 0.27],
                ],
                Self::flat(sock),
            ));
        }
        if !far {
            shapes.push(self.arc_line(
                start,
                &curve[..2],
                self.line(c.outline.fade(0.40), b.outline_width * 0.66),
            ));
        }
        if pads > 0.0 && !back {
            let edge = if self.design == PetLook::Ink {
                c.accent
            } else {
                c.outline
            };
            shapes.push(self.arc_line(
                (curve[1][2], curve[1][3]),
                &curve[2..5],
                self.line(edge.fade(pads * 0.58), b.outline_width * 0.82),
            ));
        }
        if pads > 0.0 && self.design.species() == PetSpecies::Rabbit {
            let fur = Self::flat(c.body.mix(Color::rgb(0xfff6e5), 0.71).fade(pads));
            shapes.push(self.ellipse(x, y, r * 0.48, r * 0.60, fur));
        } else if pads > 0.0 {
            let toe = Self::flat(c.paw_pad.fade(pads));
            shapes.push(self.ellipse(x, y + r * 0.23, r * 0.43, r * 0.29, toe));
            for offset in [-0.48f32, 0.0, 0.48] {
                shapes.push(self.ellipse(
                    x + offset * r,
                    y - r * (0.35 - 0.32 * offset.abs()),
                    r * 0.16,
                    r * 0.17,
                    toe,
                ));
            }
        }
        self.add(kind, hip, angle, (1.0, 1.0), alpha, shapes);
    }

    fn taper_tail(&self, points: &[[f32; 2]], radius: f32, c: Palette) -> Vec<ShapePrimitive> {
        // Offset both sides of a soft spine. The tip stays round even during a tight curl.
        let last = points.len() - 1;
        let mut band = Vec::with_capacity(points.len());
        let mut contour = Vec::with_capacity(points.len() * 2 + 9);
        for (i, &[x, y]) in points.iter().enumerate() {
            let a = points[i.saturating_sub(1)];
            let b = points[(i + 1).min(last)];
            let theta = (b[1] - a[1]).atan2(b[0] - a[0]);
            let t = i as f32 / last as f32;
            let width = radius * self.size * (1.18 - 0.67 * smoothstep(t));
            let (dx, dy) = rotate(0.0, -width, theta);
            contour.push([x + dx, y + dy]);
            band.push([x - dx, y - dy]);
            if i == last {
                for n in 1..9 {
                    let (cx, cy) = rotate(0.0, -width, theta + PI * (n as f32 / 9.0));
                    contour.push([x + cx, y + cy]);
                }
            }
        }
        contour.extend(band.iter().rev().copied());
        let mut shapes = Vec::new();
        if self.design == PetLook::Ginger {
            for i in [5, 10, 14] {
                let stripe = vec![contour[i], contour[i + 1], band[i + 1], band[i]];
                shapes.push(ShapePrimitive::Polygon {
                    points: stripe,
                    style: Self::flat(c.outline),
                });
            }
        } else if self.design == PetLook::RedPanda {
            for i in [3, 7, 11, 15] {
                if i + 2 < contour.len() && i + 2 < band.len() {
                    let stripe = vec![contour[i], contour[i + 2], band[i + 2], band[i]];
                    shapes.push(ShapePrimitive::Polygon {
                        points: stripe,
                        style: Self::flat(c.outline),
                    });
                }
            }
        }
        let color = if matches!(
            self.design,
            PetLook::Beagle | PetLook::Corgi | PetLook::RedFox
        ) {
            let from = if self.design == PetLook::RedFox {
                last * 3 / 5
            } else {
                last * 2 / 3
            };
            let cap = contour[from..contour.len() - from].to_vec();
            shapes.push(ShapePrimitive::Polygon {
                points: cap,
                style: Self::flat(c.accent),
            });
            c.body
        } else if self.design == PetLook::Fennec {
            let from = last * 3 / 4;
            let cap = contour[from..contour.len() - from].to_vec();
            shapes.push(ShapePrimitive::Polygon {
                points: cap,
                style: Self::flat(c.outline),
            });
            c.body
        } else if self.design == PetLook::Calico {
            let from = last / 2;
            let cap = contour[from..contour.len() - from].to_vec();
            shapes.push(ShapePrimitive::Polygon {
                points: cap,
                style: Self::flat(c.outline),
            });
            c.accent
        } else {
            c.body
        };
        let [x, y] = points[0];
        let angle = (points[1][1] - y).atan2(points[1][0] - x);
        for i in 1..9 {
            let (dx, dy) = rotate(
                0.0,
                radius * self.size * 1.18,
                angle + PI * (i as f32 / 9.0),
            );
            contour.push([x + dx, y + dy]);
        }
        shapes.insert(
            0,
            ShapePrimitive::Polygon {
                points: contour,
                style: Self::flat(color),
            },
        );
        shapes
    }

    pub(super) fn tail(&mut self, rig: &Rig) {
        let mut t = self.look.tail;
        let c = self.colors;
        match self.design {
            PetLook::Snow
            | PetLook::Lop
            | PetLook::Dutch
            | PetLook::Panda
            | PetLook::Teddy
            | PetLook::Polar
            | PetLook::Golden
            | PetLook::Pearl
            | PetLook::Capybara => {
                let x = (rig.tail_x - (0.068 * self.tail_projection)).clamp(0.117, 0.883);
                let y = rig.tail_y.clamp(0.115, 0.885);
                let (radius, color, alpha) = match self.design {
                    PetLook::Capybara => (0.028, c.body, 0.0),
                    PetLook::Golden | PetLook::Pearl => (0.044, c.body, rig.torso_alpha),
                    PetLook::Panda => (0.064, c.accent, rig.torso_alpha),
                    PetLook::Teddy | PetLook::Polar => (0.066, c.body, rig.torso_alpha),
                    _ => (0.084, Color::rgb(0xfff6e5), rig.torso_alpha),
                };
                let ball = self.ellipse(0.0, 0.0, radius, radius * 0.97, Self::flat(color));
                self.add(
                    PartKind::TailBase,
                    (x, y),
                    0.0,
                    (1.0, 1.0),
                    alpha,
                    if alpha > 0.0 { vec![ball] } else { vec![] },
                );
                for kind in [PartKind::TailMid, PartKind::TailTip] {
                    self.add(kind, (x, y), 0.0, (1.0, 1.0), 0.0, vec![]);
                }
                return;
            }
            PetLook::RedFox => {
                t.segment_length = 0.132;
                t.radius = 0.064;
            }
            PetLook::Fennec => {
                t.segment_length = 0.126;
                t.radius = 0.046;
            }
            PetLook::RedPanda => {
                t.segment_length = 0.136;
                t.radius = 0.066;
            }
            PetLook::Ginger => {
                t.segment_length *= 0.989;
                t.radius *= 1.21;
            }
            PetLook::Calico => {
                t.radius *= 0.82;
            }
            PetLook::Beagle => {
                t.segment_length = 0.117;
                t.radius = 0.043;
            }
            PetLook::Corgi => {
                t.segment_length = 0.060;
                t.radius = 0.076;
            }
            PetLook::Dachshund => {
                t.segment_length = 0.121;
                t.radius = 0.031;
            }
            _ => {}
        }
        let radius = t.radius * (1.0 + 0.43 * rig.puff);
        let w = self.look.body.outline_width;
        let margin = (radius * 1.18 + TAIL_MARGIN + w * 0.5).min(0.5);
        let inner = radius * 0.51;
        let start = (rig.tail_x, rig.tail_y);
        let swing = -rig.swing * SWING_GAIN;
        // A raised tail passes behind the back instead of peeking between the ears.
        let dip = 0.62 * (1.0 - self.tail_projection.powi(2)).clamp(0.0, 1.0).powi(2);
        let extend = |(x, y): (f32, f32), angle: f32| {
            let (dx, dy) = rotate(t.segment_length, 0.0, angle);
            let dx = dx * self.tail_projection;
            let dy = dy - dy.min(0.0) * dip;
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
        let tip = (b.0 + (end.0 - b.0) * 0.94, b.1 + (end.1 - b.1) * 0.94);
        let (dx, dy) = (end.0 - tip.0, end.1 - tip.1);
        let tip_fill = Self::flat(match self.design {
            PetLook::Calico | PetLook::Fennec | PetLook::RedPanda => c.outline,
            PetLook::Beagle | PetLook::Corgi | PetLook::RedFox => c.accent,
            _ => c.body,
        });
        let cap = self.capsule((dx.hypot(dy), 0.0), inner, tip_fill);
        let tail = self.taper_tail(&points, radius, c);
        let mut curl = Vec::new();
        if rig.curl > 0.0 && self.design.species() == PetSpecies::Cat {
            curl.extend_from_slice(&tail);
            curl.push(ShapePrimitive::Polyline {
                points: points.clone(),
                style: self.line(c.outline.fade(0.22), radius * 0.15),
            });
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
            if self.design.species() == PetSpecies::Cat {
                rig.curl
            } else {
                0.0
            },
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

    fn markings(&self, shapes: &mut Vec<ShapePrimitive>, rx: f32, ry: f32) {
        let c = self.colors;
        match self.design {
            PetLook::Ginger => {
                for (i, y) in [(0.0, -0.036), (1.0, 0.027), (2.0, 0.09)] {
                    let reach = 0.1 + (i * 1.6_f32).sin() * 0.044;
                    let x = -rx * (0.87 + 0.03 * i);
                    shapes.push(self.curve(
                        (x, y - 0.012),
                        &[
                            [x + 0.021, y - 0.012, x + reach, y + 0.026],
                            [x + 0.04, y + 0.025, x, y + 0.013],
                        ],
                        Self::flat(c.outline),
                    ));
                }
            }
            PetLook::Calico => {
                shapes.push(self.curve(
                    (-rx * 0.88, -ry * 0.27),
                    &[
                        [-rx * 0.76, -ry * 0.80, 0.02, -ry * 0.75],
                        [0.08, -ry * 0.44, 0.005, -ry * 0.04],
                        [-0.025, ry * 0.57, -rx * 0.98, ry * 0.32],
                        [-rx, ry * 0.15, -rx * 0.88, -ry * 0.27],
                    ],
                    Self::flat(c.accent),
                ));
                shapes.push(self.curve(
                    (-rx * 0.93, ry * 0.29),
                    &[
                        [-rx * 0.72, ry * 0.16, -0.069, ry * 0.36],
                        [0.032, ry * 0.72, -0.048, ry * 0.966],
                        [-rx * 0.95, ry * 0.904, -rx * 0.93, ry * 0.29],
                    ],
                    Self::flat(c.outline),
                ));
            }
            PetLook::Beagle | PetLook::Dutch => {
                let color = if self.design == PetLook::Beagle {
                    Color::rgb(0x45313a)
                } else {
                    c.accent
                };
                shapes.push(self.curve(
                    (-rx * 0.89, -ry * 0.19),
                    &[
                        [-0.07, -ry * 0.50, 0.035, -ry * 0.32],
                        [rx * 0.71, 0.053, 0.021, ry * 0.47],
                        [-0.004, ry * 0.98, -rx * 0.72, ry * 0.75],
                        [-rx * 1.07, ry * 0.53, -rx * 0.89, -ry * 0.19],
                    ],
                    Self::flat(color),
                ));
            }
            PetLook::Panda => {
                shapes.push(self.curve(
                    (-rx * 0.95, -ry * 0.62),
                    &[
                        [0.0, -ry * 0.72, rx * 0.95, -ry * 0.58],
                        [rx * 0.98, -ry * 0.15, rx * 0.92, -ry * 0.06],
                        [0.0, -ry * 0.18, -rx * 0.92, -ry * 0.06],
                        [-rx * 0.98, -ry * 0.25, -rx * 0.95, -ry * 0.62],
                    ],
                    Self::flat(c.accent),
                ));
            }
            PetLook::RedPanda => {
                shapes.push(self.ellipse(
                    0.0,
                    ry * 0.45,
                    rx * 0.86,
                    ry * 0.46,
                    Self::flat(c.outline),
                ));
            }
            PetLook::Golden => {
                shapes.push(self.ellipse(
                    0.0,
                    ry * 0.25,
                    rx * 0.68,
                    ry * 0.58,
                    Self::flat(c.accent),
                ));
            }
            PetLook::Pearl => {
                shapes.push(self.ellipse(
                    -rx * 0.08,
                    -ry * 0.62,
                    rx * 0.62,
                    ry * 0.20,
                    Self::flat(c.accent),
                ));
            }
            _ => {}
        }
    }

    /// Tangent bridge from the shoulder to the back of the head in torso-local space.
    fn neck(&self, r: &Rig) -> ShapePrimitive {
        let (x, y) = (r.head_x - r.torso_x, r.head_y - r.torso_y);
        let length = x.hypot(y).max(0.001);
        let width = (self.look.body.torso_rx * r.torso_sx).min(0.20);
        let fitting = (length / 0.30).clamp(0.0, 1.0);
        let point = |t: f32, offset: f32| {
            let offset = offset * fitting;
            let (u, v) = rotate(
                t * x - y * offset / length,
                t * y + x * offset / length,
                -r.torso_rot,
            );
            (u / r.torso_sx, v / r.torso_sy)
        };
        let quad = |t, w, et, ew| {
            let (a, b) = point(t, w);
            let (x, y) = point(et, ew);
            [a, b, x, y]
        };
        let top = 0.175 * r.head_scale;
        self.curve(
            point(0.0, -width * 0.95),
            &[
                quad(0.5, -0.113, 1.0, -top),
                quad(1.0, 0.0, 1.0, top * 0.90),
                quad(0.53, 0.187, 0.0, width * 0.82),
                quad(0.0, 0.0, 0.0, -width * 0.95),
            ],
            Self::flat(self.colors.body),
        )
    }

    pub(super) fn torso(&mut self, rig: &Rig) {
        let b = self.look.body;
        let c = self.colors;
        let (rx, ry) = (b.torso_rx * (1.0 + 0.12 * rig.arch), b.torso_ry);
        let mut shapes = vec![self.curve(
            (0.0, -ry),
            &[
                [rx * 0.78, -ry, rx * 0.86, -ry * 0.38],
                [rx * 0.9, 0.0, rx, ry * 0.19],
                [1.08 * rx, ry, 0.0, ry],
                [-rx * 1.05, ry, -rx, ry * 0.24],
                [-rx * 0.93, ry * 0.05, -rx * 0.91, -ry * 0.35],
                [-rx * 0.85, -ry, 0.0, -ry],
            ],
            Self::flat(c.body),
        )];
        shapes.push(self.neck(rig));
        self.markings(&mut shapes, rx, ry);
        let bib = rig.torso_rot.cos().max(0.0).powi(4);
        if bib > 0.0
            && !matches!(
                self.design,
                PetLook::Calico
                    | PetLook::Snow
                    | PetLook::Panda
                    | PetLook::Polar
                    | PetLook::Pearl
                    | PetLook::Capybara
            )
        {
            shapes.push(self.curve(
                (-0.082, -0.14),
                &[
                    [-0.014, -0.165, 0.09, -0.14],
                    [0.08, -0.035, 0.02, 0.015],
                    [0.017, -0.003, 0.011, -0.015],
                    [-0.008, 0.012, -0.045, 0.024],
                    [-0.029, -0.024, -0.082, -0.14],
                ],
                Self::flat(c.accent.fade(bib)),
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
}
