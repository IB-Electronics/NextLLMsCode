use super::*;
pub(super) fn markdown(ui: &mut Ui, source: &str, p: Palette, size: f32) {
    use pulldown_cmark::{Event, Parser, Tag, TagEnd};
    let flush_job = |ui: &mut Ui, mut job: egui::text::LayoutJob| {
        let trimmed_len = job.text.trim_end_matches(['\n', '\r']).len();
        if trimmed_len < job.text.len() {
            job.text.truncate(trimmed_len);
            job.sections.retain_mut(|section| {
                if section.byte_range.start >= trimmed_len {
                    false
                } else {
                    section.byte_range.end = section.byte_range.end.min(trimmed_len);
                    true
                }
            });
        }
        if !job.text.trim_matches(['\n', '\r']).is_empty() {
            job.wrap.max_width = ui.available_width();
            let layout = ui.fonts_mut(|f| f.layout_job(job));
            ui.add(Label::new(layout).selectable(true));
        }
    };
    let mut job = egui::text::LayoutJob::default();
    let mut bold = false;
    let mut italic = false;
    let mut code = false;
    let mut heading = false;
    for event in Parser::new(source) {
        let mut inline = false;
        let s = match event {
            Event::Text(s) | Event::Html(s) | Event::InlineHtml(s) => s.into_string(),
            Event::Code(s) => {
                inline = true;
                s.into_string()
            }
            Event::Start(Tag::Strong) => {
                bold = true;
                continue;
            }
            Event::End(TagEnd::Strong) => {
                bold = false;
                continue;
            }
            Event::Start(Tag::Emphasis) => {
                italic = true;
                continue;
            }
            Event::End(TagEnd::Emphasis) => {
                italic = false;
                continue;
            }
            Event::Start(Tag::Heading { .. }) => {
                heading = true;
                continue;
            }
            Event::End(TagEnd::Heading(_)) => {
                heading = false;
                "\n\n".into()
            }
            Event::Start(Tag::CodeBlock(_)) => {
                code = true;
                continue;
            }
            Event::End(TagEnd::CodeBlock) => {
                code = false;
                "\n".into()
            }
            Event::Start(Tag::Item) => " •  ".into(),
            Event::End(TagEnd::Item) | Event::SoftBreak | Event::HardBreak => "\n".into(),
            Event::End(TagEnd::Paragraph) => "\n\n".into(),
            Event::Rule => {
                flush_job(ui, std::mem::take(&mut job));
                let (rect, _) = ui.allocate_exact_size(
                    vec2(ui.available_width().max(20.), 16.),
                    Sense::hover(),
                );
                ui.painter().hline(
                    rect.x_range(),
                    rect.center().y,
                    Stroke::new(1.0_f32, p.line),
                );
                continue;
            }
            _ => continue,
        };
        let mono = code || inline;
        job.append(
            &s,
            0.,
            TextFormat {
                font_id: if mono {
                    FontId::monospace(size - 1.)
                } else {
                    font(if heading { size + 3. } else { size }, heading || bold)
                },
                italics: italic,
                color: if mono && p.dark {
                    Color32::from_rgb(175, 200, 248)
                } else {
                    p.text
                },
                background: if code { p.raised } else { Color32::TRANSPARENT },
                valign: if inline { Align::Center } else { Align::BOTTOM },
                line_height: Some(size * 1.52),
                ..Default::default()
            },
        );
    }
    flush_job(ui, job);
}
fn provider(id: &str) -> (&'static str, &'static str) {
    match id.split('/').next().unwrap_or("") {
        "openai" => ("OpenAI", "openai"),
        "anthropic" => ("Anthropic", "claude"),
        "google" => ("Google", "gemini"),
        "deepseek" => ("DeepSeek", "deepseek"),
        "moonshotai" | "moonshot" => ("Kimi", "kimi"),
        "x-ai" => ("xAI", "grok"),
        "z-ai" | "zai" | "zhipu" => ("Z.AI", "zai"),
        "bytedance" => ("ByteDance", "bytedance"),
        "gateway" => ("Gateway", ""),
        "cohere" => ("Cohere", ""),
        "nextllms" => ("Auto Router", ""),
        _ => ("AI", ""),
    }
}
fn gateway_model_icon(label: &str) -> &'static str {
    let lower = label.to_ascii_lowercase();
    if lower.contains("deepseek") {
        "deepseek"
    } else if lower.contains("claude") {
        "claude"
    } else if lower.contains("gpt") || lower.contains("o1-") || lower.contains("o3-") || lower.contains("o4-") {
        "openai"
    } else if lower.contains("gemini") {
        "gemini"
    } else if lower.contains("grok") {
        "grok"
    } else if lower.contains("kimi") || lower.contains("moonshot") {
        "kimi"
    } else if lower.contains("glm") || lower.contains("zai") || lower.contains("zhipu") {
        "zai"
    } else if lower.contains("doubao") || lower.contains("seed") {
        "bytedance"
    } else {
        "gateway"
    }
}
fn effort_key(s: &str) -> &'static str {
    match s {
        "low" => "chat.effortLow",
        "medium" => "chat.effortMedium",
        "high" => "chat.effortHigh",
        "xhigh" => "chat.effortXHigh",
        "max" => "chat.effortMax",
        _ => "chat.effortAuto",
    }
}
fn effort_desc_key(s: &str) -> &'static str {
    match s {
        "low" => "chat.effortLowDesc",
        "medium" => "chat.effortMediumDesc",
        "high" => "chat.effortHighDesc",
        "xhigh" => "chat.effortXHighDesc",
        "max" => "chat.effortMaxDesc",
        _ => "chat.effortAutoDesc",
    }
}
fn format_tok_count(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push('.');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}
impl Desktop {
    fn save_mode(&mut self) {
        if !self.id.is_empty() {
            self.prefs
                .models
                .insert(self.id.clone(), (self.model.clone(), self.effort.clone()));
            self.prefs
                .permissions
                .insert(self.id.clone(), self.permission);
        }
    }
    pub fn attach(&mut self) {
        match choose_attachments(self.app.state()) {
            Ok(files) => self.attachments.extend(files.into_iter().map(|f| json!(f))),
            Err(e) => self.error = e,
        }
    }
    pub fn paste_image(&mut self) {
        use base64::Engine;
        let Ok(mut clipboard) = arboard::Clipboard::new() else {
            return;
        };
        let Ok(img) = clipboard.get_image() else {
            return;
        };
        if img.width.saturating_mul(img.height) > 16_000_000 {
            return;
        }
        let Some(buffer) =
            image::RgbaImage::from_raw(img.width as u32, img.height as u32, img.bytes.into_owned())
        else {
            return;
        };
        let mut out = std::io::Cursor::new(Vec::new());
        if buffer.write_to(&mut out, image::ImageFormat::Png).is_err() {
            return;
        }
        match stage_pasted_image(
            self.app.state(),
            "image.png".into(),
            base64::engine::general_purpose::STANDARD.encode(out.into_inner()),
        ) {
            Ok(f) => self.attachments.push(json!(f)),
            Err(e) => self.error = e,
        }
    }
    pub fn send(&mut self) {
        if self.offline
            || self.gateway_pending
            || self.busy
            || self.download.is_some()
            || self.draft.trim().is_empty()
            || self.model.is_empty()
        {
            return;
        }
        if self.draft.trim() == "/compact"
            && (self.id.is_empty() || self.messages.len() < 2 || !self.attachments.is_empty())
        {
            self.error = self.t("chat.compactRequirements").into();
            return;
        }
        self.error.clear();
        if self.id.is_empty() {
            self.cancel = Default::default();
            self.busy = true;
            job(&self.app, "create", |a| async move {
                create_chat(a.clone(), a.state()).await
            });
            return;
        }
        self.busy = true;
        self.live.clear();
        self.activity.clear();
        self.stream = auth::random_token();
        self.cancel = Default::default();
        let prompt = std::mem::take(&mut self.draft).trim().to_owned();
        self.messages.push(json!({"role":"user","content":prompt}));
        self.save_mode();
        let turn = tools::Turn {
            id: self.id.clone(),
            project: self.project.clone(),
            model: self.model.clone(),
            effort: self.effort.clone(),
            stream: self.stream.clone(),
            plan: std::mem::take(&mut self.plan),
            goal: std::mem::take(&mut self.goal),
            prompt,
            attachments: self
                .attachments
                .drain(..)
                .map(|v| string(&v, "id"))
                .collect(),
            instructions: self.prefs.custom_instructions.clone(),
            rules: self.prefs.default_instructions
                && self.prefs.include_project_instructions.get(&self.project) == Some(&true),
            auto_edit: self.permission != 0,
            approvals: self.platform.sender.clone(),
            cancel: self.cancel.clone(),
        };
        job(&self.app, "turn", move |a| turn.run(a));
    }
    fn stop(&mut self) {
        if !self.editor.task_id.is_empty() {
            let _ = cancel_agent_command(self.app.state(), self.editor.task_id.clone());
            return;
        }
        self.cancel.store(true, Ordering::Release);
        self.pending = None;
        let id = self.id.clone();
        let _ = cancel_agent_command(self.app.state(), self.stream.clone());
        if !id.is_empty() {
            job(&self.app, "stopped", move |a| async move {
                stop_chat(a.clone(), a.state(), id).await
            })
        }
    }
    pub fn conversation(&mut self, ui: &mut Ui, rect: Rect, p: Palette) {
        region(ui, rect, "messages", |ui| {
            ScrollArea::vertical()
                .id_salt(&self.id)
                .scroll_bar_visibility(scroll_area::ScrollBarVisibility::AlwaysHidden)
                .stick_to_bottom(self.prefs.auto_scroll)
                .show(ui, |ui| {
                    ui.set_width(rect.width());
                    ui.add_space(34.);
                    let mut steps = vec![];
                    let messages = std::mem::take(&mut self.messages);
                    for (index, m) in messages.iter().enumerate() {
                        if let Some(changes) = self.prefs.changes.get(&self.id) {
                            for (_, before, after) in changes.iter().filter(|v| v.0 == index) {
                                ui.vertical_centered(|ui| {
                                    ui.weak(format!("{before}   →   {after}"));
                                });
                            }
                        }
                        let content = m["content"].as_str().unwrap_or("");
                        if m["role"] == "user" {
                            steps.clear();
                            ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                                ui.add_space(24.);
                                Frame::new()
                                    .fill(p.raised)
                                    .corner_radius(14)
                                    .inner_margin(Margin::symmetric(15, 10))
                                    .show(ui, |ui| {
                                        ui.set_max_width(rect.width() * 0.80 - 30.);
                                        let mut job = egui::text::LayoutJob::default();
                                        job.append(
                                            content,
                                            0.,
                                            TextFormat {
                                                font_id: font(self.prefs.font_size as f32, false),
                                                color: p.text,
                                                line_height: Some(
                                                    self.prefs.font_size as f32 * 1.62,
                                                ),
                                                ..Default::default()
                                            },
                                        );
                                        ui.with_layout(Layout::top_down(Align::Min), |ui| {
                                            let max_line = content
                                                .lines()
                                                .map(|line| {
                                                    ui.painter()
                                                        .layout_no_wrap(
                                                            line.into(),
                                                            font(self.prefs.font_size as f32, false),
                                                            p.text,
                                                        )
                                                        .size()
                                                        .x
                                                })
                                                .fold(0f32, f32::max);
                                            let bubble_w =
                                                max_line.min(rect.width() * 0.80 - 30.) + 1.;
                                            ui.set_width(bubble_w);
                                            ui.add(Label::new(job).wrap().selectable(true));
                                        });
                                    });
                            });
                            ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                                ui.add_space(24.);
                                if self.assets.small(ui, "edit", p).clicked() {
                                    self.draft = content.into();
                                    self.focus = true
                                }
                                let u_copied = self
                                    .copied_user
                                    .filter(|(i, at)| *i == index && at.elapsed() < Duration::from_millis(1600))
                                    .map(|(_, at)| at.elapsed().as_secs_f32());
                                if let Some(elapsed) = u_copied {
                                    ui.ctx().request_repaint();
                                    let alpha = (1.0 - ((elapsed - 1.1).max(0.) / 0.5)).clamp(0., 1.);
                                    let ok = Color32::from_rgb(56, 165, 118).gamma_multiply(alpha);
                                    let (rect, res) = ui.allocate_exact_size(vec2(22., 22.), Sense::click());
                                    self.assets.icon(ui, rect.center(), "check", 14., ok);
                                    if res.clicked() {
                                        ui.ctx().copy_text(content.into());
                                        self.copied_user = Some((index, Instant::now()));
                                    }
                                } else if self.assets.small(ui, "copy", p).clicked() {
                                    ui.ctx().copy_text(content.into());
                                    self.copied_user = Some((index, Instant::now()));
                                }
                            });
                        } else {
                            if self.rendered.len() <= index {
                                self.rendered.resize_with(index + 1, || None);
                            }
                            let reply = self.rendered[index]
                                .get_or_insert_with(|| std::sync::Arc::new(tools::parse(content)))
                                .clone();
                            if !reply.steps.is_empty() {
                                steps = reply.steps.clone();
                            }
                            ui.horizontal(|ui| {
                                ui.add_space(16.);
                                ui.vertical(|ui| {
                                    ui.set_width(rect.width() - 48.);
                                    if reply.text.trim().is_empty()
                                        && reply.calls.is_empty()
                                        && reply.steps.is_empty()
                                    {
                                        ui.weak(self.t("gateway.emptyReply"));
                                    } else {
                                        markdown(ui, &reply.text, p, self.prefs.font_size as f32);
                                    }
                                    if m["responseMetrics"]["projectRequired"] == true {
                                        ui.label(self.t("chat.projectRequired"));
                                    }
                                    if !reply.calls.is_empty() {
                                        ui.push_id(index, |ui| {
                                            ui.collapsing(
                                                format!(
                                                    "{}  {}",
                                                    self.t("chat.toolDetails"),
                                                    reply.calls.len()
                                                ),
                                                |ui| {
                                                    for action in &reply.calls {
                                                        self.action_label(ui, action)
                                                    }
                                                },
                                            )
                                        });
                                    }
                                    ui.add_space(4.);
                                    ui.horizontal(|ui| {
                                        let m_copied = self
                                            .copied_msg
                                            .filter(|(i, at)| *i == index && at.elapsed() < Duration::from_millis(1600))
                                            .map(|(_, at)| at.elapsed().as_secs_f32());
                                        if let Some(elapsed) = m_copied {
                                            ui.ctx().request_repaint();
                                            let fade = (1.0 - ((elapsed - 1.1).max(0.) / 0.5)).clamp(0., 1.);
                                            let pop = (elapsed / 0.14).clamp(0., 1.);
                                            let ok_color = Color32::from_rgb(56, 165, 118).gamma_multiply(fade);
                                            let (rect, res) = ui.allocate_exact_size(vec2(22., 22.), Sense::click());
                                            self.assets.icon(ui, rect.center(), "check", 11. + 3.5 * pop, ok_color);
                                            ui.label(
                                                RichText::new(self.t("response.copied"))
                                                    .font(font(11.5, false))
                                                    .color(ok_color),
                                            );
                                            if res.on_hover_text(self.t("response.copy")).clicked() {
                                                ui.ctx().copy_text(reply.text.clone());
                                                self.copied_msg = Some((index, Instant::now()));
                                            }
                                        } else if self
                                            .assets
                                            .small(ui, "copy", p)
                                            .on_hover_text(self.t("response.copy"))
                                            .clicked()
                                        {
                                            ui.ctx().copy_text(reply.text.clone());
                                            self.copied_msg = Some((index, Instant::now()));
                                        }
                                        if self
                                            .assets
                                            .small(ui, "info", p)
                                            .on_hover_text(self.t("response.details"))
                                            .clicked()
                                        {
                                            let mut details = if m["responseMetrics"].is_object() {
                                                m["responseMetrics"].clone()
                                            } else {
                                                json!({})
                                            };
                                            if !m["createdAt"].is_null() {
                                                details["_createdAt"] = m["createdAt"].clone();
                                            }
                                            details["_outputChars"] =
                                                json!(reply.text.chars().count());
                                            details["_outputWords"] =
                                                json!(reply.text.split_whitespace().count());
                                            details["_outputLines"] =
                                                json!(reply.text.lines().count());
                                            details["_toolCalls"] = json!(reply.calls.len());
                                            self.selection = details;
                                            self.details_copied = None;
                                            self.open_dialog(Dialog::Details);
                                        }
                                    });
                                });
                            });
                        }
                        ui.add_space(22.);
                    }
                    self.messages = messages;
                    if let Some(changes) = self.prefs.changes.get(&self.id) {
                        for (_, before, after) in
                            changes.iter().filter(|v| v.0 == self.messages.len())
                        {
                            ui.vertical_centered(|ui| {
                                ui.weak(format!("{before}   →   {after}"));
                            });
                        }
                    }
                    if self.busy || !self.live.is_empty() {
                        if self.busy {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.weak(self.t("chat.working"));
                            });
                        }
                        for a in self.activity.iter().rev().take(4).rev() {
                            self.action_label(ui, a)
                        }
                        let response = tools::parse(&self.live);
                        markdown(ui, &response.text, p, self.prefs.font_size as f32);
                        if !response.steps.is_empty() {
                            steps = response.steps;
                        }
                    }
                    if !steps.is_empty() {
                        Frame::group(ui.style())
                            .fill(p.raised)
                            .corner_radius(9)
                            .show(ui, |ui| {
                                ui.set_min_width(rect.width() - 24.);
                                for s in &steps {
                                    ui.horizontal(|ui| {
                                        match s["status"].as_str() {
                                            Some("done") => {
                                                ui.weak("✓");
                                            }
                                            Some("in_progress") => {
                                                ui.spinner();
                                            }
                                            _ => {
                                                ui.weak("○");
                                            }
                                        }
                                        ui.label(string(s, "title"));
                                    });
                                }
                            });
                        if !self.busy
                            && steps.iter().all(|s| s["status"] == "pending")
                            && ui.button(self.t("chat.approvePlan")).clicked()
                        {
                            self.plan = false;
                            self.draft = match self.prefs.language.as_str() {
                                "de" => "Setze den vorgeschlagenen Plan um.",
                                "tr" => "Önerilen planı uygula.",
                                _ => "Implement the proposed plan.",
                            }
                            .into();
                            self.send()
                        }
                    }
                    if !self.busy && !self.undo.is_empty() {
                        let (id, path) = self.undo.last().unwrap().clone();
                        if ui.button(format!("↶  {path}")).clicked() {
                            let a = &self.app;
                            match undo_agent_change(
                                a.state(),
                                a.state(),
                                a.state(),
                                a.state(),
                                self.project.clone(),
                                id,
                            ) {
                                Ok(_) => {
                                    self.undo.pop();
                                }
                                Err(e) => self.error = e,
                            }
                        }
                    }
                });
        });
    }
    fn action_label(&self, ui: &mut Ui, a: &Value) {
        let label = self.t(&format!("chat.activity.{}", string(a, "type")));
        let subject = ["path", "program", "query"]
            .iter()
            .find_map(|k| a[*k].as_str())
            .unwrap_or("");
        ui.weak(format!("{label}  {subject}"));
    }
    pub fn composer(&mut self, ui: &mut Ui, rect: Rect, p: Palette) {
        let x = rect.left() + 11.;
        let y = rect.bottom() - if self.id.is_empty() { 33. } else { 23. };
        let right = rect.right() - 10.;
        let input_id = Id::new("prompt");
        surface(
            ui,
            rect,
            14,
            p.field,
            if ui.memory(|m| m.has_focus(input_id)) {
                p.muted
            } else {
                p.border
            },
        );
        let mut top = rect.top() + if self.id.is_empty() { 16. } else { 12. };
        if !self.attachments.is_empty() {
            let mut del = None;
            region(
                ui,
                r(x, top, rect.width() - 24., 96.),
                "attachments",
                |ui| {
                    ScrollArea::horizontal().show(ui, |ui| {
                        ui.horizontal(|ui| {
                            for (i, f) in self.attachments.iter().enumerate() {
                                let name = string(f, "name");
                                let res = if let Some(url) = f["previewUrl"].as_str() {
                                    use base64::Engine;
                                    let texture = ui
                                        .ctx()
                                        .data_mut(|d| {
                                            d.get_temp::<TextureHandle>(Id::new(string(f, "id")))
                                        })
                                        .or_else(|| {
                                            let bytes = base64::engine::general_purpose::STANDARD
                                                .decode(url.split_once(',')?.1)
                                                .ok()?;
                                            let img = image::load_from_memory(&bytes)
                                                .ok()?
                                                .thumbnail(180, 180)
                                                .to_rgba8();
                                            let t = ui.ctx().load_texture(
                                                &name,
                                                ColorImage::from_rgba_unmultiplied(
                                                    [img.width() as usize, img.height() as usize],
                                                    &img,
                                                ),
                                                TextureOptions::LINEAR,
                                            );
                                            ui.ctx().data_mut(|d| {
                                                d.insert_temp(Id::new(string(f, "id")), t.clone())
                                            });
                                            Some(t)
                                        });
                                    if let Some(t) = texture {
                                        ui.add(
                                            egui::Image::new(&t)
                                                .fit_to_exact_size(Vec2::splat(88.))
                                                .corner_radius(10)
                                                .sense(Sense::click()),
                                        )
                                    } else {
                                        ui.button(&name)
                                    }
                                } else {
                                    ui.add_sized([100., 88.], Button::new(&name))
                                };
                                text(
                                    ui,
                                    res.rect.right_top() + vec2(-9., 9.),
                                    Align2::CENTER_CENTER,
                                    "×",
                                    15.,
                                    true,
                                    p.text,
                                );
                                if res.on_hover_text(&name).clicked() {
                                    del = Some(i)
                                }
                            }
                        });
                    });
                },
            );
            if let Some(i) = del {
                let f = self.attachments.remove(i);
                let _ = remove_attachment(self.app.state(), string(&f, "id"));
            }
            top += 100.;
        }
        let enter = ui.memory(|m| m.has_focus(input_id))
            && self.dialog == Dialog::None
            && ui.input_mut(|i| {
                i.consume_key(
                    if self.prefs.enter_to_send {
                        Modifiers::NONE
                    } else {
                        Modifiers::CTRL
                    },
                    Key::Enter,
                )
            });
        region(
            ui,
            r(x + 3., top, rect.width() - 30., (y - 14. - top).max(22.)),
            "draft",
            |ui| {
                ScrollArea::vertical().stick_to_bottom(true).show(ui, |ui| {
                    let res = ui.add(
                        TextEdit::multiline(&mut self.draft)
                            .id(input_id)
                            .desired_width(f32::INFINITY)
                            .desired_rows(1)
                            .font(font(14., false))
                            .frame(false)
                            .margin(0)
                            .hint_text(
                                RichText::new(translate(&self.prefs.language, "chat.placeholder"))
                                    .font(font(14., false))
                                    .color(p.muted),
                            ),
                    );
                    if self.focus && self.dialog == Dialog::None {
                        res.request_focus();
                        self.focus = false
                    }
                });
            },
        );
        let plus = hit(ui, r(x, y - 15., 30., 30.), "add", p, false);
        self.assets
            .icon(ui, plus.rect.center(), "plus", 19., p.muted);
        Popup::menu(&plus)
            .frame(menu_frame(p))
            .width(232.)
            .show(|ui| {
            for (i, (icon, key)) in [
                ("paperclip", "chat.addFiles"),
                ("target", "chat.goal"),
                ("bulb", "chat.plan"),
            ]
            .iter()
            .enumerate()
            {
                let rect = ui.allocate_space(vec2(225., 30.)).1;
                if self
                    .assets
                    .row(ui, rect, icon, self.t(key), p, false)
                    .clicked()
                {
                    match i {
                        0 => self.attach(),
                        1 => {
                            self.goal = !self.goal;
                            self.plan = false
                        }
                        _ => {
                            self.plan = !self.plan;
                            self.goal = false
                        }
                    }
                    ui.close();
                    self.focus = true;
                }
            }
        });
        let mut left = x + 40.;
        if self.plan || self.goal {
            let mode = hit(ui, r(left, y - 14., 77., 28.), "mode", p, true);
            self.assets.icon(
                ui,
                pos2(left + 13., y),
                if mode.hovered() {
                    "close"
                } else if self.plan {
                    "bulb"
                } else {
                    "target"
                },
                16.,
                p.text,
            );
            text(
                ui,
                pos2(left + 25., y),
                Align2::LEFT_CENTER,
                self.t(if self.plan { "chat.plan" } else { "chat.goal" }),
                12.,
                false,
                p.text,
            );
            if mode.clicked() {
                self.plan = false;
                self.goal = false
            }
            left += 79.;
        }
        let model = array(&self.session["models"])
            .iter()
            .find(|v| v["id"] == self.model)
            .cloned()
            .unwrap_or_default();
        let efforts = array(&model["reasoning"]["efforts"]);
        if !efforts.is_empty() && !efforts.iter().any(|e| e == &self.effort) {
            self.effort = efforts[0].as_str().unwrap_or("low").into()
        }
        let name = string(&model, "name");
        let mw = (ui
            .painter()
            .layout_no_wrap(name.clone(), font(12., true), p.text)
            .size()
            .x
            + 32.)
            .min(rect.width() * 0.44);
        let model_rect = r(right - 34. - mw, y - 14., mw, 28.);
        let project = self
            .projects
            .iter()
            .find(|v| v.id == self.project)
            .map(|v| v.name.as_str())
            .unwrap_or(self.t("chat.noProject"));
        let pw = (ui
            .painter()
            .layout_no_wrap(project.into(), font(12., false), p.text)
            .size()
            .x
            + 46.)
            .min((model_rect.left() - left - 4.).max(26.));
        let project_btn = hit(ui, r(left, y - 14., pw, 28.), "project", p, false);
        self.assets
            .icon(ui, pos2(left + 12., y), "folder", 14., p.muted);
        if pw > 46. {
            ui.painter()
                .with_clip_rect(r(left + 23., y - 13., pw - 24., 26.))
                .text(
                    pos2(left + 23., y),
                    Align2::LEFT_CENTER,
                    project,
                    font(12., false),
                    p.muted,
                );
        }
        if pw > 46. {
            self.assets
                .icon(ui, pos2(left + pw - 10., y), "down", 12., p.muted);
        }
        Popup::menu(&project_btn)
            .frame(
                Frame::new()
                    .fill(p.raised)
                    .stroke(Stroke::new(1f32, p.border))
                    .corner_radius(10)
                    .inner_margin(6),
            )
            .show(|ui| {
                let mut pick = None;
                let width = 220.;
                ScrollArea::vertical().max_height(240.).show(ui, |ui| {
                    for project in &self.projects {
                        let row = ui.allocate_space(vec2(width, 32.)).1;
                        ui.scope_builder(UiBuilder::new().id_salt(&project.id), |ui| {
                            let selected = self.project == project.id;
                            let res = self
                                .assets
                                .row(ui, row, "folder", &project.name, p, selected)
                                .on_hover_text(&project.name);
                            if selected {
                                self.assets.icon(
                                    ui,
                                    row.right_center() - vec2(13., 0.),
                                    "check",
                                    14.,
                                    p.text,
                                );
                            }
                            if res.clicked() {
                                pick = Some(project.id.clone());
                                ui.close();
                            }
                        });
                    }
                });
                if !self.projects.is_empty() {
                    ui.separator();
                }
                let create = ui.allocate_space(vec2(width, 32.)).1;
                if self
                    .assets
                    .row(ui, create, "plus", self.t("chat.newProject"), p, false)
                    .clicked()
                {
                    self.project_dialog("");
                    ui.close();
                }
                let row = ui.allocate_space(vec2(width, 32.)).1;
                let selected = self.project.is_empty();
                if self
                    .assets
                    .row(ui, row, "close", self.t("chat.noProject"), p, selected)
                    .clicked()
                {
                    pick = Some(String::new());
                    ui.close();
                }
                if selected {
                    self.assets
                        .icon(ui, row.right_center() - vec2(13., 0.), "check", 14., p.text);
                }
                if let Some(id) = pick {
                    self.set_project(id);
                }
            });
        let model_btn = hit(ui, model_rect, "model", p, false);
        ui.painter().with_clip_rect(model_rect).text(
            model_rect.right_center() - vec2(26., 0.),
            Align2::RIGHT_CENTER,
            &name,
            font(12., true),
            p.text,
        );
        self.assets.icon(
            ui,
            model_rect.right_center() - vec2(13., 0.),
            "down",
            12.,
            p.muted,
        );
        Popup::menu(&model_btn)
            .frame(menu_frame(p).inner_margin(8))
            .width(280.)
            .show(|ui| {
                let hint = self.t("chat.searchModel");
                let mut search_focused = false;
                Frame::new()
                    .fill(p.field)
                    .corner_radius(8)
                    .stroke(Stroke::new(1f32, p.border))
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let icon_rect = ui.allocate_space(vec2(14., 16.)).1;
                            self.assets
                                .icon(ui, icon_rect.center(), "search", 14., p.muted);
                            let search = ui.add(
                                TextEdit::singleline(&mut self.model_filter)
                                    .hint_text(RichText::new(hint).color(p.muted))
                                    .font(font(12.5, false))
                                    .frame(false)
                                    .desired_width(f32::INFINITY),
                            );
                            search_focused = search.has_focus();
                            if model_btn.clicked() {
                                search.request_focus();
                            }
                        });
                    });
                let _ = search_focused;
                ui.add_space(6.);
                ScrollArea::vertical()
                    .id_salt("models")
                    .max_height(280.)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.;
                        let mut group = "";
                        let filter = self.model_filter.to_lowercase();
                        let model_list = &self.session["models"];
                        for m in array(model_list) {
                            let label = string(m, "name");
                            let mid = m["id"].as_str().unwrap_or("");
                            let (brand, logo) = provider(mid);
                            if !label.to_lowercase().contains(&filter)
                                && !brand.to_lowercase().contains(&filter)
                            {
                                continue;
                            }
                            if brand != group {
                                if !group.is_empty() {
                                    ui.add_space(5.);
                                    ui.separator();
                                }
                                group = brand;
                                let head = ui.allocate_space(vec2(264., 22.)).1;
                                text(
                                    ui,
                                    head.left_center() + vec2(8., 0.),
                                    Align2::LEFT_CENTER,
                                    brand,
                                    11.,
                                    true,
                                    p.muted,
                                );
                            }
                            let selected = m["id"] == self.model;
                            let row = ui.allocate_space(vec2(264., 34.)).1;
                            let res = hit(
                                ui,
                                row,
                                ("model", &m["id"].as_str()),
                                p,
                                selected,
                            );
                            let center = row.left_center() + vec2(18., 0.);
                            let resolved_logo = if !logo.is_empty() {
                                logo
                            } else if brand == "Gateway" {
                                gateway_model_icon(&label)
                            } else {
                                "spark"
                            };
                            let tint = if resolved_logo == "gateway" || resolved_logo == "spark" {
                                p.muted
                            } else {
                                Color32::WHITE
                            };
                            self.assets.icon(ui, center, resolved_logo, 18., tint);
                            let text_max = if selected {
                                row.width() - 62.
                            } else {
                                row.width() - 44.
                            };
                            ui.painter()
                                .with_clip_rect(r(row.left() + 36., row.top(), text_max.max(40.), row.height()))
                                .text(
                                    row.left_center() + vec2(36., 0.),
                                    Align2::LEFT_CENTER,
                                    &label,
                                    font(12.5, selected),
                                    p.text,
                                );
                            if selected {
                                self.assets.icon(
                                    ui,
                                    row.right_center() - vec2(14., 0.),
                                    "check",
                                    14.,
                                    p.text,
                                );
                            }
                            if res.clicked() && !self.busy && !selected {
                                ui.close();
                                self.model = string(m, "id");
                                self.context = Value::Null;
                                if !self.messages.is_empty() {
                                    self.prefs
                                        .changes
                                        .entry(self.id.clone())
                                        .or_default()
                                        .push((self.messages.len(), name.clone(), label));
                                }
                                self.model_filter.clear();
                                self.save_mode();
                                self.refresh_context();
                                break;
                            }
                        }
                    });
            });
        let send = hit(ui, r(right - 29., y - 14., 28., 28.), "send", p, false);
        let enabled = !self.draft.trim().is_empty() || self.busy;
        let send_anim = if cfg!(any(test, feature = "ui-check")) {
            if enabled { 1.0 } else { 0.0 }
        } else {
            ui.ctx()
                .animate_bool_with_time(Id::new("send-en"), enabled, 0.14)
        };
        if send_anim > 0.01 {
            ui.painter()
                .circle_filled(send.rect.center(), 14., p.text.gamma_multiply(send_anim));
        }
        self.assets.icon(
            ui,
            send.rect.center(),
            if self.busy { "stop" } else { "send" },
            18.,
            lerp_color(p.muted, p.canvas, send_anim),
        );
        if send.clicked() && self.busy {
            self.stop()
        } else if enter || send.clicked() {
            self.send()
        }
        let y = rect.bottom() + 19.;
        let context = hit(ui, r(right - 20., y - 12., 24., 24.), "context", p, false);
        let ctx_limit = self.context["limit"].as_u64().filter(|&n| n > 0);
        let ctx_used = self.context["lastUsage"]["inputTokens"].as_u64();
        ui.painter()
            .circle_stroke(context.rect.center(), 6.5, Stroke::new(2f32, p.border));
        if let (Some(limit), Some(used)) = (ctx_limit, ctx_used) {
            let frac = (used as f32 / limit as f32).clamp(0.02, 1.0);
            let ring_color = if frac > 0.85 {
                Color32::from_rgb(220, 82, 74)
            } else if frac > 0.65 {
                Color32::from_rgb(220, 148, 60)
            } else {
                p.accent
            };
            let steps = ((frac * 28.).ceil() as usize).max(2);
            let start = -std::f32::consts::FRAC_PI_2;
            let pts: Vec<Pos2> = (0..=steps)
                .map(|i| {
                    let a = start + std::f32::consts::TAU * frac * (i as f32 / steps as f32);
                    context.rect.center() + vec2(a.cos() * 6.5, a.sin() * 6.5)
                })
                .collect();
            ui.painter().add(Shape::line(pts, Stroke::new(2f32, ring_color)));
        }
        if context.clicked() {
            self.refresh_context();
        }
        Popup::menu(&context)
            .frame(menu_frame(p).inner_margin(12))
            .width(290.)
            .show(|ui| {
                ui.label(
                    RichText::new(self.t("chat.contextWindow"))
                        .font(font(13., true))
                        .color(p.text),
                );
                ui.add_space(6.);
                if let Some(n) = ctx_limit {
                    if let Some(count) = ctx_used {
                        let frac = (count as f32 / n as f32).clamp(0., 1.);
                        ui.label(
                            RichText::new(
                                self.t("chat.contextUsedOf")
                                    .replace("{used}", &format_tok_count(count))
                                    .replace("{limit}", &format_tok_count(n))
                                    .replace("{pct}", &format!("{:.1}", frac * 100.)),
                            )
                            .font(font(12., false))
                            .color(p.text),
                        );
                        ui.add_space(5.);
                        let bar = ui.allocate_space(vec2(ui.available_width(), 7.)).1;
                        ui.painter().rect_filled(bar, 4, p.field);
                        let fill_color = if frac > 0.85 {
                            Color32::from_rgb(220, 82, 74)
                        } else if frac > 0.65 {
                            Color32::from_rgb(220, 148, 60)
                        } else {
                            p.accent
                        };
                        ui.painter().rect_filled(
                            Rect::from_min_size(bar.min, vec2((bar.width() * frac).max(4.), bar.height())),
                            4,
                            fill_color,
                        );
                        ui.add_space(5.);
                        ui.weak(self.t("chat.contextUsageReported"));
                    } else {
                        ui.label(
                            RichText::new(format!("{} Tokens", format_tok_count(n)))
                                .font(font(12.5, true))
                                .color(p.text),
                        );
                        ui.weak(self.t("chat.contextUsageUnknown"));
                    }
                } else if let Some(count) = ctx_used {
                    ui.label(
                        RichText::new(
                            self.t("chat.contextLastInput")
                                .replace("{tokens}", &format_tok_count(count)),
                        )
                        .font(font(12., false))
                        .color(p.text),
                    );
                    ui.weak(self.t("chat.contextLimitUnknown"));
                } else {
                    ui.weak(self.t("chat.contextLimitUnknown"));
                }
            });
        let effort_label = self.t(effort_key(&self.effort));
        let effort_w = (ui
            .painter()
            .layout_no_wrap(effort_label.into(), font(12., true), p.text)
            .size()
            .x
            + 36.)
            .max(78.);
        let effort = hit(ui, r(right - 25. - effort_w, y - 13., effort_w, 26.), "effort", p, false);
        text(
            ui,
            effort.rect.left_center() + vec2(12., 0.),
            Align2::LEFT_CENTER,
            effort_label,
            12.,
            true,
            p.text,
        );
        self.assets.icon(
            ui,
            effort.rect.right_center() - vec2(12., 0.),
            "down",
            12.,
            p.muted,
        );
        Popup::menu(&effort)
            .frame(menu_frame(p))
            .width(246.)
            .show(|ui| {
                for opt in efforts.iter().filter_map(Value::as_str) {
                    let selected = self.effort == opt;
                    let desc = ui.painter().layout(
                        self.t(effort_desc_key(opt)).into(),
                        font(11., false),
                        p.muted,
                        204.,
                    );
                    let row = ui.allocate_space(vec2(236., desc.size().y + 34.)).1;
                    let res = hit(ui, row, ("eff", opt), p, selected);
                    text(
                        ui,
                        row.min + vec2(12., 7.),
                        Align2::LEFT_TOP,
                        self.t(effort_key(opt)),
                        13.,
                        true,
                        p.text,
                    );
                    if selected {
                        self.assets
                            .icon(ui, row.right_top() + vec2(-14., 15.), "check", 14., p.text);
                    }
                    ui.painter().galley(row.min + vec2(12., 26.), desc, p.muted);
                    if res.clicked() && !self.busy && !selected {
                        if !self.messages.is_empty() {
                            self.prefs
                                .changes
                                .entry(self.id.clone())
                                .or_default()
                                .push((self.messages.len(), self.effort.clone(), opt.into()));
                        }
                        self.effort = opt.into();
                        self.save_mode();
                        ui.close();
                    }
                    ui.add_space(2.);
                }
            });
        let perm_label = self.t(["chat.permAsk", "chat.permCode", "chat.permAct"][self.permission]);
        let perm_width = ui
            .painter()
            .layout_no_wrap(perm_label.into(), font(12., false), p.text)
            .size()
            .x
            + 51.;
        let permission = hit(
            ui,
            r(right - 25. - effort_w - perm_width - 4., y - 13., perm_width, 26.),
            "permission",
            p,
            false,
        );
        self.assets.icon(
            ui,
            permission.rect.left_center() + vec2(12., 0.),
            ["hand", "code", "fastForward"][self.permission],
            15.,
            p.muted,
        );
        text(
            ui,
            permission.rect.left_center() + vec2(24., 0.),
            Align2::LEFT_CENTER,
            perm_label,
            12.,
            false,
            p.muted,
        );
        self.assets.icon(
            ui,
            permission.rect.right_center() - vec2(12., 0.),
            "down",
            12.,
            p.muted,
        );
        Popup::menu(&permission)
            .frame(menu_frame(p))
            .width(268.)
            .show(|ui| {
            for (i, key) in ["chat.permAsk", "chat.permCode", "chat.permAct"]
                .iter()
                .enumerate()
            {
                let desc = ui.painter().layout(
                    self.t(&format!("{key}Desc")).into(),
                    font(11., false),
                    p.muted,
                    218.,
                );
                let rect = ui.allocate_space(vec2(258., desc.size().y + 34.)).1;
                let response = hit(ui, rect, key, p, i == self.permission);
                self.assets.icon(
                    ui,
                    rect.min + vec2(16., 16.),
                    ["hand", "code", "fastForward"][i],
                    15.,
                    p.muted,
                );
                text(
                    ui,
                    rect.min + vec2(31., 7.),
                    Align2::LEFT_TOP,
                    self.t(key),
                    13.,
                    true,
                    p.text,
                );
                if i == self.permission {
                    self.assets
                        .icon(ui, rect.right_top() + vec2(-16., 16.), "check", 15., p.text);
                }
                ui.painter()
                    .galley(rect.min + vec2(31., 26.), desc, p.muted);
                if response.clicked() && !self.busy {
                    self.permission = i;
                    self.save_mode();
                    ui.close()
                }
                ui.add_space(2.);
            }
        });
        if self.draft.starts_with('/') && !self.draft.contains(char::is_whitespace) {
            let needle = self.draft.to_lowercase();
            let mut entries: Vec<(String, String, String, String)> = Vec::new();
            if "/compact".starts_with(&needle) {
                entries.push((
                    "/compact".into(),
                    self.t("skills.compactDesc").into(),
                    String::new(),
                    String::new(),
                ));
            }
            for s in self.skills.iter().filter(|s| s["enabled"] == true) {
                let cmd = format!("/{}", string(s, "name"));
                if cmd.to_lowercase().starts_with(&needle) {
                    entries.push((
                        cmd,
                        string(s, "description"),
                        string(s, "version"),
                        string(s, "logoUrl"),
                    ));
                }
            }
            if !entries.is_empty() {
                Area::new("slash".into())
                    .pivot(Align2::LEFT_BOTTOM)
                    .fixed_pos(rect.left_top() - vec2(0., 8.))
                    .order(Order::Foreground)
                    .show(ui.ctx(), |ui| {
                        menu_frame(p).inner_margin(8).show(ui, |ui| {
                            ui.set_width(320.);
                            let head = ui.allocate_space(vec2(320., 22.)).1;
                            text(
                                ui,
                                head.left_center() + vec2(8., 0.),
                                Align2::LEFT_CENTER,
                                self.t("skills.title"),
                                11.,
                                true,
                                p.muted,
                            );
                            ScrollArea::vertical()
                                .id_salt("slash-list")
                                .max_height(240.)
                                .show(ui, |ui| {
                                    ui.spacing_mut().item_spacing.y = 2.;
                                    for (label, desc, ver, logo_url) in entries {
                                        let row = ui.allocate_space(vec2(320., 46.)).1;
                                        let res = hit(ui, row, ("slash", &label), p, false);
                                        let badge = Rect::from_center_size(
                                            row.left_center() + vec2(20., 0.),
                                            vec2(26., 26.),
                                        );
                                        ui.painter().rect_filled(badge, 7, p.field);
                                        if let Some(Some(tex)) =
                                            self.skill_logos.get(&logo_url)
                                        {
                                            ui.painter().image(
                                                tex.id(),
                                                badge.shrink(2.),
                                                r(0., 0., 1., 1.),
                                                Color32::WHITE,
                                            );
                                        } else {
                                            self.assets.icon(
                                                ui,
                                                badge.center(),
                                                if label == "/compact" { "code" } else { "spark" },
                                                14.,
                                                p.muted,
                                            );
                                        }
                                        let ver_w = if ver.is_empty() {
                                            0.
                                        } else {
                                            ui.painter()
                                                .layout_no_wrap(
                                                    format!("v{ver}"),
                                                    font(10.5, false),
                                                    p.muted,
                                                )
                                                .size()
                                                .x
                                                + 18.
                                        };
                                        ui.painter()
                                            .with_clip_rect(r(
                                                row.left() + 42.,
                                                row.top() + 4.,
                                                (row.width() - 52. - ver_w).max(60.),
                                                20.,
                                            ))
                                            .text(
                                                pos2(row.left() + 42., row.top() + 14.),
                                                Align2::LEFT_CENTER,
                                                &label,
                                                font(13., true),
                                                p.text,
                                            );
                                        if !ver.is_empty() {
                                            let pill = Rect::from_center_size(
                                                pos2(
                                                    row.right() - ver_w / 2. - 6.,
                                                    row.top() + 14.,
                                                ),
                                                vec2(ver_w - 4., 18.),
                                            );
                                            surface(ui, pill, 5, p.field, p.line);
                                            text(
                                                ui,
                                                pill.center(),
                                                Align2::CENTER_CENTER,
                                                &format!("v{ver}"),
                                                10.,
                                                false,
                                                p.muted,
                                            );
                                        }
                                        if !desc.is_empty() {
                                            ui.painter()
                                                .with_clip_rect(r(
                                                    row.left() + 42.,
                                                    row.top() + 24.,
                                                    row.width() - 52.,
                                                    18.,
                                                ))
                                                .text(
                                                    pos2(row.left() + 42., row.top() + 33.),
                                                    Align2::LEFT_CENTER,
                                                    &desc,
                                                    font(11.5, false),
                                                    p.muted,
                                                );
                                        }
                                        if res.clicked() {
                                            self.draft = format!("{label} ");
                                            self.focus = true;
                                        }
                                    }
                                });
                        });
                    });
            }
        }
    }
    pub fn set_project(&mut self, id: String) {
        if self.busy || self.editor.dirty() {
            return;
        }
        let a = &self.app;
        if !id.is_empty() {
            if let Err(e) = select_project(a.state(), a.state(), a.state(), id.clone()) {
                self.error = e;
                return;
            }
        } else {
            *a.state::<ActiveProject>().0.lock().unwrap() = None;
            a.state::<Workspace>().0.lock().unwrap().clear();
        }
        self.project = id.clone();
        self.prefs.last = id.clone();
        self.permission = 1;
        self.undo.clear();
        self.editor = Default::default();
        if !self.id.is_empty() {
            self.prefs.projects.insert(self.id.clone(), id);
        }
    }
}
