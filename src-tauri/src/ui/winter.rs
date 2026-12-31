use super::*;
// Single batched gradient strip for each drift, regardless of DPI.
fn snowbank(
    paint: &Painter,
    origin: Pos2,
    width: f32,
    height: impl Fn(f32) -> f32,
    top: [u8; 3],
    bottom: [u8; 3],
) {
    let mut mesh = Mesh::default();
    let steps = (width / 1.5).ceil().max(1.) as u32;
    for i in 0..=steps {
        let x = width * i as f32 / steps as f32;
        let h = height(x);
        let edge = origin + vec2(x, 0.);
        mesh.colored_vertex(edge, Color32::from_rgb(bottom[0], bottom[1], bottom[2]));
        mesh.colored_vertex(
            edge - vec2(0., h),
            Color32::from_rgb(top[0], top[1], top[2]),
        );
        if i > 0 {
            let j = i * 2;
            mesh.add_triangle(j - 2, j - 1, j);
            mesh.add_triangle(j, j - 1, j + 1);
        }
    }
    paint.add(mesh);

    // Smooth anti-aliased feather strip along the crest of the snowbank.
    let mut feather = Mesh::default();
    for i in 0..=steps {
        let x = width * i as f32 / steps as f32;
        let h = height(x);
        let crest = origin + vec2(x, -h);
        feather.colored_vertex(crest, Color32::from_rgba_unmultiplied(top[0], top[1], top[2], 255));
        feather.colored_vertex(
            crest - vec2(0., 1.6),
            Color32::from_rgba_unmultiplied(top[0], top[1], top[2], 0),
        );
        if i > 0 {
            let j = i * 2;
            feather.add_triangle(j - 2, j - 1, j);
            feather.add_triangle(j, j - 1, j + 1);
        }
    }
    paint.add(feather);
}
#[derive(Default)]
pub struct Winter {
    pos: Option<Pos2>,
    offset: Vec2,
    released_at: f64,
    impact: f64,
    landing: f64,
    dragging: bool,
    drop_height: f32,
}
impl Winter {
    pub fn draw(&mut self, ui: &mut Ui, area: Rect, composer: Rect, light: bool) {
        if ui.ctx().input(|i| i.viewport().minimized.unwrap_or(false)) {
            return;
        }
        let t = ui.input(|i| i.time);
        ui.ctx().request_repaint_after(Duration::from_millis(
            if self.dragging || self.pos.is_some() {
                16
            } else {
                33
            },
        ));
        let paint = ui.painter().with_clip_rect(area);
        let count = (area.area() / 8000.).round().clamp(12., 280.) as usize;
        for i in 0..count {
            let mut seed = (i as u32 + 1).wrapping_mul(2654435761);
            let mut random = || {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                seed as f64 / u32::MAX as f64
            };
            let z = random();
            let x = (random() + (t * 0.43 + random() * 6.28).sin() * 0.022).rem_euclid(1.);
            let y = (random() + t * (33. + random() * 69.) / area.height() as f64).fract();
            let at = area.lerp_inside(vec2(x as f32, y as f32));
            if at.y < composer.top() - 6. || at.x < composer.left() || at.x > composer.right() {
                let rad = 0.7 + (z * z) as f32 * 1.9;
                let alpha = (59. + 138. * random()) as u8;
                paint.circle_filled(
                    at,
                    rad * 1.9,
                    Color32::from_rgba_unmultiplied(225, 234, 248, (alpha as f32 * 0.22) as u8),
                );
                paint.circle_filled(
                    at,
                    rad,
                    Color32::from_rgba_unmultiplied(238, 244, 255, alpha),
                );
            }
        }
        let width = composer.width() - 28.;
        snowbank(
            &paint,
            composer.left_top() + vec2(14., 0.),
            width,
            |x| {
                (5. + (x * 0.083).sin() * 1.75 + (x * 0.04).sin())
                    .min(x * 0.17)
                    .min((width - x) * 0.17)
            },
            [232, 242, 255],
            [188, 205, 225],
        );
        let base = pos2(area.left() + 65., area.bottom() - 14.);
        snowbank(
            &paint,
            area.left_bottom(),
            152.,
            |x| {
                if x <= 84. {
                    let t = x / 84.;
                    42. + 24. * t - 42. * t * t + 10. * t * t * t
                } else {
                    let t = (x - 84.) / 68.;
                    34. - 33. * t - t * t * t
                }
            },
            [242, 247, 255],
            if light {
                [189, 214, 245]
            } else {
                [154, 183, 218]
            },
        );
        snowbank(
            &paint,
            area.left_bottom(),
            144.,
            |x| {
                if x <= 98. {
                    let t = x / 98.;
                    22. + 14. * t - 24. * t * t
                } else {
                    let t = (x - 98.) / 46.;
                    12. - 16. * t + 4. * t * t
                }
            },
            [237, 246, 255],
            [176, 204, 238],
        );
        let screen = ui.ctx().content_rect();
        let mut at = self.pos.unwrap_or(base);
        let floor = screen.bottom()
            - if at.x < area.left() + 132. && at.x > area.left() {
                14.
            } else {
                1.
            };
        let mut scale = 1.;
        if self.landing > 0. {
            let elapsed = (t - self.landing) as f32;
            let f = (elapsed / (0.25 + (base.x - at.x).abs() / 1320.)).clamp(0., 1.);
            at = at.lerp(base, f * f * (3. - 2. * f));
            at.y -= (f * std::f32::consts::PI).sin() * (self.drop_height * 0.1).min(9.);
            if f >= 1. {
                self.pos = None;
                self.landing = 0.;
            }
        } else if self.impact > 0. {
            let elapsed = (t - self.impact) as f32;
            let travel = (elapsed / 1.15).clamp(0., 1.);
            let travel = travel * travel * (3. - 2. * travel);
            at = at.lerp(base, travel);
            let slush = ui
                .ctx()
                .layer_painter(LayerId::new(Order::Foreground, "slush".into()));
            for i in 0..28 {
                let fraction = (i as f32 * 0.618034).fract();
                let spread = fraction * 2. - 1.;
                let age = elapsed.min(0.52);
                let height = ((95. + fraction * 65.) * age - 310. * age * age).max(0.);
                let melt = (1. - (elapsed - 0.40).max(0.) / 1.55).clamp(0., 1.);
                let radius = (2. + (i % 5) as f32) * melt;
                let drift = spread * (10. + 59. * age) * (1. - travel * 0.53);
                if radius > 0. {
                    slush.circle_filled(
                        at + vec2(drift, -height - radius * 0.55),
                        radius,
                        Color32::from_rgba_unmultiplied(220, 235, 251, (210. * melt) as u8),
                    );
                }
            }
            if elapsed < 1.12 {
                return;
            }
            at = base;
            scale = ((elapsed - 1.12) / 1.7).clamp(0., 1.);
            if scale >= 1. {
                self.impact = 0.;
                self.pos = None;
            }
        } else {
            let res = ui
                .interact(
                    Rect::from_center_size(at - vec2(0., 49.), vec2(62., 98.)),
                    "snowman".into(),
                    Sense::drag(),
                )
                .on_hover_cursor(CursorIcon::Grab);
            if res.drag_started() {
                self.dragging = true;
                self.offset = at - ui.input(|i| i.pointer.press_origin().unwrap_or(at));
                self.released_at = t;
            }
            if self.dragging {
                if let Some(pos) = res.interact_pointer_pos() {
                    at = (pos + self.offset)
                        .clamp(screen.min + vec2(22., 94.), screen.max - vec2(22., 0.));
                    self.pos = Some(at);
                }
                if res.drag_stopped() || !ui.input(|i| i.pointer.primary_down()) {
                    self.dragging = false;
                    self.released_at = t;
                    self.drop_height = floor - at.y;
                }
            } else if self.pos.is_some() {
                let seconds = (t - self.released_at) as f32;
                at.y = floor - self.drop_height + 310. * seconds + 2450. * seconds * seconds;
                if at.y >= floor {
                    at.y = floor;
                    self.released_at = 0.;
                    if self.drop_height >= 120. {
                        self.impact = t;
                        self.drop_height = 0.;
                    } else {
                        self.landing = t;
                    }
                }
                if at.y >= floor {
                    self.pos = Some(at);
                }
            }
        }
        let painter = if self.pos.is_some() {
            ui.ctx()
                .layer_painter(LayerId::new(Order::Foreground, "man".into()))
        } else {
            paint
        };
        let pt = |x, y| at + vec2(x, y) * scale;
        let ink = Color32::from_rgb(30, 40, 58);
        let grow = |delay: f32| {
            let f = ((scale - delay) / (1. - delay)).clamp(0., 1.);
            f * f * (3. - 2. * f)
        };
        let body = grow(0.);
        let middle = grow(0.22);
        let head = grow(0.47);
        if head > 0.45 {
            for side in [-1., 1.] {
                let arm = Color32::from_rgb(115, 76, 45);
                painter.line_segment(
                    [pt(side * 12., -47.), pt(side * 31., -66.)],
                    Stroke::new(2.6 * scale, arm),
                );
                painter.line_segment(
                    [pt(side * 24., -59.), pt(side * 24., -70.)],
                    Stroke::new(1.7 * scale, arm),
                );
            }
        }
        let mut bottom = 0.;
        for (y, radius, growth) in [(-19., 23., body), (-46., 17., middle), (-70., 14., head)] {
            if growth <= 0. {
                continue;
            }
            let start_y = bottom - radius * growth * 0.84;
            let center_y = start_y + (y - start_y) * growth;
            for j in 0..18 {
                let f = j as f32 / 18.;
                let b = ((if light { 158. } else { 176. }) + 79. * f) as u8;
                painter.circle_filled(
                    at + vec2(-4. * f * growth, center_y - 5. * f * growth),
                    radius * growth * (1. - f),
                    Color32::from_rgb(b, b.saturating_add(16), b.saturating_add(34)),
                );
            }
            bottom = center_y - radius * growth * 0.74;
        }
        if scale < 0.92 {
            return;
        }
        for (x, y) in [(-5., -73.), (5., -73.), (0., -48.), (0., -39.), (0., -30.)] {
            painter.circle_filled(pt(x, y), 2. * scale, ink);
        }
        for i in -2..=2 {
            painter.circle_filled(
                pt(i as f32 * 2., -62.8 - (i * i) as f32 * 0.65),
                1.05 * scale,
                ink,
            );
        }
        let orange = Color32::from_rgb(227, 95, 34);
        painter.add(Shape::convex_polygon(
            vec![pt(0., -70.), pt(13., -68.), pt(0., -66.)],
            orange,
            Stroke::NONE,
        ));
        painter.line_segment(
            [pt(-13., -58.), pt(13., -58.)],
            Stroke::new(5. * scale, orange),
        );
        painter.line_segment(
            [pt(8., -58.), pt(14., -41.)],
            Stroke::new(5. * scale, orange),
        );
        painter.rect_filled(Rect::from_two_pos(pt(-11., -97.), pt(10., -81.)), 2, ink);
        painter.line_segment(
            [pt(-16., -81.), pt(15., -81.)],
            Stroke::new(4. * scale, ink),
        );
        painter.line_segment(
            [pt(-11., -85.), pt(10., -85.)],
            Stroke::new(2. * scale, orange),
        );
    }
}
