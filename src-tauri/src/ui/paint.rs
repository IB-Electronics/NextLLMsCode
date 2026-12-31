use super::*;
use std::sync::LazyLock;
static DATA: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("assets.json")).unwrap());
static SYSTEM: LazyLock<String> = LazyLock::new(|| sys_locale::get_locale().unwrap_or_default());
pub fn translate(lang: &str, key: &str) -> &'static str {
    let l = match if lang == "system" {
        SYSTEM.split('-').next().unwrap_or("")
    } else {
        lang
    } {
        "de" => "DE",
        "tr" => "TR",
        _ => "EN",
    };
    DATA[l][key]
        .as_str()
        .or_else(|| DATA["EN"][key].as_str())
        .unwrap_or("—")
}
#[derive(Clone, Copy)]
pub struct Palette {
    pub canvas: Color32,
    pub rail: Color32,
    pub raised: Color32,
    pub field: Color32,
    pub hover: Color32,
    pub selected: Color32,
    pub line: Color32,
    pub border: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub dark: bool,
    pub accent: Color32,
}
impl Palette {
    pub fn new(dark: bool) -> Self {
        let [canvas, rail, raised, field, hover, selected, line, border, text, muted] = (if dark {
            [
                0x191a1c, 0x202124, 0x26272a, 0x2c2e32, 0x303237, 0x393c42, 0x303238, 0x43464d,
                0xefefef, 0xa6a6a6,
            ]
        } else {
            [
                0xfcfcfb, 0xf4f4f2, 0xffffff, 0xf0f0ee, 0xeaeae7, 0xe0e0dc, 0xe0e0dc, 0xbdbdb7,
                0x222221, 0x60605c,
            ]
        })
        .map(|x: u32| Color32::from_rgb((x >> 16) as u8, (x >> 8) as u8, x as u8));
        Self {
            canvas,
            rail,
            raised,
            field,
            hover,
            selected,
            line,
            border,
            text,
            muted,
            dark,
            accent: accent(""),
        }
    }
}
pub fn accent(hue: &str) -> Color32 {
    let rgb = match hue {
        "orange" => 0xfa5d19,
        "neutral" => 0x646871,
        "ocean" => 0x146cd7,
        "orchid" => 0x8751cf,
        "forest" => 0x127b57,
        "sunset" => 0xc13a63,
        _ => 0x215ea3,
    };
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}
pub fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}
pub fn font(size: f32, bold: bool) -> FontId {
    FontId::new(
        size * 1.017,
        if bold {
            FontFamily::Name("semibold".into())
        } else {
            FontFamily::Proportional
        },
    )
}
pub fn text(ui: &Ui, at: Pos2, align: Align2, label: &str, size: f32, bold: bool, color: Color32) {
    ui.painter().text(at, align, label, font(size, bold), color);
}
pub fn surface(ui: &Ui, rect: Rect, radius: u8, fill: Color32, border: Color32) {
    ui.painter().rect(
        rect,
        radius,
        fill,
        Stroke::new(1f32, border),
        StrokeKind::Inside,
    );
}
pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0., 1.);
    Color32::from_rgba_unmultiplied(
        (a.r() as f32 + (b.r() as f32 - a.r() as f32) * t).round() as u8,
        (a.g() as f32 + (b.g() as f32 - a.g() as f32) * t).round() as u8,
        (a.b() as f32 + (b.b() as f32 - a.b() as f32) * t).round() as u8,
        (a.a() as f32 + (b.a() as f32 - a.a() as f32) * t).round() as u8,
    )
}
pub fn menu_frame(p: Palette) -> Frame {
    Frame::new()
        .fill(p.raised)
        .stroke(Stroke::new(1f32, p.border))
        .corner_radius(10)
        .inner_margin(6)
}
pub fn hit(
    ui: &mut Ui,
    rect: Rect,
    id: impl std::hash::Hash,
    p: Palette,
    selected: bool,
) -> Response {
    let wid = ui.make_persistent_id(id);
    let response = ui
        .interact(rect, wid, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let anim = if cfg!(any(test, feature = "ui-check")) {
        if selected || response.hovered() {
            1.0
        } else {
            0.0
        }
    } else {
        ui.ctx()
            .animate_bool_with_time(wid.with("hov"), selected || response.hovered(), 0.12)
    };
    if anim > 0.01 {
        let base = if selected { p.selected } else { p.hover };
        ui.painter()
            .rect_filled(rect, 7, base.gamma_multiply(anim));
    }
    response
}
pub fn region<T>(ui: &mut Ui, rect: Rect, id: &str, f: impl FnOnce(&mut Ui) -> T) -> T {
    ui.scope_builder(UiBuilder::new().id_salt(id).max_rect(rect), |ui| {
        ui.shrink_clip_rect(rect);
        f(ui)
    })
    .inner
}
pub struct Assets {
    images: HashMap<String, TextureHandle>,
}
impl Assets {
    pub fn new(ctx: &Context) -> Self {
        let mut defs = FontDefinitions::default();
        let dir = PathBuf::from(std::env::var_os("WINDIR").unwrap_or_default()).join("Fonts");
        for (name, file) in [
            ("regular", "segoeui.ttf"),
            ("semibold", "seguisb.ttf"),
            ("code", "consola.ttf"),
        ] {
            if let Ok(bytes) = fs::read(dir.join(file)) {
                defs.font_data
                    .insert(name.into(), FontData::from_owned(bytes).into());
                let family = match name {
                    "regular" => FontFamily::Proportional,
                    "code" => FontFamily::Monospace,
                    _ => FontFamily::Name(name.into()),
                };
                defs.families
                    .entry(family)
                    .or_default()
                    .insert(0, name.into());
            }
        }
        let fallback = defs.families[&FontFamily::Proportional].clone();
        defs.families
            .entry(FontFamily::Name("semibold".into()))
            .or_default()
            .extend(fallback);
        for (name, file) in [("symbols", "seguisym.ttf"), ("emoji", "seguiemj.ttf")] {
            if let Ok(bytes) = fs::read(dir.join(file)) {
                defs.font_data
                    .insert(name.into(), FontData::from_owned(bytes).into());
                for family in [
                    FontFamily::Proportional,
                    FontFamily::Name("semibold".into()),
                    FontFamily::Monospace,
                ] {
                    defs.families.entry(family).or_default().push(name.into());
                }
            }
        }
        ctx.set_fonts(defs);
        ctx.style_mut(|s| {
            s.text_styles.insert(TextStyle::Body, font(14., false));
            s.text_styles.insert(TextStyle::Button, font(13., false));
            s.spacing.button_padding = vec2(9., 6.);
            s.spacing.item_spacing = vec2(8., 6.);
            s.interaction.selectable_labels = true;
            s.animation_time = 0.075;
        });
        let mut images = HashMap::new();
        for set in ["icons", "setupIcons"] {
            for (name, path) in DATA[set].as_object().unwrap() {
                let svg = format!(
                    r#"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 24 24" fill="none" stroke="white" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round">{}</svg>"#,
                    path.as_str().unwrap().replace("currentColor", "white")
                );
                if let Ok(tree) = resvg::usvg::Tree::from_str(&svg, &Default::default()) {
                    let mut pixels = resvg::tiny_skia::Pixmap::new(48, 48).unwrap();
                    resvg::render(&tree, Default::default(), &mut pixels.as_mut());
                    images.insert(
                        name.clone(),
                        ctx.load_texture(
                            name,
                            ColorImage::from_rgba_premultiplied([48, 48], pixels.data()),
                            TextureOptions::LINEAR,
                        ),
                    );
                }
            }
        }
        for (name, bytes) in [
            (
                "bytedance",
                include_bytes!("../../../public/assets/model-icons/bytedance.svg").as_slice(),
            ),
            (
                "claude",
                include_bytes!("../../../public/assets/model-icons/claude.svg").as_slice(),
            ),
            (
                "deepseek",
                include_bytes!("../../../public/assets/model-icons/deepseek.svg").as_slice(),
            ),
            (
                "gemini",
                include_bytes!("../../../public/assets/model-icons/gemini.svg").as_slice(),
            ),
            (
                "grok",
                include_bytes!("../../../public/assets/model-icons/grok.svg").as_slice(),
            ),
            (
                "kimi",
                include_bytes!("../../../public/assets/model-icons/kimi.svg").as_slice(),
            ),
            (
                "openai",
                include_bytes!("../../../public/assets/model-icons/openai.svg").as_slice(),
            ),
            (
                "zai",
                include_bytes!("../../../public/assets/model-icons/zai.svg").as_slice(),
            ),
        ] {
            if let Ok(tree) = resvg::usvg::Tree::from_data(bytes, &Default::default()) {
                let mut pixels = resvg::tiny_skia::Pixmap::new(48, 48).unwrap();
                let scale = resvg::tiny_skia::Transform::from_scale(
                    48. / tree.size().width(),
                    48. / tree.size().height(),
                );
                resvg::render(&tree, scale, &mut pixels.as_mut());
                images.insert(
                    name.to_owned(),
                    ctx.load_texture(
                        name,
                        ColorImage::from_rgba_premultiplied([48, 48], pixels.data()),
                        TextureOptions::LINEAR,
                    ),
                );
            }
        }
        let logo =
            image::load_from_memory(include_bytes!("../../../src/assets/nextllms-logo.webp"))
                .unwrap()
                .thumbnail(128, 128)
                .to_rgba8();
        images.insert(
            "logo".into(),
            ctx.load_texture(
                "logo",
                ColorImage::from_rgba_unmultiplied(
                    [logo.width() as usize, logo.height() as usize],
                    &logo,
                ),
                TextureOptions::LINEAR,
            ),
        );
        Self { images }
    }
    pub fn small(&self, ui: &mut Ui, name: &str, p: Palette) -> Response {
        let (rect, res) = ui.allocate_exact_size(vec2(22., 22.), Sense::click());
        let anim = if cfg!(any(test, feature = "ui-check")) {
            if res.hovered() { 1.0 } else { 0.0 }
        } else {
            ui.ctx()
                .animate_bool_with_time(res.id.with("smhov"), res.hovered(), 0.11)
        };
        if anim > 0.01 {
            ui.painter()
                .rect_filled(rect, 6, p.hover.gamma_multiply(anim));
        }
        self.icon(ui, rect.center(), name, 14., lerp_color(p.muted, p.text, anim));
        res.on_hover_cursor(CursorIcon::PointingHand)
    }
    pub fn icon(&self, ui: &Ui, at: Pos2, name: &str, size: f32, color: Color32) {
        if let Some(t) = self.images.get(name) {
            ui.painter().image(
                t.id(),
                Rect::from_center_size(at, Vec2::splat(size)),
                r(0., 0., 1., 1.),
                color,
            );
        }
    }
    pub fn row(
        &self,
        ui: &mut Ui,
        rect: Rect,
        name: &str,
        label: &str,
        p: Palette,
        selected: bool,
    ) -> Response {
        let res = hit(
            ui,
            rect,
            (name, label),
            if name == "plus" && p.dark {
                Palette {
                    selected: Color32::from_rgb(43, 44, 46),
                    ..p
                }
            } else {
                p
            },
            selected,
        );
        self.icon(ui, rect.left_center() + vec2(18., 0.), name, 18., p.text);
        text(
            ui,
            rect.left_center() + vec2(36., 0.),
            Align2::LEFT_CENTER,
            label,
            13.,
            selected,
            p.text,
        );
        res
    }
}

impl Desktop {
    pub(super) fn account_avatar(
        &self,
        ui: &Ui,
        center: Pos2,
        radius: f32,
        p: Palette,
        initials: &str,
    ) {
        use base64::Engine;
        let user = if self.session["accountUser"].is_object() {
            &self.session["accountUser"]
        } else {
            &self.session["user"]
        };
        let source = user["profile"]["avatarDataUrl"]
            .as_str()
            .filter(|s| !s.is_empty())
            .or_else(|| user["avatarDataUrl"].as_str())
            .unwrap_or_default();
        let texture = if !source.is_empty() && source.len() <= 2_800_000 {
            let hash = Id::new(source);
            let id = Id::new("account-avatar");
            let cached = ui.data(|d| d.get_temp::<(Id, Option<TextureHandle>)>(id));
            if let Some((_, texture)) = cached.filter(|(key, _)| *key == hash) {
                texture
            } else {
                let decoded = (|| {
                    let (kind, data) = source.split_once(',')?;
                    if !matches!(
                        kind,
                        "data:image/png;base64"
                            | "data:image/jpeg;base64"
                            | "data:image/webp;base64"
                    ) {
                        return None;
                    }
                    let bytes = base64::engine::general_purpose::STANDARD
                        .decode(data)
                        .ok()?;
                    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
                        .with_guessed_format()
                        .ok()?;
                    let mut limits = image::Limits::default();
                    limits.max_image_width = Some(2048);
                    limits.max_image_height = Some(2048);
                    limits.max_alloc = Some(32 * 1024 * 1024);
                    reader.limits(limits);
                    let img = reader.decode().ok()?.thumbnail(100, 100).to_rgba8();
                    Some(ui.ctx().load_texture(
                        "avatar",
                        ColorImage::from_rgba_unmultiplied(
                            [img.width() as usize, img.height() as usize],
                            &img,
                        ),
                        TextureOptions::LINEAR,
                    ))
                })();
                ui.data_mut(|d| d.insert_temp(id, (hash, decoded.clone())));
                decoded
            }
        } else {
            None
        };
        if let Some(texture) = texture {
            let mut mesh = Mesh::with_texture(texture.id());
            mesh.vertices.push(egui::epaint::Vertex {
                pos: center,
                uv: pos2(0.5, 0.5),
                color: Color32::WHITE,
            });
            let ratio = texture.aspect_ratio();
            for i in 0..=48 {
                let angle = i as f32 * std::f32::consts::TAU / 48.;
                let edge = vec2(angle.cos(), angle.sin());
                let uv = pos2(
                    0.5 + edge.x * 0.5 / ratio.max(1.),
                    0.5 + edge.y * 0.5 * ratio.min(1.),
                );
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: center + edge * radius,
                    uv,
                    color: Color32::WHITE,
                });
                if i > 0 {
                    mesh.add_triangle(0, i, i + 1);
                }
            }
            ui.painter().add(mesh);
        } else {
            ui.painter().circle_filled(center, radius, p.selected);
            text(
                ui,
                center,
                Align2::CENTER_CENTER,
                initials,
                13.,
                true,
                p.text,
            );
        }
    }
}
