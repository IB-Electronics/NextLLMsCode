use super::*;
fn mini_switch(ui: &mut Ui, id: Id, value: &mut bool, p: Palette) -> bool {
    let (rect, res) = ui.allocate_exact_size(vec2(34., 20.), Sense::click());
    let res = res.on_hover_cursor(CursorIcon::PointingHand);
    if res.clicked() {
        *value = !*value;
    }
    let anim = if cfg!(any(test, feature = "ui-check")) {
        if *value { 1.0 } else { 0.0 }
    } else {
        ui.ctx().animate_bool_with_time(id, *value, 0.14)
    };
    ui.painter()
        .rect_filled(rect, 10, lerp_color(p.border, p.accent, anim));
    let cx = rect.left() + 10. + 14. * anim;
    ui.painter()
        .circle_filled(pos2(cx, rect.center().y), 7.5, Color32::WHITE);
    res.clicked()
}
fn switch(ui: &mut Ui, label: &str, value: &mut bool, p: Palette) -> bool {
    let label = ui.painter().layout(
        label.to_owned(),
        font(14., false),
        p.text,
        (ui.available_width() - 54.).max(60.),
    );
    let (rect, res) = ui.allocate_exact_size(
        vec2(ui.available_width(), 43f32.max(label.size().y + 10.)),
        Sense::click(),
    );
    if res.clicked() {
        *value = !*value;
    }
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() + 3.,
        Stroke::new(1f32, p.line),
    );
    ui.painter().galley(
        rect.left_center() - vec2(0., label.size().y / 2.),
        label,
        p.text,
    );
    let at = rect.right_center() - vec2(20., 0.);
    let anim = if cfg!(any(test, feature = "ui-check")) {
        if *value { 1.0 } else { 0.0 }
    } else {
        ui.ctx()
            .animate_bool_with_time(res.id.with("sw"), *value, 0.14)
    };
    ui.painter().rect_filled(
        Rect::from_center_size(at, vec2(38., 22.)),
        11,
        lerp_color(p.border, p.accent, anim),
    );
    ui.painter().circle_filled(
        at + vec2(-8. + 16. * anim, 0.),
        9.,
        Color32::WHITE,
    );
    res.clicked()
}
fn options(ui: &mut Ui, label: &str, current: &mut String, choices: &[(&str, &str)]) {
    let p = Palette::new(ui.visuals().dark_mode);
    let selected = choices
        .iter()
        .find(|c| c.0 == current)
        .map(|c| c.1)
        .unwrap_or(current);
    let rect = ui.allocate_space(vec2(ui.available_width(), 43.)).1;
    let width = ui
        .painter()
        .layout_no_wrap(selected.into(), font(12., true), p.text)
        .size()
        .x
        + 40.;
    let button =
        Rect::from_center_size(rect.right_center() - vec2(width / 2., 0.), vec2(width, 29.));
    let res = ui
        .interact(button, ui.make_persistent_id(label), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() + 3.,
        Stroke::new(1f32, p.line),
    );
    text(
        ui,
        rect.left_center(),
        Align2::LEFT_CENTER,
        label,
        14.,
        false,
        p.text,
    );
    ui.painter()
        .rect_filled(button, 8, if res.hovered() { p.hover } else { p.field });
    text(
        ui,
        button.left_center() + vec2(10., 0.),
        Align2::LEFT_CENTER,
        selected,
        12.,
        true,
        p.text,
    );
    let at = button.right_center() - vec2(15., 1.);
    ui.painter().add(Shape::line(
        vec![at - vec2(3., 1.), at + vec2(0., 2.), at + vec2(3., -1.)],
        Stroke::new(1f32, p.muted),
    ));
    Popup::menu(&res).width(width.max(150.)).show(|ui| {
        for (id, name) in choices {
            if ui.selectable_label(current == id, *name).clicked() {
                *current = (*id).to_string();
                ui.close();
            }
        }
    });
}
impl Desktop {
    pub fn onboard(&mut self, ui: &mut Ui, area: Rect, p: Palette) {
        self.assets
            .icon(ui, area.min + vec2(50., 31.), "logo", 32., p.text);
        text(
            ui,
            area.min + vec2(76., 31.),
            Align2::LEFT_CENTER,
            "NextLLMs Code",
            14.,
            true,
            p.text,
        );
        text(
            ui,
            area.right_top() + vec2(-34., 31.),
            Align2::RIGHT_CENTER,
            &format!("{} / 3", self.step.min(2) + 1),
            12.,
            true,
            p.muted,
        );
        let h = [414., 374., 416., 510.][self.step];
        region(ui, area.shrink2(vec2(0., 3.)), "setup", |ui| {
            ScrollArea::vertical().show(ui, |ui| {
                let rect = Rect::from_center_size(
                    pos2(
                        area.center().x,
                        ui.cursor().min.y + ((area.height() - 68. - h) / 2.).max(0.) + 62. + h / 2.,
                    ),
                    vec2(560., h),
                );
                ui.allocate_space(vec2(1., h + 80.));
                surface(ui, rect, 24, p.raised, p.line);
                let x = rect.left() + 40.;
                let y = rect.top() + 32.;
                let labels = [
                    (
                        "onb.kickerWelcome",
                        "onb.welcomeTitle1",
                        "onb.welcomeTitle2",
                        "onb.welcomeDesc",
                    ),
                    (
                        "onb.kickerWorkspace",
                        "onb.themeTitle1",
                        "onb.themeTitle2",
                        "onb.themeDesc",
                    ),
                    ("onb.kickerAccess", "onb.accessTitle", "", "onb.accessDesc"),
                    ("onb.kickerAccess", "onb.gwTitle", "", "onb.gwDesc"),
                ][self.step];
                text(
                    ui,
                    pos2(x, y),
                    Align2::LEFT_TOP,
                    self.t(labels.0),
                    11.,
                    true,
                    p.muted,
                );
                let title = self.t(labels.1);
                let size = if title.chars().count() > 23 { 30. } else { 38. };
                text(
                    ui,
                    pos2(x, y + 24.),
                    Align2::LEFT_TOP,
                    title,
                    size,
                    true,
                    p.text,
                );
                if !labels.2.is_empty() {
                    text(
                        ui,
                        pos2(x, y + 67.),
                        Align2::LEFT_TOP,
                        self.t(labels.2),
                        38.,
                        true,
                        p.muted,
                    );
                }
                let desc = y + if self.step >= 2 { 78. } else { 132. };
                text(
                    ui,
                    pos2(x, desc),
                    Align2::LEFT_TOP,
                    self.t(labels.3),
                    14.,
                    false,
                    p.muted,
                );
                match self.step {
                    0 => {
                        for (i, (icon, key)) in [
                            ("spark", "onb.featAi"),
                            ("folder", "onb.featProjects"),
                            ("shield", "onb.featControl"),
                        ]
                        .iter()
                        .enumerate()
                        {
                            let at = pos2(x + 9., desc + 47. + i as f32 * 28.);
                            self.assets.icon(ui, at, icon, 18., p.text);
                            text(
                                ui,
                                at + vec2(17., 0.),
                                Align2::LEFT_CENTER,
                                self.t(key),
                                14.,
                                false,
                                p.text,
                            );
                        }
                    }
                    1 => {
                        text(
                            ui,
                            pos2(x, desc + 34.),
                            Align2::LEFT_TOP,
                            self.t("onb.themeLegend"),
                            12.,
                            false,
                            p.muted,
                        );
                        for (i, (icon, key, val)) in
                            [("moon", "onb.dark", "dark"), ("sun", "onb.light", "light")]
                                .iter()
                                .enumerate()
                        {
                            let btn = r(x + 244. * i as f32, desc + 58., 235., 40.);
                            surface(ui, btn, 9, p.canvas, p.border);
                            if self
                                .assets
                                .row(ui, btn, icon, self.t(key), p, p.dark == (i == 0))
                                .clicked()
                            {
                                self.prefs.theme = val.to_string()
                            }
                        }
                    }
                    2 => {
                        for (i, (icon, key)) in
                            [("shield", "onb.signIn"), ("gateway", "onb.useGateway")]
                                .iter()
                                .enumerate()
                        {
                            let btn = r(x, desc + 40. + i as f32 * 75., 480., 66.);
                            surface(ui, btn, 10, p.canvas, p.border);
                            let res = hit(ui, btn, key, p, false);
                            self.assets.icon(
                                ui,
                                btn.left_center() + vec2(24., 0.),
                                icon,
                                19.,
                                p.text,
                            );
                            text(
                                ui,
                                btn.left_center() + vec2(46., -10.),
                                Align2::LEFT_CENTER,
                                self.t(key),
                                14.,
                                true,
                                p.text,
                            );
                            text(
                                ui,
                                btn.left_center() + vec2(46., 11.),
                                Align2::LEFT_CENTER,
                                self.t(&format!("{key}Sub")),
                                12.,
                                false,
                                p.muted,
                            );
                            if res.clicked() && !self.offline {
                                if i == 0 {
                                    self.loading = true;
                                    job(&self.app, "signed", |a| async move {
                                        sign_in(a.clone(), a.state()).await
                                    });
                                } else {
                                    self.step = 3;
                                    self.config.url = "http://localhost:11434".into();
                                    self.config.auth_method = "none".into();
                                    self.config.discover = true;
                                }
                            }
                        }
                    }
                    _ => region(ui, r(x, desc + 35., 480., 255.), "gateway", |ui| {
                        ScrollArea::vertical()
                            .max_height(246.)
                            .show(ui, |ui| self.gateway_form(ui));
                    }),
                }
                if self.step > 0 {
                    let back = r(x, rect.bottom() - 90., 110., 38.);
                    if hit(ui, back, "back", p, false).clicked() {
                        self.step -= 1;
                        self.key.clear();
                        self.discovered.clear();
                        self.provider_status.clear();
                    }
                    text(
                        ui,
                        back.left_center() + vec2(13., 0.),
                        Align2::LEFT_CENTER,
                        self.t("onb.back"),
                        14.,
                        true,
                        p.text,
                    );
                }
                if self.step != 2 {
                    let title = self.t(if self.step == 3 {
                        "onb.gwConnect"
                    } else {
                        "onb.next"
                    });
                    let w = ui
                        .painter()
                        .layout_no_wrap(title.into(), font(14., true), p.text)
                        .size()
                        .x
                        + 28.;
                    let next = r(x + 480. - w, rect.bottom() - 90., w, 38.);
                    let res = hit(ui, next, "next", p, false);
                    surface(ui, next, 8, p.text, p.text);
                    text(
                        ui,
                        next.center(),
                        Align2::CENTER_CENTER,
                        title,
                        14.,
                        true,
                        p.canvas,
                    );
                    if res.clicked() {
                        if self.step < 2 {
                            self.step += 1
                        } else if !self.offline && !self.gateway_pending {
                            self.loading = true;
                            let c = self.config.clone();
                            let key = std::mem::take(&mut self.key);
                            job(&self.app, "signed", move |a| async move {
                                connect_local_gateway(a.clone(), a.state(), c, key).await
                            });
                        }
                    }
                }
                for i in 0..3 {
                    ui.painter().rect_filled(
                        r(x + 162. * i as f32, rect.bottom() - 35., 157., 3.),
                        2,
                        if i <= self.step { p.muted } else { p.line },
                    );
                }
            });
        });
    }
    pub(super) fn discover_models(&mut self, draft: bool) {
        if self.gateway_pending || self.offline {
            return;
        }
        self.gateway_pending = true;
        self.provider_status = self.t("gateway.loading").into();
        let config = self.config.clone();
        let key = self.key.clone();
        job(&self.app, "discover", move |_| async move {
            let models = gateway::discover(config.clone(), key).await?;
            Ok(
                json!({"models":models,"url":config.url,"format":config.format,
                "auth":config.auth_method,"header":config.auth_header_name,"active":!draft}),
            )
        });
    }

    fn gateway_form(&mut self, ui: &mut Ui) {
        let local = self.provider == "local" || self.session.is_null();
        let lang = self.prefs.language.clone();
        let t = |key| translate(&lang, key);
        let before = (
            self.config.url.clone(),
            self.config.format.clone(),
            self.config.auth_method.clone(),
            self.config.auth_header_name.clone(),
        );
        ui.label(t("gateway.address"));
        ui.add(
            TextEdit::singleline(&mut self.config.url)
                .margin(8)
                .char_limit(2048)
                .desired_width(f32::INFINITY)
                .hint_text(if local {
                    "http://localhost:11434"
                } else {
                    "https://api.example.com/v1"
                }),
        );
        ui.collapsing(t("gateway.advanced"), |ui| {
            options(
                ui,
                "API",
                &mut self.config.format,
                &[
                    ("openai", "OpenAI Chat Completions"),
                    ("anthropic", "Anthropic Messages"),
                ],
            );
            let auth = [
                ("none", t("gateway.noAuth")),
                ("bearer", "Bearer"),
                ("x-api-key", "x-api-key"),
                ("header", "X-Header"),
            ];
            options(
                ui,
                t("gateway.auth"),
                &mut self.config.auth_method,
                if local { &auth } else { &auth[1..] },
            );
            if self.config.auth_method == "header" {
                ui.add(
                    TextEdit::singleline(&mut self.config.auth_header_name)
                        .hint_text("X-API-Key")
                        .char_limit(100),
                );
            }
        });
        let after = (
            &self.config.url,
            &self.config.format,
            &self.config.auth_method,
            &self.config.auth_header_name,
        );
        if after != (&before.0, &before.1, &before.2, &before.3) {
            self.discovered.clear();
            self.provider_status.clear();
        }
        if self.config.auth_method != "none" {
            ui.label(t("settings.apiKey"));
            ui.add(
                TextEdit::singleline(&mut self.key)
                    .password(true)
                    .margin(8)
                    .desired_width(f32::INFINITY)
                    .hint_text(t("settings.apiKeyPlaceholder"))
                    .char_limit(4096),
            );
        }
        ui.add_space(8.);
        ui.label(t("gateway.defaultModel"));
        ui.add(
            TextEdit::singleline(&mut self.config.model)
                .margin(8)
                .desired_width(f32::INFINITY)
                .hint_text("qwen3:8b")
                .char_limit(160),
        );
        if local {
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut self.config.discover, t("gateway.auto"));
                if ui
                    .add_enabled(!self.gateway_pending, Button::new(t("gateway.discover")))
                    .clicked()
                {
                    self.discover_models(true);
                }
            });
            ui.horizontal(|ui| {
                let input = ui.add(
                    TextEdit::singleline(&mut self.model_input)
                        .char_limit(160)
                        .desired_width((ui.available_width() - 145.).max(80.))
                        .hint_text(t("gateway.modelId")),
                );
                let model = self.model_input.trim();
                if (ui.button(t("gateway.add")).clicked()
                    || (input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))))
                    && !model.is_empty()
                    && !self.config.models.iter().any(|id| id == model)
                {
                    self.config.models.push(model.to_owned());
                    self.model_input.clear();
                }
            });
            ScrollArea::vertical()
                .id_salt("gateway-models")
                .max_height(146.)
                .show(ui, |ui| {
                    let mut remove = None;
                    let mut add = None;
                    for model in self.config.models.iter().chain(
                        self.discovered
                            .iter()
                            .filter(|id| !self.config.models.contains(id)),
                    ) {
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .selectable_label(self.config.model == *model, model)
                                .clicked()
                            {
                                self.config.model = model.clone();
                            }
                            let is_manual = self.config.models.contains(model);
                            if !is_manual
                                && ui
                                    .small_button("+")
                                    .on_hover_text(t("gateway.add"))
                                    .clicked()
                            {
                                // Collect the selection after drawing the list.
                                add = Some(model.clone());
                            }
                            if is_manual
                                && ui
                                    .small_button("×")
                                    .on_hover_text(t("gateway.remove"))
                                    .clicked()
                            {
                                remove = Some(model.clone());
                            }
                        });
                    }
                    if let Some(model) = remove {
                        self.config.models.retain(|id| id != &model);
                    }
                    if let Some(model) = add {
                        self.config.models.push(model);
                    }
                });
        }
        if !self.provider_status.is_empty() {
            ui.weak(&self.provider_status);
        }
    }
    pub fn logout(&mut self) {
        if !self.gateway_pending
            && !self.busy
            && !self.offline
            && !self.editor.dirty()
            && self.download.is_none()
        {
            self.flush();
            job(&self.app, "logout", |a| async move {
                sign_out(a.clone(), a.state()).await
            });
        }
    }
    pub fn settings(&mut self, index: usize) {
        if self.dialog != Dialog::Settings {
            self.modal_opened = Some(Instant::now());
        }
        self.dialog = Dialog::Settings;
        self.settings_tab = index;
        self.settings_filter.clear();
        if index == 4 {
            self.refresh_quota();
            if self.session["localGateway"] == true {
                self.refresh_gateway_stats();
            }
        }
    }
    pub fn usage(&self, ui: &mut Ui) {
        let d = &self.quota;
        let remaining = d["creditsRemainingLive"]
            .as_f64()
            .or_else(|| d["creditsRemaining"].as_f64());
        if self.session["localGateway"] == true {
            ui.label(self.t("usage.customApi"));
            return;
        }
        if d["creditsUnlimited"] == true {
            ui.label(self.t("usage.unlimited"));
        } else if let (Some(limit), Some(left)) =
            (d["creditsLimit"].as_f64().filter(|n| *n > 0.), remaining)
        {
            let portion = (left / limit).clamp(0., 1.);
            ui.label(
                self.t("usage.percent")
                    .replace("{percent}", &format!("{:.0}", portion * 100.)),
            );
            ui.add(
                ProgressBar::new(portion as f32)
                    .fill(ui.visuals().hyperlink_color)
                    .desired_height(5.),
            );
            ui.label(format!("{}    {left:.2}", self.t("usage.credits")));
        } else {
            ui.weak(self.t(if self.quota_busy {
                "usage.loading"
            } else {
                "usage.unavailable"
            }));
        }
        ui.label(format!(
            "{}    {}",
            self.t("usage.plan"),
            string(&self.session["user"], "plan")
        ));
    }
    pub fn project_dialog(&mut self, id: &str) {
        if self.busy || self.editor.dirty() {
            return;
        }
        self.editing_project = id.into();
        self.field.clear();
        if id.is_empty() {
            let _ = clear_project_folders(self.app.state());
        } else if let Ok(v) = load_project_for_edit(self.app.state(), self.app.state(), id.into()) {
            self.field = v.name
        } else {
            return;
        }
        self.open_dialog(Dialog::Project);
    }
    fn project_form(&mut self, ui: &mut Ui, p: Palette) {
        let a = self.app.clone();
        let width = (ui.ctx().content_rect().width() - 32.).clamp(340., 480.);
        ui.set_width(width);
        let title = self.t(if self.editing_project.is_empty() {
            "project.createTitle"
        } else {
            "project.editTitle"
        });

        // Header bar
        let head = ui.allocate_space(vec2(width, 48.)).1;
        text(
            ui,
            head.left_center() + vec2(20., 0.),
            Align2::LEFT_CENTER,
            title,
            15.,
            true,
            p.text,
        );
        let close = hit(
            ui,
            r(head.right() - 42., head.top() + 8., 32., 32.),
            "closeProject",
            p,
            false,
        );
        self.assets
            .icon(ui, close.rect.center(), "close", 17., p.text);
        if close.clicked() {
            self.dialog = Dialog::None;
        }
        ui.painter()
            .hline(head.x_range(), head.bottom(), Stroke::new(1f32, p.line));

        // Compact body
        let mut submit = false;
        Frame::new()
            .inner_margin(Margin::symmetric(20, 16))
            .show(ui, |ui| {
                ui.set_width(width - 40.);
                ui.label(
                    RichText::new(self.t("project.namePlaceholder"))
                        .font(font(12.5, true))
                        .color(p.muted),
                );
                ui.add_space(6.);
                let name_hint = self.t("project.namePlaceholder");
                Frame::new()
                    .fill(p.field)
                    .corner_radius(8)
                    .stroke(Stroke::new(1f32, p.border))
                    .inner_margin(Margin::symmetric(11, 8))
                    .show(ui, |ui| {
                        ui.add(
                            TextEdit::singleline(&mut self.field)
                                .hint_text(RichText::new(name_hint).color(p.muted))
                                .font(font(13.5, false))
                                .frame(false)
                                .char_limit(100)
                                .desired_width(f32::INFINITY),
                        );
                    });
                ui.add_space(16.);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(self.t("project.sources"))
                            .font(font(12.5, true))
                            .color(p.muted),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                Button::new(
                                    RichText::new(format!("+  {}", self.t("project.addFolder")))
                                        .font(font(12., false)),
                                )
                                .fill(p.field)
                                .stroke(Stroke::new(1f32, p.border))
                                .corner_radius(8)
                                .min_size(vec2(0., 30.)),
                            )
                            .clicked()
                        {
                            match choose_project_folder(a.state()) {
                                Ok(Some(f)) if self.field.trim().is_empty() => {
                                    self.field = f.name
                                }
                                Err(e) => self.error = e,
                                _ => {}
                            }
                        }
                    });
                });
                let folders = a.state::<PendingWorkspace>().0.lock().unwrap().clone();
                if !folders.is_empty() {
                    ui.add_space(8.);
                    ScrollArea::vertical()
                        .id_salt("project-folders")
                        .max_height(140.)
                        .show(ui, |ui| {
                            for (i, path) in folders.iter().enumerate() {
                                Frame::new()
                                    .fill(p.raised)
                                    .corner_radius(8)
                                    .stroke(Stroke::new(1f32, p.line))
                                    .inner_margin(Margin::symmetric(10, 6))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            let ic = ui.allocate_space(vec2(16., 16.)).1;
                                            self.assets.icon(ui, ic.center(), "folder", 14., p.muted);
                                            ui.add(
                                                Label::new(
                                                    RichText::new(
                                                        path.to_string_lossy()
                                                            .trim_start_matches(r"\\?\"),
                                                    )
                                                    .font(font(12., false))
                                                    .color(p.text),
                                                )
                                                .truncate(),
                                            );
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                if self.assets.small(ui, "close", p).clicked() {
                                                    let _ = remove_project_folder(a.state(), i);
                                                }
                                            });
                                        });
                                    });
                                ui.add_space(4.);
                            }
                        });
                }
                ui.add_space(10.);
                ui.label(
                    RichText::new(self.t("project.privacyNote"))
                        .font(font(11.5, false))
                        .color(p.muted),
                );
            });

        // Sticky compact footer
        let footer = ui.allocate_space(vec2(width, 54.)).1;
        ui.painter()
            .hline(footer.x_range(), footer.top(), Stroke::new(1f32, p.line));
        let folders_empty = a.state::<PendingWorkspace>().0.lock().unwrap().is_empty();
        ui.scope_builder(
            UiBuilder::new().max_rect(footer.shrink2(vec2(20., 10.))),
            |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let label = self.t(if self.editing_project.is_empty() {
                        "project.createBtn"
                    } else {
                        "project.saveBtn"
                    });
                    let can_submit = !folders_empty && !self.field.trim().is_empty();
                    let button = Button::new(
                        RichText::new(label)
                            .font(font(12.5, true))
                            .color(if can_submit { p.canvas } else { p.muted }),
                    )
                    .fill(if can_submit { p.text } else { p.field })
                    .corner_radius(8)
                    .min_size(vec2(120., 32.));
                    submit = ui.add_enabled(can_submit, button).clicked();
                    if ui
                        .add(
                            Button::new(RichText::new(self.t("project.cancel")).font(font(12.5, false)))
                                .fill(p.field)
                                .stroke(Stroke::new(1f32, p.border))
                                .corner_radius(8)
                                .min_size(vec2(88., 32.)),
                        )
                        .clicked()
                    {
                        self.dialog = Dialog::None;
                    }
                });
            },
        );

        if submit {
            let result = if self.editing_project.is_empty() {
                create_project(
                    a.clone(),
                    a.state(),
                    a.state(),
                    a.state(),
                    a.state(),
                    self.field.clone(),
                )
            } else {
                update_project(
                    a.clone(),
                    a.state(),
                    a.state(),
                    a.state(),
                    a.state(),
                    self.editing_project.clone(),
                    self.field.clone(),
                )
            };
            match result {
                Ok(v) => {
                    self.projects = list_projects(a.state()).unwrap_or_default();
                    self.set_project(v.id);
                    self.dialog = Dialog::None;
                }
                Err(e) => self.error = e,
            }
        }
    }
    fn render_search_dialog(&mut self, ctx: &Context, ui: &mut Ui, p: Palette) {
        let width = (ctx.content_rect().width() - 32.).clamp(360., 560.);
        ui.set_width(width);
        let head = ui.allocate_space(vec2(width, 54.)).1;
        ui.scope_builder(
            UiBuilder::new().max_rect(head.shrink2(vec2(16., 10.))),
            |ui| {
                ui.horizontal_centered(|ui| {
                    let ic = ui.allocate_space(vec2(18., 18.)).1;
                    self.assets.icon(ui, ic.center(), "search", 16., p.muted);
                    ui.add_space(4.);
                    let search_hint = self.t("search.placeholder");
                    let input = ui.add(
                        TextEdit::singleline(&mut self.filter)
                            .id(Id::new("spotlight-search"))
                            .hint_text(RichText::new(search_hint).color(p.muted))
                            .font(font(14.5, false))
                            .frame(false)
                            .desired_width(width - 96.),
                    );
                    if self.modal_opened.is_some_and(|t| t.elapsed() < Duration::from_millis(80)) {
                        input.request_focus();
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let close = ui.allocate_space(vec2(28., 28.)).1;
                        let resp = hit(ui, close, "closeSearch", p, false);
                        self.assets.icon(ui, close.center(), "close", 16., p.muted);
                        if resp.clicked() {
                            self.dialog = Dialog::None;
                        }
                    });
                });
            },
        );
        ui.painter()
            .hline(head.x_range(), head.bottom(), Stroke::new(1f32, p.line));

        let needle = self.filter.trim().to_lowercase();
        let matched_projects: Vec<(String, String)> = self
            .projects
            .iter()
            .filter(|pr| needle.is_empty() || pr.name.to_lowercase().contains(&needle))
            .map(|pr| (pr.id.clone(), pr.name.clone()))
            .collect();
        let matched_chats: Vec<(String, String, String)> = self
            .chats
            .iter()
            .filter_map(|c| {
                let id = string(c, "id");
                let title = self
                    .prefs
                    .titles
                    .get(&id)
                    .cloned()
                    .unwrap_or_else(|| string(c, "title"));
                if !needle.is_empty() && !title.to_lowercase().contains(&needle) {
                    return None;
                }
                let proj_id = self.prefs.projects.get(&id).cloned().unwrap_or_default();
                let proj_name = self
                    .projects
                    .iter()
                    .find(|pr| pr.id == proj_id)
                    .map(|pr| pr.name.clone())
                    .unwrap_or_default();
                Some((id, title, proj_name))
            })
            .collect();

        let total_items = matched_projects.len() + matched_chats.len();
        if total_items > 0 {
            if self.search_index >= total_items {
                self.search_index = total_items - 1;
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown)) {
                self.search_index = (self.search_index + 1) % total_items;
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp)) {
                self.search_index = (self.search_index + total_items - 1) % total_items;
            }
        } else {
            self.search_index = 0;
        }
        let open_enter = total_items > 0
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));

        let mut pick: Option<(String, String)> = None;
        ScrollArea::vertical()
            .id_salt("spotlight-results")
            .max_height((ctx.content_rect().height() - 220.).clamp(180., 360.))
            .show(ui, |ui| {
                Frame::new()
                    .inner_margin(Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_width(width - 20.);
                        if total_items == 0 {
                            ui.add_space(28.);
                            ui.vertical_centered(|ui| {
                                ui.weak(self.t("search.empty"));
                            });
                            ui.add_space(28.);
                            return;
                        }
                        let mut flat_idx = 0usize;
                        if !matched_projects.is_empty() {
                            let h = ui.allocate_space(vec2(ui.available_width(), 22.)).1;
                            text(
                                ui,
                                h.left_center() + vec2(10., 0.),
                                Align2::LEFT_CENTER,
                                self.t("search.projects"),
                                11.,
                                true,
                                p.muted,
                            );
                            for (pid, pname) in &matched_projects {
                                let selected = flat_idx == self.search_index;
                                let row = ui.allocate_space(vec2(ui.available_width(), 36.)).1;
                                let res = hit(ui, row, ("sp", pid), p, selected);
                                self.assets.icon(
                                    ui,
                                    row.left_center() + vec2(18., 0.),
                                    "folder",
                                    16.,
                                    p.muted,
                                );
                                ui.painter()
                                    .with_clip_rect(r(row.left() + 38., row.top(), row.width() - 50., row.height()))
                                    .text(
                                        row.left_center() + vec2(38., 0.),
                                        Align2::LEFT_CENTER,
                                        pname,
                                        font(13., selected),
                                        p.text,
                                    );
                                if res.clicked() || (open_enter && selected) {
                                    pick = Some((String::new(), pid.clone()));
                                }
                                flat_idx += 1;
                            }
                            if !matched_chats.is_empty() {
                                ui.add_space(8.);
                            }
                        }
                        if !matched_chats.is_empty() {
                            let h = ui.allocate_space(vec2(ui.available_width(), 22.)).1;
                            text(
                                ui,
                                h.left_center() + vec2(10., 0.),
                                Align2::LEFT_CENTER,
                                self.t("search.chats"),
                                11.,
                                true,
                                p.muted,
                            );
                            for (cid, ctitle, pname) in &matched_chats {
                                let selected = flat_idx == self.search_index;
                                let row = ui.allocate_space(vec2(ui.available_width(), 36.)).1;
                                let res = hit(ui, row, ("sc", cid), p, selected);
                                self.assets.icon(
                                    ui,
                                    row.left_center() + vec2(18., 0.),
                                    "search",
                                    14.,
                                    p.muted,
                                );
                                let badge_w = if pname.is_empty() {
                                    0.
                                } else {
                                    ui.painter()
                                        .layout_no_wrap(pname.clone(), font(10.5, false), p.muted)
                                        .size()
                                        .x
                                        + 24.
                                };
                                ui.painter()
                                    .with_clip_rect(r(
                                        row.left() + 38.,
                                        row.top(),
                                        (row.width() - 48. - badge_w).max(60.),
                                        row.height(),
                                    ))
                                    .text(
                                        row.left_center() + vec2(38., 0.),
                                        Align2::LEFT_CENTER,
                                        ctitle,
                                        font(13., selected),
                                        p.text,
                                    );
                                if !pname.is_empty() {
                                    let b_rect = Rect::from_center_size(
                                        row.right_center() - vec2(badge_w / 2. + 8., 0.),
                                        vec2(badge_w - 8., 20.),
                                    );
                                    surface(ui, b_rect, 6, p.field, p.line);
                                    text(
                                        ui,
                                        b_rect.center(),
                                        Align2::CENTER_CENTER,
                                        pname,
                                        10.5,
                                        false,
                                        p.muted,
                                    );
                                }
                                if res.clicked() || (open_enter && selected) {
                                    let pid = self
                                        .prefs
                                        .projects
                                        .get(cid)
                                        .cloned()
                                        .unwrap_or_default();
                                    pick = Some((cid.clone(), pid));
                                }
                                flat_idx += 1;
                            }
                        }
                    });
            });

        // Subtle footer hint bar
        let foot = ui.allocate_space(vec2(width, 34.)).1;
        ui.painter()
            .hline(foot.x_range(), foot.top(), Stroke::new(1f32, p.line));
        text(
            ui,
            foot.left_center() + vec2(16., 0.),
            Align2::LEFT_CENTER,
            self.t("search.hint"),
            11.,
            false,
            p.muted,
        );

        if let Some((chat_id, proj_id)) = pick {
            self.dialog = Dialog::None;
            self.navigate(chat_id, proj_id);
        }
    }
    pub fn dialogs(&mut self, ctx: &Context, p: Palette) {
        if self.dialog == Dialog::None {
            return;
        }
        let current = self.dialog;
        let fade = if cfg!(any(test, feature = "ui-check")) {
            1.0
        } else {
            let f = self
                .modal_opened
                .map(|at| (at.elapsed().as_secs_f32() / 0.14).clamp(0., 1.))
                .unwrap_or(1.0);
            if f < 1.0 {
                ctx.request_repaint();
            }
            1.0 - (1.0 - f) * (1.0 - f)
        };
        let modal_margin = if matches!(
            current,
            Dialog::Settings | Dialog::Details | Dialog::Project | Dialog::Search | Dialog::Skill
        ) {
            0
        } else {
            21
        };
        let resp = Modal::new(Id::new("modal"))
            .backdrop_color(Color32::from_rgba_unmultiplied(0, 0, 0, (128. * fade) as u8))
            .frame(
                Frame::popup(ctx.style().as_ref())
                    .fill(p.rail)
                    .inner_margin(modal_margin)
                    .corner_radius(14)
                    .stroke(Stroke::new(1f32, p.border)),
            )
            .show(ctx, |ui| {
                if fade < 0.99 {
                    ui.set_opacity(fade);
                }
                if current == Dialog::Settings {
                    ui.visuals_mut().window_fill = p.field;
                    ui.visuals_mut().extreme_bg_color = p.field;
                    ui.visuals_mut().widgets.inactive.corner_radius = 7.into();
                    ui.visuals_mut().widgets.inactive.bg_fill = p.field;
                    ui.visuals_mut().widgets.noninteractive.corner_radius = 7.into();
                    ui.visuals_mut().widgets.inactive.weak_bg_fill = p.field;
                    ui.visuals_mut().override_text_color = None;
                    ui.visuals_mut().widgets.noninteractive.fg_stroke.color = p.text;
                    self.render_settings(ui, p);
                    return;
                }
                if current == Dialog::Details {
                    self.render_response_details(ctx, ui, p);
                    return;
                }
                if current == Dialog::Project {
                    self.project_form(ui, p);
                    return;
                }
                if current == Dialog::Search {
                    self.render_search_dialog(ctx, ui, p);
                    return;
                }
                if current == Dialog::Skill {
                    self.render_skill_dialog(ui, p);
                    return;
                }
                ui.set_width(480.);
                let a = self.app.clone();
                let selection = self.selection.clone();
                let id = selection.as_str().unwrap_or("").to_string();
                ScrollArea::vertical()
                    .max_height(ctx.content_rect().height() - 130.)
                    .show(ui, |ui| match current {
                        Dialog::Rename => {
                            ui.heading(self.t("sidebar.renameChat"));
                            ui.text_edit_singleline(&mut self.field);
                            if ui.button(self.t("editor.save")).clicked()
                                && !self.field.trim().is_empty()
                            {
                                self.prefs.titles.insert(id, self.field.trim().into());
                                self.dialog = Dialog::None;
                            }
                        }
                        Dialog::Delete => {
                            ui.heading(self.title(&id));
                            if ui.button(self.t("sidebar.deleteChat")).clicked() {
                                job(&a, "delete", move |a| async move {
                                    delete_chat(a.clone(), a.state(), id.clone()).await?;
                                    Ok(id)
                                });
                                self.dialog = Dialog::None;
                            }
                        }
                        Dialog::Project | Dialog::Search => {}
                        Dialog::DeleteProject => {
                            if let Some(v) =
                                self.projects.iter().find(|v| v.id == self.editing_project)
                            {
                                ui.heading(&v.name);
                            }
                            if ui.button(self.t("sidebar.deleteChat")).clicked()
                                && !self.busy
                                && !self.editor.dirty()
                            {
                                match delete_project(
                                    a.clone(),
                                    a.state(),
                                    a.state(),
                                    a.state(),
                                    self.editing_project.clone(),
                                ) {
                                    Ok(_) => {
                                        self.projects =
                                            list_projects(a.state()).unwrap_or_default();
                                        let deleted = self.editing_project.clone();
                                        self.forget_project_reference(&deleted);
                                        if self.project == deleted {
                                            self.set_project(String::new());
                                        }
                                        self.dialog = Dialog::None;
                                    }
                                    Err(e) => self.error = e,
                                }
                            }
                        }
                        Dialog::Approve => {
                            if let Some(action) = &self.pending {
                                ui.heading(self.t(if action.command {
                                    "perm.titleCmd"
                                } else {
                                    "perm.titleEdit"
                                }));
                                ui.strong(&action.path);
                                if action.command {
                                    ui.label(self.t("perm.commandWarning"));
                                }
                                if action.command {
                                    ui.code(&action.before);
                                    ui.code(&action.after);
                                } else {
                                    ui.colored_label(Color32::LIGHT_RED, &action.before);
                                    ui.colored_label(Color32::LIGHT_GREEN, &action.after);
                                }
                                if ui
                                    .button(self.t(if action.command {
                                        "perm.allowOnceCmd"
                                    } else {
                                        "perm.allowOnceEdit"
                                    }))
                                    .clicked()
                                {
                                    let _ = self.pending.take().unwrap().answer.send(true);
                                    self.dialog = Dialog::None;
                                }
                            }
                        }
                        Dialog::Details | Dialog::Skill => {}
                        Dialog::Artifacts => {
                            ui.heading(self.t("sidebar.artifacts"));
                            for m in &self.messages {
                                if m["role"] == "assistant" {
                                    for c in tools::parse(&string(m, "content")).calls {
                                        if c["type"] == "file" || c["type"] == "edit" {
                                            ui.collapsing(string(&c, "path"), |ui| {
                                                ui.code(
                                                    c["content"]
                                                        .as_str()
                                                        .or(c["replacement"].as_str())
                                                        .unwrap_or(""),
                                                );
                                            });
                                        }
                                    }
                                }
                            }
                        }
                        Dialog::Discard => {
                            if let Some(f) = &self.editor.file {
                                ui.heading(&f.path);
                            }
                            if ui.button(self.t("editor.discard")).clicked() {
                                self.editor = Default::default();
                                self.dialog = Dialog::None;
                                if let Some((id, project)) = self.pending_nav.take() {
                                    self.navigate(id, project)
                                } else {
                                    self.quit = true;
                                    ctx.send_viewport_cmd(ViewportCommand::Close)
                                }
                            }
                        }
                        _ => {}
                    });
                if !matches!(
                    current,
                    Dialog::Project | Dialog::Details | Dialog::Search | Dialog::Skill
                ) && ui.button(self.t("project.cancel")).clicked()
                {
                    ui.close()
                }
            });
        if resp.should_close() && current == self.dialog {
            if current == Dialog::Approve {
                if let Some(action) = self.pending.take() {
                    let _ = action.answer.send(false);
                }
            }
            if current == Dialog::Skill && self.selection["count"].is_number() {
                self.skills_action("cancel", &string(&self.selection, "id"));
            }
            self.dialog = if current == Dialog::Skill {
                Dialog::Settings
            } else {
                Dialog::None
            };
            self.key.clear();
        }
    }
    fn ensure_skill_logo(&mut self, url: &str) {
        if url.is_empty()
            || self.offline
            || self.skill_logos.contains_key(url)
            || self.skill_logo_pending.contains(url)
        {
            return;
        }
        let key = url.to_owned();
        self.skill_logo_pending.insert(key.clone());
        job(&self.app, "skill-logo", move |_| async move {
            let bytes = skills::fetch_logo(key.clone()).await?;
            Ok(json!({ "url": key, "bytes": bytes }))
        });
    }
    fn paint_skill_logo(&mut self, ui: &Ui, rect: Rect, url: &str, p: Palette) {
        self.ensure_skill_logo(url);
        ui.painter().rect_filled(rect, 8, p.field);
        if let Some(Some(tex)) = self.skill_logos.get(url) {
            ui.painter()
                .image(tex.id(), rect.shrink(2.), r(0., 0., 1., 1.), Color32::WHITE);
        } else {
            self.assets
                .icon(ui, rect.center(), "spark", (rect.width() * 0.52).clamp(12., 20.), p.muted);
        }
    }
    fn render_skill_dialog(&mut self, ui: &mut Ui, p: Palette) {
        let sel = self.selection.clone();
        let remove = sel["count"].is_null();
        let width = (ui.ctx().content_rect().width() - 32.).clamp(360., 480.);
        ui.set_width(width);
        let head = ui.allocate_space(vec2(width, 48.)).1;
        text(
            ui,
            head.left_center() + vec2(20., 0.),
            Align2::LEFT_CENTER,
            self.t(if remove {
                "skills.removeTitle"
            } else {
                "skills.importTitle"
            }),
            15.,
            true,
            p.text,
        );
        let close = hit(
            ui,
            r(head.right() - 42., head.top() + 8., 32., 32.),
            "closeSkill",
            p,
            false,
        );
        self.assets
            .icon(ui, close.rect.center(), "close", 17., p.text);
        if close.clicked() {
            if !remove {
                self.skills_action("cancel", &string(&sel, "id"));
            }
            self.dialog = Dialog::Settings;
        }
        ui.painter()
            .hline(head.x_range(), head.bottom(), Stroke::new(1f32, p.line));

        let name = string(&sel, "name");
        let desc = string(&sel, "description");
        let version = string(&sel, "version");
        let author = string(&sel, "author");
        let author_link = string(&sel, "authorLink");
        let author_email = string(&sel, "authorEmail");
        let logo_url = string(&sel, "logoUrl");
        let has_updater = !string(&sel, "versionFetchUrl").is_empty();

        Frame::new()
            .inner_margin(Margin::symmetric(20, 16))
            .show(ui, |ui| {
                ui.set_width(width - 40.);
                ui.horizontal(|ui| {
                    let logo_rect = ui.allocate_space(vec2(38., 38.)).1;
                    self.paint_skill_logo(ui, logo_rect, &logo_url, p);
                    ui.add_space(4.);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.;
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("/{name}"))
                                    .font(font(15., true))
                                    .color(p.text),
                            );
                            if !version.is_empty() {
                                let v_txt = format!("v{version}");
                                let vw = ui
                                    .painter()
                                    .layout_no_wrap(v_txt.clone(), font(10.5, true), p.accent)
                                    .size()
                                    .x
                                    + 12.;
                                let vr = ui.allocate_space(vec2(vw, 18.)).1;
                                surface(
                                    ui,
                                    vr,
                                    6,
                                    p.accent.gamma_multiply(0.16),
                                    p.accent.gamma_multiply(0.4),
                                );
                                text(ui, vr.center(), Align2::CENTER_CENTER, &v_txt, 10.5, true, p.accent);
                            }
                        });
                        if !author.is_empty() || !author_email.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 5.;
                                if !author.is_empty() {
                                    ui.label(
                                        RichText::new(self.t("skills.by"))
                                            .font(font(11.5, false))
                                            .color(p.muted),
                                    );
                                    if !author_link.is_empty() {
                                        if ui
                                            .link(
                                                RichText::new(&author)
                                                    .font(font(11.5, false))
                                                    .color(p.accent),
                                            )
                                            .on_hover_text(&author_link)
                                            .clicked()
                                        {
                                            let _ = open_external_url(author_link.clone());
                                        }
                                    } else {
                                        ui.label(
                                            RichText::new(&author)
                                                .font(font(11.5, false))
                                                .color(p.muted),
                                        );
                                    }
                                }
                                if !author_email.is_empty() {
                                    ui.label(
                                        RichText::new(format!("· {author_email}"))
                                            .font(font(11.5, false))
                                            .color(p.muted),
                                    );
                                }
                            });
                        }
                    });
                });
                ui.add_space(12.);
                if !desc.is_empty() {
                    ui.label(RichText::new(&desc).font(font(13., false)).color(p.text));
                    ui.add_space(10.);
                }
                ui.label(
                    RichText::new(
                        self.t(if remove {
                            "skills.removeHint"
                        } else {
                            "skills.importHint"
                        })
                        .replace("{count}", &sel["count"].to_string()),
                    )
                    .font(font(12., false))
                    .color(p.muted),
                );
                if !remove && has_updater {
                    ui.add_space(6.);
                    ui.label(
                        RichText::new(format!("↻  {}", self.t("skills.autoUpdateReady")))
                            .font(font(11.5, false))
                            .color(p.accent),
                    );
                }
            });

        // Footer: Cancel on the left, Primary action button on the right
        let footer = ui.allocate_space(vec2(width, 54.)).1;
        ui.painter()
            .hline(footer.x_range(), footer.top(), Stroke::new(1f32, p.line));
        ui.scope_builder(
            UiBuilder::new().max_rect(footer.shrink2(vec2(20., 10.))),
            |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let action_fill = if remove {
                        Color32::from_rgb(205, 62, 58)
                    } else {
                        p.accent
                    };
                    if ui
                        .add(
                            Button::new(
                                RichText::new(self.t(if remove {
                                    "skills.remove"
                                } else {
                                    "skills.install"
                                }))
                                .font(font(12.5, true))
                                .color(Color32::WHITE),
                            )
                            .fill(action_fill)
                            .corner_radius(8)
                            .min_size(vec2(128., 32.)),
                        )
                        .clicked()
                    {
                        self.skills_action(
                            if remove { "remove" } else { "import" },
                            &string(&sel, "id"),
                        );
                        self.dialog = Dialog::Settings;
                    }
                    if ui
                        .add(
                            Button::new(
                                RichText::new(self.t("project.cancel")).font(font(12.5, false)),
                            )
                            .fill(p.field)
                            .stroke(Stroke::new(1f32, p.border))
                            .corner_radius(8)
                            .min_size(vec2(96., 32.)),
                        )
                        .clicked()
                    {
                        if !remove {
                            self.skills_action("cancel", &string(&sel, "id"));
                        }
                        self.dialog = Dialog::Settings;
                    }
                });
            },
        );
    }
    fn render_response_details(&mut self, ctx: &Context, ui: &mut Ui, p: Palette) {
        let lang = self.prefs.language.clone();
        let t = |key: &str| translate(&lang, key);
        let d = self.selection.clone();
        let width = (ctx.content_rect().width() - 32.).clamp(360., 568.);
        ui.set_width(width);

        // Single resolved model name (prefer actual model reported by provider)
        let model_name = d["model"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| d["requestedModel"].as_str().filter(|s| !s.trim().is_empty()))
            .unwrap_or("—")
            .to_owned();
        let provider_name = d["provider"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                if d["localGateway"] == true {
                    "Direktes Gateway".into()
                } else {
                    "NextLLMs".into()
                }
            });
        let local = d["localGateway"] == true;
        let input_tokens = d["inputTokens"].as_u64();
        let output_tokens = d["outputTokens"].as_u64();
        let cached_tokens = d["cachedTokens"].as_u64();
        let reasoning_tokens = d["reasoningTokens"].as_u64();
        let total_tokens = d["totalTokens"].as_u64().or_else(|| {
            match (input_tokens, output_tokens) {
                (Some(i), Some(o)) => Some(i.saturating_add(o)),
                _ => None,
            }
        });
        let duration_ms = d["durationMs"].as_u64();
        let ttft_ms = d["ttftMs"].as_u64();
        let generation_ms = d["generationMs"].as_u64();
        let prompt_eval_ms = d["promptEvalMs"].as_u64();
        let prompt_tps = d["promptTokensPerSec"].as_f64();
        let thinking_ms = d["thinkingMs"].as_u64();
        let output_tps = d["outputTokensPerSec"].as_f64().or_else(|| {
            let out = output_tokens?;
            let ms = generation_ms
                .filter(|&m| m > 0)
                .or_else(|| duration_ms.filter(|&m| m > 0))?;
            Some((out as f64 * 1000.0 / ms as f64 * 10.0).round() / 10.0)
        });
        let ms_per_tok = d["msPerToken"].as_f64().or_else(|| {
            let out = output_tokens.filter(|&n| n > 0)?;
            let ms = generation_ms
                .filter(|&m| m > 0)
                .or_else(|| duration_ms.filter(|&m| m > 0))?;
            Some((ms as f64 / out as f64 * 10.0).round() / 10.0)
        });
        let cost_usd = d["costUsd"].as_f64();
        let output_chars = d["outputChars"].as_u64().or_else(|| d["_outputChars"].as_u64());
        let output_words = d["outputWords"].as_u64().or_else(|| d["_outputWords"].as_u64());
        let output_lines = d["outputLines"].as_u64().or_else(|| d["_outputLines"].as_u64());
        let tool_calls = d["toolCalls"].as_u64().or_else(|| d["_toolCalls"].as_u64());
        let chunks = d["chunks"].as_u64();
        let retries = d["retries"].as_u64().unwrap_or(0);
        let effort = d["effort"].as_str().unwrap_or("");
        let finish_reason = d["finishReason"].as_str().unwrap_or("");
        let transport = d["transport"].as_str().unwrap_or("");
        let endpoint = d["endpoint"].as_str().unwrap_or("");
        let api_format = d["apiFormat"].as_str().unwrap_or("");
        let response_id = d["responseId"].as_str().unwrap_or("");
        let fingerprint = d["systemFingerprint"].as_str().unwrap_or("");
        let created_at = d["_createdAt"].as_u64();

        // Header bar
        let head = ui.allocate_space(vec2(width, 54.)).1;
        text(
            ui,
            head.left_top() + vec2(20., 18.),
            Align2::LEFT_CENTER,
            t("response.details"),
            15.,
            true,
            p.text,
        );
        // Model badge under title
        let badge_pos = head.left_top() + vec2(20., 37.);
        let badge_text = format!("{model_name}  ·  {provider_name}");
        ui.painter()
            .with_clip_rect(r(head.left() + 20., head.top() + 27., width - 80., 20.))
            .text(
                badge_pos,
                Align2::LEFT_CENTER,
                &badge_text,
                font(12., false),
                p.muted,
            );
        let close = hit(
            ui,
            r(head.right() - 44., head.top() + 11., 32., 32.),
            "closeDetails",
            p,
            false,
        );
        self.assets
            .icon(ui, close.rect.center(), "close", 17., p.text);
        if close.clicked() {
            self.dialog = Dialog::None;
        }
        ui.painter()
            .hline(head.x_range(), head.bottom(), Stroke::new(1f32, p.line));

        // Scrollable content area
        let max_scroll = (ctx.content_rect().height() - 180.).max(220.);
        ScrollArea::vertical()
            .id_salt("response-details-scroll")
            .max_height(max_scroll)
            .show(ui, |ui| {
                Frame::new()
                    .inner_margin(Margin::symmetric(20, 16))
                    .show(ui, |ui| {
                        let inner_w = width - 40.;
                        ui.set_width(inner_w);

                        // 4 Hero KPI Cards
                        let gap = 8.;
                        let card_w = ((inner_w - gap * 3.) / 4.).max(72.);
                        let speed_val = output_tps
                            .map(|v| format!("{v:.1} tok/s"))
                            .unwrap_or_else(|| "—".into());
                        let speed_sub = ms_per_tok
                            .map(|v| format!("{v:.1} ms/tok"))
                            .unwrap_or_else(|| "—".into());
                        let runtime_val = duration_ms
                            .map(format_duration)
                            .unwrap_or_else(|| "—".into());
                        let runtime_sub = ttft_ms
                            .map(|v| format!("TTFT {}", format_duration(v)))
                            .unwrap_or_else(|| "—".into());
                        let tokens_val = total_tokens
                            .map(format_count)
                            .unwrap_or_else(|| "—".into());
                        let tokens_sub = match (input_tokens, output_tokens) {
                            (Some(i), Some(o)) => {
                                format!("{} · {}", format_count(i), format_count(o))
                            }
                            _ => "—".into(),
                        };
                        let (mode_title, mode_val, mode_sub) = if let Some(cost) = cost_usd.filter(|&c| c > 0.0) {
                            (t("response.cost"), format!("${cost:.4}"), provider_name.clone())
                        } else if local {
                            (t("response.local"), t("response.localFree").into(), provider_name.clone())
                        } else {
                            (
                                t("response.effort"),
                                if effort.is_empty() { "—".into() } else { format_effort(effort) },
                                provider_name.clone(),
                            )
                        };
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            for (label, val, sub, accent_dot) in [
                                (t("response.speed"), speed_val, speed_sub, p.accent),
                                (t("response.runtime"), runtime_val, runtime_sub, Color32::from_rgb(56, 165, 118)),
                                (t("response.tokens"), tokens_val, tokens_sub, Color32::from_rgb(135, 108, 224)),
                                (mode_title, mode_val, mode_sub, Color32::from_rgb(220, 148, 60)),
                            ] {
                                let rect = ui.allocate_space(vec2(card_w, 68.)).1;
                                surface(ui, rect, 10, p.raised, p.line);
                                ui.painter().circle_filled(
                                    rect.left_top() + vec2(12., 16.),
                                    3.0,
                                    accent_dot,
                                );
                                ui.painter()
                                    .with_clip_rect(rect.shrink(6.))
                                    .text(
                                        rect.left_top() + vec2(20., 16.),
                                        Align2::LEFT_CENTER,
                                        label,
                                        font(11., false),
                                        p.muted,
                                    );
                                ui.painter()
                                    .with_clip_rect(rect.shrink(6.))
                                    .text(
                                        rect.left_top() + vec2(10., 36.),
                                        Align2::LEFT_CENTER,
                                        &val,
                                        font(14., true),
                                        p.text,
                                    );
                                ui.painter()
                                    .with_clip_rect(rect.shrink(6.))
                                    .text(
                                        rect.left_top() + vec2(10., 54.),
                                        Align2::LEFT_CENTER,
                                        &sub,
                                        font(10.5, false),
                                        p.muted,
                                    );
                            }
                        });

                        // Token distribution bar
                        if let Some(total) = total_tokens.filter(|&n| n > 0) {
                            ui.add_space(12.);
                            let cached = cached_tokens.unwrap_or(0).min(input_tokens.unwrap_or(0));
                            let uncached_in = input_tokens.unwrap_or(0).saturating_sub(cached);
                            let reasoning = reasoning_tokens.unwrap_or(0).min(output_tokens.unwrap_or(0));
                            let visible_out = output_tokens.unwrap_or(0).saturating_sub(reasoning);
                            let sum = (uncached_in + cached + visible_out + reasoning).max(total).max(1) as f32;
                            let bar_rect = ui.allocate_space(vec2(inner_w, 8.)).1;
                            ui.painter().rect_filled(bar_rect, 4, p.field);
                            let segments = [
                                (uncached_in as f32 / sum, Color32::from_rgb(76, 141, 224), t("response.input")),
                                (cached as f32 / sum, Color32::from_rgb(56, 165, 118), t("response.cachedTokens")),
                                (visible_out as f32 / sum, Color32::from_rgb(135, 108, 224), t("response.output")),
                                (reasoning as f32 / sum, Color32::from_rgb(220, 148, 60), t("response.reasoningTokens")),
                            ];
                            let mut cursor_x = bar_rect.left();
                            for (frac, color, _) in segments {
                                if frac <= 0.001 {
                                    continue;
                                }
                                let seg_w = (bar_rect.width() * frac).max(3.0).min(bar_rect.right() - cursor_x);
                                if seg_w > 0.0 {
                                    ui.painter().rect_filled(
                                        Rect::from_min_size(pos2(cursor_x, bar_rect.top()), vec2(seg_w, bar_rect.height())),
                                        3,
                                        color,
                                    );
                                    cursor_x += seg_w;
                                }
                            }
                            ui.add_space(5.);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(12., 2.);
                                for (frac, color, label) in segments {
                                    if frac <= 0.001 {
                                        continue;
                                    }
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 4.;
                                        let dot = ui.allocate_space(vec2(8., 12.)).1;
                                        ui.painter().circle_filled(dot.center(), 3.2, color);
                                        ui.label(
                                            RichText::new(format!("{label} {:.0}%", frac * 100.))
                                                .font(font(11., false))
                                                .color(p.muted),
                                        );
                                    });
                                }
                            });
                        }

                        ui.add_space(14.);

                        // Section 1: Model & connection (ONLY ONE model row!)
                        let mut model_rows: Vec<(String, String)> = vec![
                            (t("response.actualModel").into(), model_name.clone()),
                            (t("response.provider").into(), provider_name.clone()),
                        ];
                        if !endpoint.is_empty() {
                            model_rows.push((t("response.endpoint").into(), endpoint.into()));
                        }
                        if !transport.is_empty() {
                            let tr = if let Some(c) = chunks.filter(|&n| n > 0) {
                                format!("{transport} ({c})")
                            } else {
                                transport.into()
                            };
                            model_rows.push((t("response.transport").into(), tr));
                        }
                        if !effort.is_empty() {
                            model_rows.push((t("response.effort").into(), format_effort(effort)));
                        }
                        if !finish_reason.is_empty() {
                            model_rows.push((t("response.finishReason").into(), finish_reason.into()));
                        }
                        details_section(ui, p, t("response.sectionModel"), &model_rows);

                        ui.add_space(10.);

                        // Section 2: Performance & timing
                        let mut perf_rows: Vec<(String, String)> = vec![
                            (
                                t("response.duration").into(),
                                duration_ms.map(format_duration).unwrap_or_else(|| "—".into()),
                            ),
                            (
                                t("response.ttft").into(),
                                ttft_ms.map(format_duration).unwrap_or_else(|| "—".into()),
                            ),
                            (
                                t("response.generationTime").into(),
                                generation_ms.map(format_duration).unwrap_or_else(|| "—".into()),
                            ),
                        ];
                        if prompt_eval_ms.is_some() || prompt_tps.is_some() {
                            let pe = match (prompt_eval_ms, prompt_tps) {
                                (Some(ms), Some(tps)) => format!("{} ({tps:.1} tok/s)", format_duration(ms)),
                                (Some(ms), None) => format_duration(ms),
                                (None, Some(tps)) => format!("{tps:.1} tok/s"),
                                (None, None) => "—".into(),
                            };
                            perf_rows.push((t("response.promptEval").into(), pe));
                        }
                        if let Some(tm) = thinking_ms.filter(|&n| n > 0) {
                            perf_rows.push((t("response.thinkingTime").into(), format_duration(tm)));
                        }
                        perf_rows.push((
                            t("response.rate").into(),
                            output_tps.map(|v| format!("{v:.1} tok/s")).unwrap_or_else(|| "—".into()),
                        ));
                        perf_rows.push((
                            t("response.msPerToken").into(),
                            ms_per_tok.map(|v| format!("{v:.1} ms")).unwrap_or_else(|| "—".into()),
                        ));
                        details_section(ui, p, t("response.sectionPerformance"), &perf_rows);

                        ui.add_space(10.);

                        // Section 3: Tokens & content
                        let mut token_rows: Vec<(String, String)> = vec![
                            (
                                t("response.input").into(),
                                input_tokens.map(format_count).unwrap_or_else(|| "—".into()),
                            ),
                            (
                                t("response.output").into(),
                                output_tokens.map(format_count).unwrap_or_else(|| "—".into()),
                            ),
                            (
                                t("response.tokensTotal").into(),
                                total_tokens.map(format_count).unwrap_or_else(|| "—".into()),
                            ),
                        ];
                        if let Some(c) = cached_tokens.filter(|&n| n > 0) {
                            let pct = input_tokens
                                .filter(|&i| i > 0)
                                .map(|i| format!(" ({:.0}%)", c as f64 * 100. / i as f64))
                                .unwrap_or_default();
                            token_rows.push((
                                t("response.cachedTokens").into(),
                                format!("{}{pct}", format_count(c)),
                            ));
                        }
                        if let Some(r) = reasoning_tokens.filter(|&n| n > 0) {
                            token_rows.push((t("response.reasoningTokens").into(), format_count(r)));
                        }
                        if let (Some(ch), Some(wd), Some(ln)) = (output_chars, output_words, output_lines) {
                            token_rows.push((
                                t("response.contentSize").into(),
                                format!(
                                    "{} {} · {} {} · {} {}",
                                    format_count(ch),
                                    t("response.chars"),
                                    format_count(wd),
                                    t("response.words"),
                                    format_count(ln),
                                    t("response.lines"),
                                ),
                            ));
                        }
                        if let Some(tc) = tool_calls.filter(|&n| n > 0) {
                            token_rows.push((t("response.toolCalls").into(), tc.to_string()));
                        }
                        let cost_label = if let Some(cost) = cost_usd {
                            format!("${cost:.6}")
                        } else if local {
                            format!("{} ({})", t("response.localFree"), t("response.local"))
                        } else {
                            "—".into()
                        };
                        token_rows.push((t("response.cost").into(), cost_label));
                        details_section(ui, p, t("response.sectionTokens"), &token_rows);

                        ui.add_space(10.);

                        // Section 4: Collapsible technical details
                        let mut tech_rows: Vec<(String, String)> = Vec::new();
                        if !response_id.is_empty() {
                            tech_rows.push((t("response.responseId").into(), response_id.into()));
                        }
                        if !fingerprint.is_empty() {
                            tech_rows.push((t("response.fingerprint").into(), fingerprint.into()));
                        }
                        if !api_format.is_empty() {
                            tech_rows.push((t("response.apiFormat").into(), api_format.into()));
                        }
                        if let Some(ts) = created_at {
                            tech_rows.push((t("response.timestamp").into(), format_timestamp(ts)));
                        }
                        if retries > 0 {
                            tech_rows.push((t("response.retries").into(), retries.to_string()));
                        }
                        if d["usedReasoningFallback"] == true {
                            tech_rows.push(("Fallback".into(), "Reasoning".into()));
                        }
                        let clean_json = clean_metrics_json(&d);
                        ui.collapsing(
                            RichText::new(t("response.sectionTechnical"))
                                .font(font(12.5, true))
                                .color(p.muted),
                            |ui| {
                                if !tech_rows.is_empty() {
                                    ui.add_space(4.);
                                    details_section(ui, p, "", &tech_rows);
                                }
                                ui.add_space(6.);
                                let pretty = serde_json::to_string_pretty(&clean_json)
                                    .unwrap_or_else(|_| "{}".into());
                                Frame::new()
                                    .fill(p.field)
                                    .corner_radius(8)
                                    .inner_margin(10)
                                    .show(ui, |ui| {
                                        ScrollArea::both()
                                            .id_salt("details-raw-json")
                                            .max_height(150.)
                                            .show(ui, |ui| {
                                                ui.add(
                                                    Label::new(
                                                        RichText::new(pretty)
                                                            .monospace()
                                                            .size(11.5)
                                                            .color(p.text),
                                                    )
                                                    .selectable(true),
                                                );
                                            });
                                    });
                            },
                        );
                    });
            });

        // Sticky footer bar
        let footer = ui.allocate_space(vec2(width, 54.)).1;
        ui.painter()
            .hline(footer.x_range(), footer.top(), Stroke::new(1f32, p.line));
        let copied_kind = self
            .details_copied
            .filter(|(_, at)| at.elapsed() < Duration::from_secs(2))
            .map(|(k, _)| k);
        ui.scope_builder(
            UiBuilder::new().max_rect(footer.shrink2(vec2(20., 10.))),
            |ui| {
                ui.horizontal_centered(|ui| {
                    let summary_label = if copied_kind == Some("summary") {
                        format!("✓ {}", t("response.copied"))
                    } else {
                        t("response.copySummary").into()
                    };
                    if ui
                        .add(
                            Button::new(RichText::new(summary_label).font(font(12., false)))
                                .fill(p.field)
                                .stroke(Stroke::new(1f32, p.border))
                                .corner_radius(8)
                                .min_size(vec2(0., 32.)),
                        )
                        .clicked()
                    {
                        let summary = format!(
                            "{}: {}\n{}: {}\n{}: {}\n{}: {}\n{}: {}\n{}: {}\n{}: {}\n{}: {}",
                            t("response.actualModel"),
                            model_name,
                            t("response.provider"),
                            provider_name,
                            t("response.duration"),
                            duration_ms.map(format_duration).unwrap_or_else(|| "—".into()),
                            t("response.ttft"),
                            ttft_ms.map(format_duration).unwrap_or_else(|| "—".into()),
                            t("response.rate"),
                            output_tps.map(|v| format!("{v:.1} tok/s")).unwrap_or_else(|| "—".into()),
                            t("response.input"),
                            input_tokens.map(format_count).unwrap_or_else(|| "—".into()),
                            t("response.output"),
                            output_tokens.map(format_count).unwrap_or_else(|| "—".into()),
                            t("response.tokensTotal"),
                            total_tokens.map(format_count).unwrap_or_else(|| "—".into()),
                        );
                        ctx.copy_text(summary);
                        self.details_copied = Some(("summary", Instant::now()));
                    }
                    let json_label = if copied_kind == Some("json") {
                        format!("✓ {}", t("response.copied"))
                    } else {
                        t("response.copyJson").into()
                    };
                    if ui
                        .add(
                            Button::new(RichText::new(json_label).font(font(12., false)))
                                .fill(p.field)
                                .stroke(Stroke::new(1f32, p.border))
                                .corner_radius(8)
                                .min_size(vec2(0., 32.)),
                        )
                        .clicked()
                    {
                        let pretty = serde_json::to_string_pretty(&clean_metrics_json(&d))
                            .unwrap_or_else(|_| "{}".into());
                        ctx.copy_text(pretty);
                        self.details_copied = Some(("json", Instant::now()));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                Button::new(
                                    RichText::new(t("response.close"))
                                        .font(font(12.5, true))
                                        .color(p.canvas),
                                )
                                .fill(p.text)
                                .corner_radius(8)
                                .min_size(vec2(88., 32.)),
                            )
                            .clicked()
                        {
                            self.dialog = Dialog::None;
                        }
                    });
                });
            },
        );
    }
    fn render_settings(&mut self, ui: &mut Ui, p: Palette) {
        let size = (ui.ctx().content_rect().size() - vec2(16., 32.)).min(vec2(1022., 728.));
        let area = ui.allocate_space(size).1;
        let origin = area.min;
        text(
            ui,
            origin + vec2(16., 22.),
            Align2::LEFT_CENTER,
            self.t("settings.title"),
            14.,
            true,
            p.text,
        );
        let close = hit(
            ui,
            r(area.right() - 42., area.top() + 6., 32., 32.),
            "closeSettings",
            p,
            false,
        );
        self.assets
            .icon(ui, close.rect.center(), "close", 18., p.text);
        if close.clicked() {
            self.dialog = Dialog::None;
            self.key.clear();
        }
        ui.painter()
            .hline(area.x_range(), origin.y + 44., Stroke::new(1f32, p.line));
        let nav = r(origin.x, origin.y + 45., 210., size.y - 45.);
        surface(ui, nav, 0, p.canvas, p.line);
        let search = self.t("settings.search");
        ui.put(
            r(nav.left() + 16., nav.top() + 14., 178., 32.),
            TextEdit::singleline(&mut self.settings_filter)
                .margin(Margin::symmetric(10, 6))
                .hint_text(RichText::new(search).color(p.muted)),
        );
        let mut y = nav.top() + 61.;
        for (i, (icon, key)) in [
            ("settings", "General"),
            ("code", "Provider"),
            ("spark", "Skills"),
            ("usage", "Usage"),
            ("monitor", "System"),
            ("file", "Info"),
        ]
        .iter()
        .zip([0, 1, 3, 4, 5, 6])
        .map(|(entry, index)| (index, entry))
        {
            if i == 0 || i == 5 {
                y += if i == 0 { 15. } else { 26. };
                text(
                    ui,
                    pos2(nav.left() + 16., y),
                    Align2::LEFT_CENTER,
                    self.t(if i == 0 {
                        "settings.groupPrefs"
                    } else {
                        "settings.groupLocal"
                    }),
                    12.,
                    false,
                    p.muted,
                );
                y += 16.;
            }
            let label = self.t(&format!("settings.tab{key}"));
            if !label
                .to_lowercase()
                .contains(&self.settings_filter.to_lowercase())
            {
                continue;
            }
            if self
                .assets
                .row(
                    ui,
                    r(nav.left() + 16., y, 178., 32.),
                    icon,
                    label,
                    p,
                    i == self.settings_tab,
                )
                .clicked()
            {
                self.settings(i)
            }
            y += 32.;
        }
        let body = Rect::from_min_max(nav.right_top() + vec2(16., 16.), area.max - vec2(16., 16.));
        region(ui, body, "settings-content", |ui| {
            ScrollArea::vertical()
                .scroll_bar_visibility(scroll_area::ScrollBarVisibility::AlwaysHidden)
                .id_salt(self.settings_tab)
                .show(ui, |ui| {
                    ui.set_width(body.width());
                    self.preferences(ui, p);
                });
        });
    }
    fn preferences(&mut self, ui: &mut Ui, p: Palette) {
        let lang = self.prefs.language.clone();
        let t = |s: &str| translate(&lang, s);
        match self.settings_tab {
            0 => {
                ui.label(
                    RichText::new(t("settings.appearance"))
                        .font(font(15., true))
                        .color(p.text),
                );
                ui.add_space(9.);
                options(
                    ui,
                    t("settings.language"),
                    &mut self.prefs.language,
                    &[
                        ("system", t("settings.languageSystem")),
                        ("de", "Deutsch"),
                        ("en", "English"),
                        ("tr", "Türkçe"),
                    ],
                );
                options(
                    ui,
                    t("settings.theme"),
                    &mut self.prefs.theme,
                    &[
                        ("system", t("settings.themeSystem")),
                        ("light", t("settings.themeLight")),
                        ("dark", t("settings.themeDark")),
                    ],
                );
                options(
                    ui,
                    t("settings.accent"),
                    &mut self.prefs.accent,
                    &[
                        ("account", t("settings.accountColor")),
                        ("orange", t("settings.orange")),
                        ("forest", t("settings.green")),
                        ("ocean", t("settings.blue")),
                        ("orchid", t("settings.purple")),
                        ("sunset", t("settings.pink")),
                        ("neutral", t("settings.gray")),
                    ],
                );
                let mut size = self.prefs.font_size.to_string();
                options(
                    ui,
                    t("settings.fontSize"),
                    &mut size,
                    &[
                        ("13", t("settings.fontSmall")),
                        ("14", t("settings.fontNormal")),
                        ("16", t("settings.fontLarge")),
                    ],
                );
                self.prefs.font_size = size.parse().unwrap_or(14);
                switch(ui, t("settings.snowTheme"), &mut self.prefs.snow_theme, p);
                ui.add_space(25.);
                ui.label(
                    RichText::new(t("settings.chatBehavior"))
                        .font(font(15., true))
                        .color(p.text),
                );
                ui.add_space(9.);
                switch(
                    ui,
                    t("settings.enterToSend"),
                    &mut self.prefs.enter_to_send,
                    p,
                );
                switch(ui, t("settings.autoScroll"), &mut self.prefs.auto_scroll, p);
                if switch(
                    ui,
                    t("settings.soundOnDone"),
                    &mut self.prefs.sound_on_done,
                    p,
                ) && self.prefs.sound_on_done
                {
                    platform::sound();
                }
                ui.add_space(25.);
                ui.label(
                    RichText::new(t("settings.customInstructions"))
                        .font(font(15., true))
                        .color(p.text),
                );
                ui.add_space(6.);
                ui.label(
                    RichText::new(t("settings.customInstructionsDesc"))
                        .font(font(13., false))
                        .color(p.muted),
                );
                ui.add_space(4.);
                Frame::new()
                    .fill(p.field)
                    .corner_radius(8)
                    .stroke(Stroke::new(1f32, p.border))
                    .inner_margin(10)
                    .show(ui, |ui| {
                        ScrollArea::vertical().max_height(66.).show(ui, |ui| {
                            ui.add(
                                TextEdit::multiline(&mut self.prefs.custom_instructions)
                                    .desired_width(f32::INFINITY)
                                    .desired_rows(4)
                                    .font(font(13., false))
                                    .hint_text(
                                        RichText::new(t("settings.customInstructionsPlaceholder"))
                                            .color(p.muted),
                                    )
                                    .frame(false)
                                    .margin(0)
                                    .char_limit(6000),
                            );
                        });
                    });
                ui.add_space(29.);
                ui.label(RichText::new(t("settings.account")).font(font(15., true)));
                ui.add_space(6.);
                let is_gateway = self.session["localGateway"] == true;
                let has_account = self.session["accountUser"].is_object();
                settings_card(ui, p, |ui| {
                    if has_account || !is_gateway {
                        let acct = if has_account {
                            &self.session["accountUser"]
                        } else {
                            &self.session["user"]
                        };
                        let name = string(acct, "displayName");
                        let sub_owned = if is_gateway {
                            t("account.gatewayActive").to_owned()
                        } else {
                            string(acct, "plan")
                        };
                        let initials = name
                            .split_whitespace()
                            .filter_map(|s| s.chars().next())
                            .take(2)
                            .collect::<String>()
                            .to_uppercase();
                        ui.horizontal(|ui| {
                            let rect = ui.allocate_space(vec2(34., 34.)).1;
                            self.account_avatar(ui, rect.center(), 16., p, &initials);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.;
                                ui.strong(&name);
                                ui.label(
                                    RichText::new(&sub_owned)
                                        .font(font(11.5, false))
                                        .color(if is_gateway { p.accent } else { p.muted }),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add(
                                        Button::new(
                                            RichText::new(t("account.signOutAccount"))
                                                .font(font(12., false)),
                                        )
                                        .fill(p.field)
                                        .stroke(Stroke::new(1f32, p.border))
                                        .corner_radius(7),
                                    )
                                    .clicked()
                                {
                                    if is_gateway {
                                        self.gateway_pending = true;
                                        job(&self.app, "account-signed-out", |a| async move {
                                            sign_out_account(a.clone(), a.state()).await
                                        });
                                    } else {
                                        self.logout();
                                    }
                                }
                                if is_gateway {
                                    if ui
                                        .add_enabled(
                                            !self.gateway_pending && !self.busy,
                                            Button::new(
                                                RichText::new(t("gateway.switchAccount"))
                                                    .font(font(12., false)),
                                            )
                                            .fill(p.field)
                                            .stroke(Stroke::new(1f32, p.border))
                                            .corner_radius(7),
                                        )
                                        .clicked()
                                    {
                                        self.gateway_pending = true;
                                        job(&self.app, "account-enabled", switch_to_account);
                                    }
                                }
                            });
                        });
                    } else {
                        ui.horizontal(|ui| {
                            let rect = ui.allocate_space(vec2(34., 34.)).1;
                            ui.painter().circle_filled(rect.center(), 16., p.selected);
                            self.assets.icon(ui, rect.center(), "gateway", 16., p.text);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.;
                                ui.strong(t("account.gatewayOnly"));
                                ui.label(
                                    RichText::new(t("account.gatewayOnlyDesc"))
                                        .font(font(11.5, false))
                                        .color(p.muted),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add_enabled(
                                        !self.gateway_pending && !self.busy,
                                        Button::new(
                                            RichText::new(t("account.disconnectGateway"))
                                                .font(font(12., false)),
                                        )
                                        .fill(p.field)
                                        .stroke(Stroke::new(1f32, p.border))
                                        .corner_radius(7),
                                    )
                                    .clicked()
                                {
                                    self.gateway_pending = true;
                                    job(&self.app, "gateway-disconnected", |a| async move {
                                        disconnect_local_gateway(a.clone(), a.state()).await
                                    });
                                }
                                if ui
                                    .add_enabled(
                                        !self.gateway_pending && !self.offline,
                                        Button::new(
                                            RichText::new(t("account.signInNextllms"))
                                                .font(font(12., true))
                                                .color(p.canvas),
                                        )
                                        .fill(p.text)
                                        .corner_radius(7),
                                    )
                                    .clicked()
                                {
                                    self.gateway_pending = true;
                                    job(&self.app, "account-signed-in", |a| async move {
                                        sign_in(a.clone(), a.state()).await
                                    });
                                }
                            });
                        });
                    }
                });
                ui.add_space(15.);
                ui.collapsing(t("settings.localOptions"), |ui| {
                    switch(
                        ui,
                        t("settings.defaultInstructions"),
                        &mut self.prefs.default_instructions,
                        p,
                    );
                    if self.legacy > 0
                        && ui
                            .button(format!("{} ({})", t("settings.legacyImport"), self.legacy))
                            .clicked()
                    {
                        job(&self.app, "imported", |a| async move {
                            import_legacy_chats(a.clone(), a.state()).await
                        });
                    }
                    if ui.button(t("settings.clearCacheBtn")).clicked() {
                        self.prefs.titles.clear();
                    }
                });
            }
            1 => {
                ui.heading(t("settings.providerTitle"));
                ui.weak(t("gateway.providerHelp"));
                let local = self.session["localGateway"] == true;
                let available =
                    !self.gateway_pending && !self.busy && !self.editor.dirty() && !self.offline;
                ui.add_space(10.);
                settings_card(ui, p, |ui| {
                    ui.strong("NextLLMs");
                    ui.weak(t("gateway.nextllmsDescription"));
                    if local {
                        if ui
                            .add_enabled(available, Button::new(t("gateway.switchAccount")))
                            .clicked()
                        {
                            self.gateway_pending = true;
                            self.provider_status = t("gateway.switching").into();
                            job(&self.app, "account-enabled", switch_to_account);
                        }
                    } else {
                        ui.colored_label(p.accent, t("skills.active"));
                    }
                });
                ui.add_space(10.);
                settings_card(ui, p, |ui| {
                    ui.strong(t("gateway.direct"));
                    ui.weak(t("gateway.directDescription"));
                    if local || self.provider == "local" {
                        ui.add_enabled_ui(!self.gateway_pending, |ui| self.gateway_form(ui));
                        if ui
                            .add_enabled(
                                available && !self.config.url.trim().is_empty(),
                                Button::new(t(if local {
                                    "settings.saveSettings"
                                } else {
                                    "onb.gwConnect"
                                })),
                            )
                            .clicked()
                        {
                            let config = self.config.clone();
                            let key = self.key.clone();
                            self.gateway_pending = true;
                            self.provider_status = t("gateway.testing").into();
                            job(&self.app, "local-saved", move |a| async move {
                                connect_local_gateway(a.clone(), a.state(), config, key).await
                            });
                        }
                    } else if ui
                        .add_enabled(available, Button::new(t("gateway.configure")))
                        .clicked()
                    {
                        self.provider = "local".into();
                        self.provider_status.clear();
                        self.config = auth::GatewayConfig {
                            format: "openai".into(),
                            url: "http://localhost:11434".into(),
                            model: String::new(),
                            auth_method: "none".into(),
                            auth_header_name: String::new(),
                            models: vec![],
                            discover: true,
                        };
                        job(&self.app, "local-draft", |_| async {
                            gateway::configuration()
                        });
                    }
                });
            }
            3 => {
                ui.heading(t("skills.title"));
                ui.weak(t("skills.desc"));
                ui.add_space(10.);
                ui.horizontal_wrapped(|ui| {
                    Frame::new()
                        .fill(p.field)
                        .corner_radius(8)
                        .stroke(Stroke::new(1f32, p.border))
                        .inner_margin(Margin::symmetric(9, 5))
                        .show(ui, |ui| {
                            ui.add(
                                TextEdit::singleline(&mut self.skills_filter)
                                    .desired_width(164.)
                                    .frame(false)
                                    .hint_text(RichText::new(t("settings.search")).color(p.muted)),
                            );
                        });
                    for (key, operation) in [
                        ("skills.importZip", "zip"),
                        ("skills.importFolder", "folder"),
                    ] {
                        if ui
                            .add(
                                Button::new(RichText::new(t(key)).font(font(12., false)))
                                    .fill(p.field)
                                    .stroke(Stroke::new(1f32, p.border))
                                    .corner_radius(8)
                                    .min_size(vec2(0., 30.)),
                            )
                            .clicked()
                        {
                            self.skills_action(operation, "");
                        }
                    }
                    let check_label = if self.skill_updates_busy {
                        t("skills.checkingUpdates")
                    } else {
                        t("skills.checkUpdates")
                    };
                    if ui
                        .add_enabled(
                            !self.skill_updates_busy && !self.offline,
                            Button::new(RichText::new(check_label).font(font(12., false)))
                                .fill(p.field)
                                .stroke(Stroke::new(1f32, p.border))
                                .corner_radius(8)
                                .min_size(vec2(0., 30.)),
                        )
                        .clicked()
                    {
                        self.skill_updates_busy = true;
                        self.skill_status.clear();
                        job(&self.app, "skill-updates", |a| async move {
                            check_skill_updates(a.clone(), a.state()).await
                        });
                    }
                    if self.skill_updates_busy {
                        ui.spinner();
                    }
                });
                if !self.skill_status.is_empty() {
                    ui.add_space(6.);
                    ui.label(
                        RichText::new(&self.skill_status)
                            .font(font(12., false))
                            .color(p.accent),
                    );
                }
                ui.add_space(10.);
                let filter = self.skills_filter.trim().to_lowercase();
                let mut count = 0;
                for skill in self.skills.clone() {
                    let name = string(&skill, "name");
                    let description = string(&skill, "description");
                    let version = string(&skill, "version");
                    let author = string(&skill, "author");
                    let author_link = string(&skill, "authorLink");
                    let author_email = string(&skill, "authorEmail");
                    let logo_url = string(&skill, "logoUrl");
                    if !filter.is_empty()
                        && !name.to_lowercase().contains(&filter)
                        && !description.to_lowercase().contains(&filter)
                        && !author.to_lowercase().contains(&filter)
                    {
                        continue;
                    }
                    count += 1;
                    let update_info = self.skill_updates.get(&name).cloned();
                    let update_avail = update_info
                        .as_ref()
                        .is_some_and(|u| u["available"] == true);
                    let latest_ver = update_info
                        .as_ref()
                        .and_then(|u| u["latest"].as_str())
                        .unwrap_or("")
                        .to_owned();
                    let is_updating = self.skill_updating == name;
                    Frame::new()
                        .fill(p.raised)
                        .stroke(Stroke::new(1f32, p.line))
                        .corner_radius(10)
                        .inner_margin(12)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let logo_rect = ui.allocate_space(vec2(32., 32.)).1;
                                self.paint_skill_logo(ui, logo_rect, &logo_url, p);
                                ui.add_space(6.);
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 2.;
                                    ui.horizontal(|ui| {
                                        ui.add(
                                            Label::new(
                                                RichText::new(format!("/{name}"))
                                                    .font(font(13.5, true))
                                                    .color(p.text),
                                            )
                                            .truncate(),
                                        )
                                        .on_hover_text(&description);
                                        if !version.is_empty() {
                                            let vt = format!("v{version}");
                                            let vw = ui
                                                .painter()
                                                .layout_no_wrap(vt.clone(), font(10., false), p.muted)
                                                .size()
                                                .x
                                                + 10.;
                                            let vr = ui.allocate_space(vec2(vw, 17.)).1;
                                            surface(ui, vr, 5, p.field, p.line);
                                            text(
                                                ui,
                                                vr.center(),
                                                Align2::CENTER_CENTER,
                                                &vt,
                                                10.,
                                                false,
                                                p.muted,
                                            );
                                        }
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            // Small red rectangular trash icon button
                                            let (trect, tres) =
                                                ui.allocate_exact_size(vec2(28., 26.), Sense::click());
                                            let tres = tres
                                                .on_hover_cursor(CursorIcon::PointingHand)
                                                .on_hover_text(t("skills.remove"));
                                            let danger = Color32::from_rgb(220, 76, 72);
                                            let fill_alpha = if tres.hovered() { 0.24 } else { 0.12 };
                                            surface(
                                                ui,
                                                trect,
                                                7,
                                                danger.gamma_multiply(fill_alpha),
                                                danger.gamma_multiply(0.45),
                                            );
                                            self.assets.icon(ui, trect.center(), "trash", 14., danger);
                                            if tres.clicked() {
                                                self.selection = skill.clone();
                                                self.open_dialog(Dialog::Skill);
                                            }

                                            ui.add_space(6.);

                                            // Smooth animated switch instead of checkbox
                                            let mut enabled = skill["enabled"] == true;
                                            if mini_switch(
                                                ui,
                                                Id::new(("skill-sw", &name)),
                                                &mut enabled,
                                                p,
                                            ) {
                                                self.skills_action(
                                                    if enabled { "enable" } else { "disable" },
                                                    &string(&skill, "id"),
                                                );
                                            }

                                            if update_avail {
                                                ui.add_space(6.);
                                                let lbl = if is_updating {
                                                    t("skills.updating").into()
                                                } else {
                                                    format!("↑ v{latest_ver}")
                                                };
                                                if ui
                                                    .add_enabled(
                                                        !is_updating,
                                                        Button::new(
                                                            RichText::new(lbl)
                                                                .font(font(11.5, true))
                                                                .color(Color32::WHITE),
                                                        )
                                                        .fill(p.accent)
                                                        .corner_radius(7)
                                                        .min_size(vec2(0., 24.)),
                                                    )
                                                    .on_hover_text(t("skills.updateAvailable"))
                                                    .clicked()
                                                {
                                                    self.skill_updating = name.clone();
                                                    let sname = name.clone();
                                                    job(&self.app, "skill-updated", move |a| async move {
                                                        update_installed_skill(a.clone(), a.state(), sname).await
                                                    });
                                                }
                                            }
                                        });
                                    });
                                    if !description.is_empty() {
                                        ui.add(
                                            Label::new(
                                                RichText::new(&description)
                                                    .font(font(12., false))
                                                    .color(p.muted),
                                            )
                                            .truncate(),
                                        )
                                        .on_hover_text(&description);
                                    }
                                    if !author.is_empty() || !author_email.is_empty() {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing.x = 5.;
                                            if !author.is_empty() {
                                                ui.label(
                                                    RichText::new(t("skills.by"))
                                                        .font(font(11., false))
                                                        .color(p.muted),
                                                );
                                                if !author_link.is_empty() {
                                                    if ui
                                                        .link(
                                                            RichText::new(&author)
                                                                .font(font(11., false))
                                                                .color(p.accent),
                                                        )
                                                        .on_hover_text(&author_link)
                                                        .clicked()
                                                    {
                                                        let _ = open_external_url(author_link.clone());
                                                    }
                                                } else {
                                                    ui.label(
                                                        RichText::new(&author)
                                                            .font(font(11., false))
                                                            .color(p.muted),
                                                    );
                                                }
                                            }
                                            if !author_email.is_empty() {
                                                ui.label(
                                                    RichText::new(format!("· {author_email}"))
                                                        .font(font(11., false))
                                                        .color(p.muted),
                                                );
                                            }
                                        });
                                    }
                                });
                            });
                        });
                    ui.add_space(6.);
                }
                if count == 0 {
                    ui.weak(t(if filter.is_empty() {
                        "skills.empty"
                    } else {
                        "skills.noMatch"
                    }));
                }
            }
            4 => {
                let is_gateway = self.session["localGateway"] == true;
                let has_account = self.session["accountUser"].is_object();
                if is_gateway {
                    ui.heading(t("usage.localTitle"));
                    ui.weak(t("usage.localDesc"));
                    ui.add_space(12.);
                    let stats = &self.gateway_stats;
                    let provider_name = stats["provider"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .unwrap_or("Direktes Gateway");
                    let model_name = stats["model"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .unwrap_or("—");
                    let endpoint = stats["endpoint"].as_str().unwrap_or("");
                    settings_card(ui, p, |ui| {
                        ui.horizontal(|ui| {
                            let ic = ui.allocate_space(vec2(32., 32.)).1;
                            ui.painter().circle_filled(ic.center(), 15., p.selected);
                            self.assets.icon(ui, ic.center(), "gateway", 15., p.text);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.;
                                ui.strong(provider_name);
                                if !endpoint.is_empty() {
                                    ui.label(
                                        RichText::new(endpoint)
                                            .font(font(11.5, false))
                                            .color(p.muted),
                                    );
                                }
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let badge_text = t("usage.localUnlimited");
                                let bw = ui
                                    .painter()
                                    .layout_no_wrap(badge_text.into(), font(11., true), p.accent)
                                    .size()
                                    .x
                                    + 18.;
                                let brect = ui.allocate_space(vec2(bw, 24.)).1;
                                surface(ui, brect, 12, p.accent.gamma_multiply(0.16), p.accent.gamma_multiply(0.4));
                                text(
                                    ui,
                                    brect.center(),
                                    Align2::CENTER_CENTER,
                                    badge_text,
                                    11.,
                                    true,
                                    p.accent,
                                );
                            });
                        });
                        if model_name != "—" {
                            ui.add_space(10.);
                            ui.horizontal(|ui| {
                                ui.weak(t("usage.activeModel"));
                                ui.monospace(model_name);
                            });
                        }
                    });
                    ui.add_space(10.);
                    let chats_n = stats["chats"].as_u64().unwrap_or(self.chats.len() as u64);
                    let replies_n = stats["replies"].as_u64().unwrap_or(0);
                    let in_tok = stats["inputTokens"].as_u64().unwrap_or(0);
                    let out_tok = stats["outputTokens"].as_u64().unwrap_or(0);
                    let tot_tok = stats["totalTokens"].as_u64().unwrap_or(in_tok + out_tok);
                    let avg_tps = stats["avgTokensPerSec"]
                        .as_f64()
                        .map(|v| format!("{v:.1} tok/s"))
                        .unwrap_or_else(|| "—".into());
                    let gap = 8.;
                    let total_w = ui.available_width();
                    let cw = ((total_w - gap * 3.) / 4.).max(90.);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for (label, val, sub, dot) in [
                            (t("usage.chats"), format_count(chats_n), provider_name.to_owned(), p.accent),
                            (t("usage.replies"), format_count(replies_n), model_name.to_owned(), Color32::from_rgb(56, 165, 118)),
                            (
                                t("usage.tokens"),
                                format_count(tot_tok),
                                format!("{} · {}", format_count(in_tok), format_count(out_tok)),
                                Color32::from_rgb(135, 108, 224),
                            ),
                            (t("usage.avgSpeed"), avg_tps, t("response.rate").into(), Color32::from_rgb(220, 148, 60)),
                        ] {
                            let card = ui.allocate_space(vec2(cw, 74.)).1;
                            surface(ui, card, 10, p.raised, p.line);
                            ui.painter().circle_filled(card.left_top() + vec2(12., 18.), 3.0, dot);
                            ui.painter()
                                .with_clip_rect(card.shrink(6.))
                                .text(card.left_top() + vec2(20., 18.), Align2::LEFT_CENTER, label, font(11., false), p.muted);
                            ui.painter()
                                .with_clip_rect(card.shrink(6.))
                                .text(card.left_top() + vec2(10., 40.), Align2::LEFT_CENTER, &val, font(16., true), p.text);
                            ui.painter()
                                .with_clip_rect(card.shrink(6.))
                                .text(card.left_top() + vec2(10., 58.), Align2::LEFT_CENTER, &sub, font(10.5, false), p.muted);
                        }
                    });
                    if has_account {
                        ui.add_space(16.);
                        ui.label(RichText::new(t("usage.accountQuota")).font(font(14., true)).color(p.text));
                        ui.add_space(6.);
                        settings_card(ui, p, |ui| {
                            ui.horizontal(|ui| {
                                ui.strong(t("settings.usageDaily"));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui.add_enabled(!self.quota_busy, Button::new(t("editor.refresh"))).clicked() {
                                        self.refresh_quota();
                                    }
                                    if self.quota_busy {
                                        ui.spinner();
                                    }
                                });
                            });
                            ui.add_space(8.);
                            let saved_flag = self.session["localGateway"].clone();
                            self.session["localGateway"] = json!(false);
                            self.usage(ui);
                            self.session["localGateway"] = saved_flag;
                        });
                    }
                } else {
                    ui.heading(t("settings.usageTitle"));
                    ui.weak(t("settings.usageDesc"));
                    ui.add_space(12.);
                    Frame::new()
                        .fill(p.raised)
                        .corner_radius(12)
                        .stroke(Stroke::new(1f32, p.line))
                        .inner_margin(16)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_wrapped(|ui| {
                                ui.strong(t("settings.usageDaily"));
                                if ui
                                    .add_enabled(!self.quota_busy, Button::new(t("editor.refresh")))
                                    .clicked()
                                {
                                    self.refresh_quota();
                                }
                                if self.quota_busy {
                                    ui.spinner();
                                }
                            });
                            ui.add_space(8.);
                            self.usage(ui);
                        });
                }
            }
            5 => {
                ui.label(RichText::new(t("settings.systemTitle")).font(font(15., true)));
                ui.separator();
                ui.add_space(6.);
                Frame::new()
                    .fill(p.raised)
                    .stroke(Stroke::new(1.0_f32, p.line))
                    .corner_radius(10)
                    .inner_margin(12)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.strong(t("settings.appVersion"));
                            Frame::new()
                                .fill(p.field)
                                .stroke(Stroke::new(1.0_f32, p.border))
                                .corner_radius(6)
                                .inner_margin(egui::Margin::symmetric(7, 2))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                                            .font(font(12., true))
                                            .color(p.text),
                                    );
                                });
                            ui.with_layout(
                                egui::Layout::right_to_left(Align::Center),
                                |ui| {
                                    if ui
                                        .add_enabled(
                                            self.download.is_none(),
                                            Button::new(t("settings.checkUpdates"))
                                                .corner_radius(7),
                                        )
                                        .clicked()
                                    {
                                        job(&self.app, "updates", |_| check_for_updates())
                                    }
                                },
                            );
                        });
                        if !self.notice.is_empty() {
                            ui.add_space(6.);
                            ui.label(
                                RichText::new(&self.notice)
                                    .font(font(12.5, false))
                                    .color(p.muted),
                            );
                        }
                        if let Some(info) = self.update.clone() {
                            ui.add_space(8.);
                            ui.painter().hline(
                                ui.available_rect_before_wrap().x_range(),
                                ui.cursor().top(),
                                Stroke::new(1.0_f32, p.line),
                            );
                            ui.add_space(8.);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("v{}", info.latest_version))
                                        .font(font(13.5, true))
                                        .color(p.accent),
                                );
                                if info.size > 0 {
                                    ui.weak(format!(
                                        "{:.1} MB",
                                        info.size as f64 / (1024.0 * 1024.0)
                                    ));
                                }
                            });
                            if !info.notes.is_empty() {
                                ui.add_space(4.);
                                ui.label(
                                    RichText::new(&info.notes)
                                        .font(font(12.5, false))
                                        .color(p.text),
                                );
                            }
                            ui.add_space(8.);
                            if let Some(n) = self.download {
                                ui.add(
                                    ProgressBar::new(n as f32 / 100.)
                                        .fill(p.accent)
                                        .desired_height(6.)
                                        .text(format!("{n}%")),
                                );
                            } else if ui
                                .add(
                                    Button::new(
                                        RichText::new(format!("↓  v{}", info.latest_version))
                                            .color(Color32::WHITE)
                                            .font(font(12.5, true)),
                                    )
                                    .fill(p.accent)
                                    .corner_radius(7),
                                )
                                .clicked()
                                && !self.editor.dirty()
                                && !self.busy
                            {
                                self.download = Some(0);
                                self.flush();
                                job(&self.app, "download", move |a| install_update(a, info))
                            }
                        }
                    });
                ui.add_space(18.);
                ui.strong(t("settings.startupGroup"));
                if switch(ui, t("settings.autostart"), &mut self.platform.startup, p) {
                    if let Err(e) = platform::startup(Some(self.platform.startup)) {
                        self.error = e;
                        self.platform.startup = !self.platform.startup;
                    }
                }
                ui.weak(t("settings.autostartDesc"));
                ui.add_space(6.);
                let mut shortcut = self.platform.shortcut.clone();
                options(
                    ui,
                    t("settings.quickShortcut"),
                    &mut shortcut,
                    &[
                        ("Ctrl+Alt+Space", "Ctrl+Alt+Space"),
                        ("Ctrl+Shift+Space", "Ctrl+Shift+Space"),
                        ("Alt+Space", "Alt+Space"),
                        ("", t("settings.shortcutOff")),
                    ],
                );
                if shortcut != self.platform.shortcut {
                    if let Err(e) = self.platform.set_shortcut(&self.app, shortcut) {
                        self.error = e
                    }
                }
                ui.weak(t("settings.quickShortcutDesc"));
                ui.add_space(18.);
                ui.strong(t("settings.backgroundGroup"));
                switch(
                    ui,
                    t("settings.backgroundRun"),
                    &mut self.prefs.background_run,
                    p,
                );
                ui.weak(t("settings.backgroundRunDesc"));
                ui.add_space(6.);
                let mut awake = get_keep_awake(self.app.state()).unwrap_or(false);
                if switch(ui, t("settings.keepAwake"), &mut awake, p) {
                    let _ = set_keep_awake(awake, self.app.state());
                }
                ui.weak(t("settings.keepAwakeDesc"));
                ui.add_space(18.);
                if let Ok(info) =
                    get_storage_info(self.app.clone(), self.app.state(), self.app.state())
                {
                    ui.strong(t("settings.storage"));
                    ui.weak(format!(
                        "{} KB · {} {}",
                        info.temp_bytes / 1024,
                        info.projects_count,
                        t("sidebar.projects")
                    ));
                    if ui.button(t("settings.manage")).clicked() {
                        let _ = open_data_folder(self.app.clone());
                    }
                }
            }
            _ => {
                ui.strong("NextLLMs Code");
                ui.label(format!(
                    "v{} · {}",
                    env!("CARGO_PKG_VERSION"),
                    get_app_platform()
                ));
                for (key, url) in [
                    ("imprint", "impressum"),
                    ("privacy", "datenschutz"),
                    ("terms", "agb"),
                    ("support", "settings/support"),
                ] {
                    if ui.button(t(&format!("settings.{key}"))).clicked() {
                        let _ = open_external_url(format!("https://nextllms.de/{url}"));
                    }
                }
            }
        }
    }
}

fn settings_card(ui: &mut Ui, p: Palette, content: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(p.raised)
        .corner_radius(10)
        .inner_margin(12)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            content(ui);
        });
}

fn details_section(ui: &mut Ui, p: Palette, title: &str, rows: &[(String, String)]) {
    if !title.is_empty() {
        ui.label(RichText::new(title).font(font(12.5, true)).color(p.muted));
        ui.add_space(5.);
    }
    Frame::new()
        .fill(p.raised)
        .corner_radius(10)
        .stroke(Stroke::new(1f32, p.line))
        .inner_margin(Margin::symmetric(12, 4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.;
            for (idx, (label, value)) in rows.iter().enumerate() {
                if idx > 0 {
                    let line_rect = ui.allocate_space(vec2(ui.available_width(), 1.)).1;
                    ui.painter()
                        .hline(line_rect.x_range(), line_rect.center().y, Stroke::new(1f32, p.line));
                }
                let row_rect = ui.allocate_space(vec2(ui.available_width(), 27.)).1;
                let left_w = (row_rect.width() * 0.44).min(200.);
                let right_rect = Rect::from_min_max(
                    pos2(row_rect.left() + left_w + 8., row_rect.top()),
                    row_rect.max,
                );
                ui.painter()
                    .with_clip_rect(Rect::from_min_max(
                        row_rect.min,
                        pos2(row_rect.left() + left_w, row_rect.bottom()),
                    ))
                    .text(
                        row_rect.left_center(),
                        Align2::LEFT_CENTER,
                        label,
                        font(12.5, false),
                        p.muted,
                    );
                let galley = ui.painter().layout_no_wrap(
                    value.clone(),
                    FontId::monospace(12.),
                    p.text,
                );
                let overflow = galley.size().x > right_rect.width();
                ui.painter().with_clip_rect(right_rect).text(
                    right_rect.right_center(),
                    Align2::RIGHT_CENTER,
                    value,
                    FontId::monospace(12.),
                    p.text,
                );
                if overflow {
                    ui.interact(
                        right_rect,
                        ui.make_persistent_id(("detail-tip", title, idx)),
                        Sense::hover(),
                    )
                    .on_hover_text(value);
                }
            }
        });
}

fn format_duration(ms: u64) -> String {
    if ms >= 60_000 {
        let mins = ms / 60_000;
        let secs = (ms % 60_000) as f64 / 1000.0;
        format!("{mins}m {secs:.1}s")
    } else if ms >= 1000 {
        format!("{:.2} s", ms as f64 / 1000.0)
    } else {
        format!("{ms} ms")
    }
}

fn format_count(n: u64) -> String {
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

fn format_effort(effort: &str) -> String {
    match effort {
        "low" => "Low".into(),
        "medium" => "Medium".into(),
        "high" => "High".into(),
        "xhigh" => "XHigh".into(),
        "max" => "Max".into(),
        "auto" => "Auto".into(),
        other => other.to_owned(),
    }
}

fn format_timestamp(ms: u64) -> String {
    let secs = ms / 1000;
    let rem_secs = secs % 86_400;
    let h = rem_secs / 3600;
    let m = (rem_secs % 3600) / 60;
    let s = rem_secs % 60;
    format!("{h:02}:{m:02}:{s:02} UTC")
}

fn clean_metrics_json(value: &Value) -> Value {
    match value.as_object() {
        Some(map) => {
            let filtered: serde_json::Map<String, Value> = map
                .iter()
                .filter(|(k, _)| !k.starts_with('_') && k.as_str() != "requestedModel")
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            Value::Object(filtered)
        }
        None => json!({}),
    }
}
