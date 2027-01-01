use super::*;

impl PetEngine {
    pub(super) fn visit_edge(&mut self, id: u64, kind: SurfaceKind, focus: Point) {
        let size = self.config.size_px;
        let hanging = kind == SurfaceKind::WindowBottom;
        let along = if hanging { focus.x } else { focus.y };
        let Some(edge) = self.surfaces.iter().find(|s| {
            s.window_id == Some(id)
                && s.kind == kind
                && s.headroom_px >= size * 0.92
                && (s.span_start..=s.span_end).contains(&along)
        }) else {
            return;
        };
        let Some(window) = self.windows.iter().find(|w| w.id == id) else {
            return;
        };
        let perch = Perch {
            window_id: id,
            bounds: window.bounds,
            owner: window.owner_name.clone(),
        };
        let priority = InterruptPriority::Summon;
        let (start, act) = if hanging {
            let low = edge.span_start + size * 0.45;
            let high = edge.span_end - size * 0.45;
            let distance = size * 1.20;
            if high - low < distance {
                return;
            }
            let y = edge.anchor_coord + size * 0.81;
            let dir = if along <= (low + high) * 0.5 {
                1.0
            } else {
                -1.0
            };
            let x = if dir > 0.0 {
                along.clamp(low, high - distance)
            } else {
                along.clamp(low + distance, high)
            };
            let end = Point::new(x + dir * distance, y);
            if self.clamp(end) != end {
                return;
            }
            (
                Point::new(x, y),
                Step {
                    to: Some(end),
                    ..Step::still(ActionKind::Hang, priority, 2_880)
                },
            )
        } else {
            let low = edge.span_start + size;
            if low > edge.span_end {
                return;
            }
            let sign = if kind == SurfaceKind::WindowLeft {
                -1.0
            } else {
                1.0
            };
            let x = edge.anchor_coord + sign * size * 0.40;
            let y = (along + size * 0.34).clamp(low, edge.span_end);
            (
                Point::new(x, y),
                Step::still(ActionKind::Stand, priority, 2_240),
            )
        };
        if self.clamp(start) != start {
            return;
        }
        let jump = Step {
            to: Some(start),
            arc_px: size * 0.32,
            ..Step::still(ActionKind::Jump, priority, 800)
        };
        self.detach();
        self.force(vec![jump, act]);
        self.attach(perch);
        self.scene.contact = Some(kind);
        self.variation = MotionVariant::Spring;
        self.scene.remember(self.now_ms, focus);
    }

    pub(super) fn move_contact(&mut self, dx: f32, dy: f32) {
        let shift = |p: &mut Point| {
            p.x += dx;
            p.y += dy;
        };
        let jumping = self.action == ActionKind::Jump;
        if !jumping {
            shift(&mut self.position);
        }
        if let Some(m) = &mut self.motion {
            if !jumping {
                shift(&mut m.from);
            }
            shift(&mut m.to);
        }
        for p in self.queue.iter_mut().filter_map(|s| s.to.as_mut()) {
            shift(p);
        }
        if std::iter::once(self.position)
            .chain(self.motion.map(|m| m.to))
            .chain(self.queue.iter().filter_map(|s| s.to))
            .any(|p| self.clamp(p) != p)
        {
            self.position = self.clamp(self.position);
            self.drop_from_window(Vec::new(), ActionKind::Land);
        }
    }
}
