use super::*;
impl Desktop {
    pub fn header(&mut self, ui: &mut Ui, area: Rect, p: Palette, ready: bool) {
        let ctx = ui.ctx().clone();
        let w = area.width();
        let drag = ui.interact(
            r(48., 0., w - 228., 40.),
            "drag".into(),
            Sense::click_and_drag(),
        );
        let maximize = || {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(
                !ctx.input(|i| i.viewport().maximized.unwrap_or(false)),
            ))
        };
        if drag.double_clicked() {
            maximize()
        } else if drag.drag_started() {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag)
        }
        if ready {
            if hit(ui, r(8., 4., 32., 32.), "sidebar", p, false).clicked() {
                self.sidebar = !self.sidebar
            }
            self.assets
                .icon(ui, pos2(24., 20.), "sidebar", 18., p.muted);
            self.assets.icon(ui, pos2(59., 20.), "logo", 20., p.text);
            text(
                ui,
                pos2(76., 20.),
                Align2::LEFT_CENTER,
                "NextLLMs Code",
                13.,
                true,
                p.text,
            );
            if self.sidebar {
                let title = self.title(&self.id);
                ui.painter()
                    .with_clip_rect(r(307., 0., (w - 530.).max(0.), 40.))
                    .text(
                        pos2(307., 20.),
                        Align2::LEFT_CENTER,
                        title,
                        font(13., false),
                        p.muted,
                    );
            }
            if hit(ui, r(w - 178., 4., 32., 32.), "panel", p, self.editor.open).clicked() {
                self.editor.open = !self.editor.open;
                if self.editor.open {
                    self.refresh_files()
                }
            }
            self.assets
                .icon(ui, pos2(w - 162., 20.), "panel", 18., p.text);
        }
        for (i, s) in ["−", "□", "×"].iter().enumerate() {
            let rect = r(w - 138. + 46. * i as f32, 0., 46., 40.);
            let resp = hit(ui, rect, s, p, false);
            if i == 2 && resp.hovered() {
                ui.painter()
                    .rect_filled(rect, 0, Color32::from_rgb(196, 43, 28));
            }
            let at = rect.center();
            let stroke = Stroke::new(1f32, p.text);
            match i {
                0 => {
                    ui.painter().hline(at.x - 5.0..=at.x + 5., at.y, stroke);
                }
                1 => {
                    ui.painter().rect_stroke(
                        Rect::from_center_size(at, Vec2::splat(10.)),
                        0,
                        stroke,
                        StrokeKind::Inside,
                    );
                }
                _ => {
                    for sx in [-4., 4.] {
                        let diff = vec2(sx, 4.);
                        ui.painter().line_segment([at - diff, at + diff], stroke);
                    }
                }
            }
            if resp.clicked() {
                match i {
                    0 => ctx.send_viewport_cmd(ViewportCommand::Minimized(true)),
                    1 => maximize(),
                    _ => ctx.send_viewport_cmd(ViewportCommand::Close),
                }
            }
        }
        if !ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
            use egui::ResizeDirection::*;
            for (dir, edge, cursor) in [
                (
                    West,
                    r(0., 0., 4., area.height()),
                    CursorIcon::ResizeHorizontal,
                ),
                (
                    East,
                    r(w - 4., 0., 4., area.height()),
                    CursorIcon::ResizeHorizontal,
                ),
                (North, r(0., 0., w, 4.), CursorIcon::ResizeVertical),
                (
                    South,
                    r(0., area.height() - 4., w, 4.),
                    CursorIcon::ResizeVertical,
                ),
                (
                    SouthEast,
                    r(w - 12., area.height() - 12., 12., 12.),
                    CursorIcon::ResizeNwSe,
                ),
                (
                    SouthWest,
                    r(0., area.height() - 12., 12., 12.),
                    CursorIcon::ResizeNeSw,
                ),
            ] {
                if ui
                    .interact(edge, Id::new(format!("{dir:?}")), Sense::drag())
                    .on_hover_cursor(cursor)
                    .drag_started()
                {
                    ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
                }
            }
        }
    }
    pub fn title(&self, id: &str) -> String {
        self.prefs
            .titles
            .get(id)
            .cloned()
            .or_else(|| {
                self.chats
                    .iter()
                    .find(|c| c["id"] == id)
                    .map(|c| string(c, "title"))
            })
            .unwrap_or_default()
    }
    fn sidebar(&mut self, ui: &mut Ui, area: Rect, p: Palette) {
        let mut y = 48.;
        for (i, (icon, key)) in [
            ("plus", "sidebar.new"),
            ("search", "sidebar.search"),
            ("spark", "settings.tabSkills"),
        ]
        .iter()
        .enumerate()
        {
            let res = self
                .assets
                .row(ui, r(10., y, 270., 32.), icon, self.t(key), p, i == 0);
            if res.clicked() {
                match i {
                    0 => self.new_chat_in_last_project(),
                    1 => self.open_dialog(Dialog::Search),
                    _ => self.settings(3),
                }
            }
            y += 32.;
        }
        let footer_height = if self.update.is_some() { 118. } else { 82. };
        region(
            ui,
            r(10., y + 18., 270., area.bottom() - y - footer_height),
            "sidebar-entries",
            |ui| {
                ScrollArea::vertical()
                    .scroll_bar_visibility(scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.;
                        let mut groups = self
                            .projects
                            .iter()
                            .map(|p| (p.id.clone(), p.name.clone()))
                            .collect::<Vec<_>>();
                        groups.push((String::new(), self.t("sidebar.recent").into()));
                        let mut by_project = groups
                            .iter()
                            .map(|(key, _)| (key.clone(), vec![]))
                            .collect::<HashMap<String, Vec<(String, String)>>>();
                        let filter = self.filter.to_lowercase();
                        for chat in &self.chats {
                            let id = string(chat, "id");
                            let title = self
                                .prefs
                                .titles
                                .get(&id)
                                .cloned()
                                .unwrap_or_else(|| string(chat, "title"));
                            if !filter.is_empty() && !title.to_lowercase().contains(&filter) {
                                continue;
                            }
                            let assigned = self
                                .prefs
                                .projects
                                .get(&id)
                                .filter(|key| by_project.contains_key(*key))
                                .cloned()
                                .unwrap_or_default();
                            by_project.entry(assigned).or_default().push((id, title));
                        }
                        for (project, name) in groups {
                            let ids = by_project.remove(&project).unwrap_or_default();
                            if ids.is_empty() && (project.is_empty() || !self.filter.is_empty()) {
                                continue;
                            }
                            let (rect, res) =
                                ui.allocate_exact_size(vec2(270., 32.), Sense::click());
                            text(
                                ui,
                                rect.left_center() + vec2(9., 0.),
                                Align2::LEFT_CENTER,
                                &name,
                                12.,
                                true,
                                p.muted,
                            );
                            if !project.is_empty() {
                                if res.clicked() {
                                    self.navigate(String::new(), project.clone());
                                    if self.project == project {
                                        self.prefs.last = project.clone();
                                    }
                                }
                                Popup::context_menu(&res)
                                    .frame(menu_frame(p))
                                    .width(196.)
                                    .show(|ui| {
                                        let assets = &self.assets;
                                        let row = |ui: &mut Ui, icon: &str, label: &str, danger: bool| {
                                            let (rect, r) = ui.allocate_exact_size(
                                                vec2(ui.available_width(), 30.),
                                                Sense::click(),
                                            );
                                            let r = r.on_hover_cursor(CursorIcon::PointingHand);
                                            let fg = if danger {
                                                Color32::from_rgb(240, 100, 100)
                                            } else {
                                                p.text
                                            };
                                            if r.hovered() {
                                                let fill = if danger {
                                                    Color32::from_rgba_unmultiplied(230, 75, 75, 36)
                                                } else {
                                                    p.hover
                                                };
                                                ui.painter().rect_filled(rect, 7, fill);
                                            }
                                            assets.icon(
                                                ui,
                                                rect.left_center() + vec2(14., 0.),
                                                icon,
                                                14.,
                                                if danger { fg } else { p.muted },
                                            );
                                            text(
                                                ui,
                                                rect.left_center() + vec2(32., 0.),
                                                Align2::LEFT_CENTER,
                                                label,
                                                13.,
                                                false,
                                                fg,
                                            );
                                            r.clicked()
                                        };
                                        let edit_clicked = row(ui, "edit", self.t("project.editTitle"), false);
                                        ui.add_space(3.);
                                        let (sep, _) = ui.allocate_exact_size(
                                            vec2(ui.available_width(), 1.),
                                            Sense::hover(),
                                        );
                                        ui.painter().hline(
                                            sep.x_range().shrink(4.),
                                            sep.center().y,
                                            Stroke::new(1.0_f32, p.line),
                                        );
                                        ui.add_space(3.);
                                        let del_clicked = row(ui, "trash", self.t("sidebar.deleteChat"), true);
                                        if edit_clicked {
                                            self.project_dialog(&project);
                                            ui.close();
                                        } else if del_clicked {
                                            self.editing_project = project.clone();
                                            self.dialog = Dialog::DeleteProject;
                                            ui.close();
                                        }
                                    });
                            }
                            for (id, name) in ids {
                                let (rect, res) =
                                    ui.allocate_exact_size(vec2(270., 32.), Sense::click());
                                if id == self.id || res.hovered() {
                                    ui.painter().rect_filled(
                                        rect,
                                        7,
                                        if id == self.id { p.selected } else { p.hover },
                                    );
                                }
                                if !ui.is_rect_visible(rect) {
                                    continue;
                                }
                                ui.painter()
                                    .with_clip_rect(ui.clip_rect().intersect(rect.shrink(5.)))
                                    .text(
                                        rect.left_center() + vec2(10., 0.),
                                        Align2::LEFT_CENTER,
                                        &name,
                                        font(13., false),
                                        p.text,
                                    );
                                if res.clicked() {
                                    self.navigate(id.clone(), project.clone());
                                }
                                Popup::context_menu(&res)
                                    .frame(menu_frame(p))
                                    .width(196.)
                                    .show(|ui| {
                                        let enabled = !self.busy;
                                        let row = |ui: &mut Ui, icon: &str, label: &str, danger: bool| {
                                            let sense = if enabled {
                                                Sense::click()
                                            } else {
                                                Sense::hover()
                                            };
                                            let (rect, r) = ui.allocate_exact_size(
                                                vec2(ui.available_width(), 30.),
                                                sense,
                                            );
                                            let r = if enabled {
                                                r.on_hover_cursor(CursorIcon::PointingHand)
                                            } else {
                                                r
                                            };
                                            let fg = if !enabled {
                                                p.muted
                                            } else if danger {
                                                Color32::from_rgb(240, 100, 100)
                                            } else {
                                                p.text
                                            };
                                            if enabled && r.hovered() {
                                                let fill = if danger {
                                                    Color32::from_rgba_unmultiplied(230, 75, 75, 36)
                                                } else {
                                                    p.hover
                                                };
                                                ui.painter().rect_filled(rect, 7, fill);
                                            }
                                            self.assets.icon(
                                                ui,
                                                rect.left_center() + vec2(14., 0.),
                                                icon,
                                                14.,
                                                if danger && enabled { fg } else { p.muted },
                                            );
                                            text(
                                                ui,
                                                rect.left_center() + vec2(32., 0.),
                                                Align2::LEFT_CENTER,
                                                label,
                                                13.,
                                                false,
                                                fg,
                                            );
                                            enabled && r.clicked()
                                        };
                                        if row(ui, "edit", self.t("sidebar.renameChat"), false) {
                                            self.selection = json!(id);
                                            self.field = name;
                                            self.dialog = Dialog::Rename;
                                            ui.close();
                                        }
                                        if row(ui, "copy", self.t("sidebar.duplicateChat"), false) {
                                            let (id, project) = (id.clone(), project.clone());
                                            job(&self.app, "duplicate", move |a| async move {
                                                let mut result =
                                                    duplicate_chat(a.clone(), a.state(), id)
                                                        .await?;
                                                result["project"] = json!(project);
                                                Ok(result)
                                            });
                                            ui.close();
                                        }
                                        ui.add_space(3.);
                                        let (sep, _) = ui.allocate_exact_size(
                                            vec2(ui.available_width(), 1.),
                                            Sense::hover(),
                                        );
                                        ui.painter().hline(
                                            sep.x_range().shrink(4.),
                                            sep.center().y,
                                            Stroke::new(1.0_f32, p.line),
                                        );
                                        ui.add_space(3.);
                                        if row(ui, "trash", self.t("sidebar.deleteChat"), true) {
                                            self.selection = json!(id);
                                            self.dialog = Dialog::Delete;
                                            ui.close();
                                        }
                                    });
                            }
                            ui.add_space(16.);
                        }
                    });
            },
        );
        let y = area.bottom() - 30.;
        let has_account = self.session["accountUser"].is_object();
        let is_gateway = self.session["localGateway"] == true;
        let display_user = if has_account {
            &self.session["accountUser"]
        } else {
            &self.session["user"]
        };
        let name = if is_gateway && !has_account {
            let provider = self.gateway_stats["provider"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or(self.t("account.gatewayOnly"));
            provider.to_owned()
        } else {
            string(display_user, "displayName")
        };
        let initials = name
            .split_whitespace()
            .filter_map(|s| s.chars().next())
            .take(2)
            .collect::<String>()
            .to_uppercase();
        if hit(ui, r(10., y - 20., 182., 40.), "account", p, false).clicked() {
            self.settings(0)
        }
        if is_gateway && !has_account {
            ui.painter().circle_filled(pos2(31., y), 17., p.selected);
            self.assets.icon(ui, pos2(31., y), "gateway", 17., p.text);
        } else {
            self.account_avatar(ui, pos2(31., y), 17., p, &initials);
        }
        let name_y = if is_gateway && has_account { y - 7. } else { y };
        ui.painter()
            .with_clip_rect(r(58., y - 16., 136., 32.))
            .text(
                pos2(59., name_y),
                Align2::LEFT_CENTER,
                &name,
                font(13.5, true),
                p.text,
            );
        if is_gateway && has_account {
            ui.painter()
                .with_clip_rect(r(58., y + 1., 136., 16.))
                .text(
                    pos2(59., y + 8.),
                    Align2::LEFT_CENTER,
                    self.gateway_stats["provider"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .unwrap_or("Gateway"),
                    font(10.5, false),
                    p.muted,
                );
        }
        for (i, icon) in ["usage", "settings"].iter().enumerate() {
            let rect = r(197. + 46. * i as f32, y - 17., 34., 34.);
            let res = hit(ui, rect, icon, p, false);
            self.assets.icon(ui, rect.center(), icon, 21., p.text);
            if i == 0 {
                if res.clicked() {
                    if is_gateway {
                        self.refresh_gateway_stats();
                    }
                    self.refresh_quota()
                }
                Popup::menu(&res)
                    .frame(menu_frame(p).inner_margin(12))
                    .width(236.)
                    .show(|ui| {
                        ui.weak(self.t(if is_gateway {
                            "usage.gatewaySource"
                        } else {
                            "usage.source"
                        }));
                        ui.separator();
                        self.usage(ui);
                        ui.add_space(6.);
                        if ui
                            .add(
                                Button::new(RichText::new(self.t("usage.manage")).font(font(12., false)))
                                    .fill(p.field)
                                    .stroke(Stroke::new(1f32, p.border))
                                    .corner_radius(7)
                                    .min_size(vec2(ui.available_width(), 28.)),
                            )
                            .clicked()
                        {
                            self.settings(4);
                            ui.close()
                        }
                    });
            } else if res.clicked() {
                self.settings(0)
            }
        }
        if let Some(update) = &self.update {
            let rect = r(10., y - 61., 270., 34.);
            let center_y = rect.center().y;
            let label = self.t("sidebar.updateAvailable");
            let response = ui
                .interact(rect, ui.make_persistent_id("sidebar-update"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
            let emphasized = response.hovered() || response.has_focus();
            let fill = lerp_color(p.rail, p.accent, if emphasized { 0.21 } else { 0.10 });
            let border = lerp_color(p.line, p.accent, if emphasized { 0.70 } else { 0.35 });
            surface(ui, rect, 8, fill, border);
            self.assets.icon(ui, pos2(rect.left() + 16., center_y), "refresh", 14., p.text);
            text(ui, pos2(rect.left() + 30., center_y), Align2::LEFT_CENTER, label, 12., true, p.text);
            text(ui, pos2(rect.right() - 29., center_y), Align2::RIGHT_CENTER, &format!("v{}", update.latest_version), 11., false, p.muted);
            self.assets.icon(ui, pos2(rect.right() - 15., center_y), "chevron", 12., p.muted);
            if response.clicked() {
                self.settings(5)
            }
        }
    }
    pub fn workspace(&mut self, ui: &mut Ui, mut area: Rect, p: Palette) {
        if self.sidebar && (!self.editor.open || area.width() >= 1050.) {
            self.sidebar(ui, area, p);
            area.min.x += 290.;
        }
        if self.editor.open {
            let width = (ui.ctx().content_rect().width() * 0.42).min(520.);
            let panel = Rect::from_min_max(pos2(area.right() - width, area.top()), area.max);
            self.editor(ui, panel, p);
            area.max.x -= width;
        }
        let empty = self.id.is_empty() && !self.busy;
        let width = (area.width() - if self.editor.open { 36. } else { 32. }).min(if empty {
            660.
        } else {
            768.
        });
        let input = ui
            .painter()
            .layout(self.draft.clone(), font(14., false), p.text, width - 32.);
        let height = (input.size().y + 6.).clamp(if empty { 38. } else { 24. }, 209.)
            + 60.
            + if self.attachments.is_empty() {
                0.
            } else {
                100.
            };
        let y = if empty {
            (area.center().y - height * 0.5 + 10.
                - (ui.ctx().content_rect().height() * 0.035).min(30.))
            .min(area.bottom() - height - 44.)
        } else {
            area.bottom() - height - 42.
        };
        let composer = r(area.center().x - width * 0.5, y, width, height);
        if self.prefs.snow_theme {
            self.snow.draw(ui, area, composer, !p.dark);
        }
        if empty {
            let label = self.t("chat.emptyTitle");
            let ideal = (ui.ctx().content_rect().width() * 0.022).clamp(22., 33.);
            let measure = ui
                .painter()
                .layout_no_wrap(label.into(), font(ideal, true), p.text)
                .size()
                .x;
            let size = ideal * ((width - 32.) / measure).min(1.);
            self.assets
                .icon(ui, pos2(area.center().x, y - 82.), "logo", 48., p.text);
            text(
                ui,
                pos2(area.center().x, y - 34.),
                Align2::CENTER_CENTER,
                label,
                size,
                true,
                p.text,
            );
        } else {
            let messages = r(
                composer.left(),
                area.top(),
                width,
                (y - area.top() - 8.).max(20.),
            );
            self.conversation(ui, messages, p);
        }
        self.composer(ui, composer, p);
    }
    pub fn refresh_files(&mut self) {
        if self.project.is_empty() {
            return;
        }
        let a = &self.app;
        let id = self.project.clone();
        job(a, "files", move |a| async move {
            tokio::task::spawn_blocking(move || {
                let files = list_agent_files(a.state(), a.state(), a.state(), id.clone())?;
                let mut scripts = vec![];
                if files.iter().any(|f| f == "package.json") {
                    if let Some(pkg) = read_editor_file(
                        a.state(),
                        a.state(),
                        a.state(),
                        id.clone(),
                        "package.json".into(),
                    )
                    .ok()
                    .and_then(|v| serde_json::from_str::<Value>(&v.content).ok())
                    {
                        for name in ["dev", "start", "test", "check", "lint", "build"] {
                            if pkg["scripts"][name].is_string() {
                                scripts.push(name)
                            }
                        }
                    }
                }
                Ok(json!({"project":id,"files":files,"scripts":scripts}))
            })
            .await
            .map_err(|e| e.to_string())?
        });
        let id = self.project.clone();
        job(a, "git", move |a| async move {
            let entries = get_git_status(a.state(), a.state(), a.state(), id.clone())
                .await
                .map(|status| status.entries)
                .unwrap_or_default();
            let branches =
                git_branches(a.state(), a.state(), a.state(), id.clone()).unwrap_or_default();
            Ok(json!({"project":id,"entries":entries,"branches":branches}))
        });
    }
    fn open_document(&mut self, path: String) {
        if self.editor.dirty() {
            self.error = self.t("editor.saveFirst").into();
            return;
        }
        let a = &self.app;
        match read_editor_file(a.state(), a.state(), a.state(), self.project.clone(), path) {
            Ok(f) => {
                if !self.editor.tabs.contains(&f.path) {
                    self.editor.tabs.push(f.path.clone());
                }
                self.editor.original = f.content.clone();
                self.editor.file = Some(f);
                self.editor.diff = None;
                self.editor.preview = false;
                self.editor.find_open = false;
            }
            Err(e) => self.error = e,
        }
    }
    fn tasks(&mut self, ui: &mut Ui) {
        let a = &self.app;
        if self.editor.task_id.is_empty() {
            let has = |file: &str| self.editor.files.iter().any(|f| f == file);
            let mut tasks = Vec::new();
            if has("package.json") {
                let tool = if has("pnpm-lock.yaml") {
                    "pnpm"
                } else if has("yarn.lock") {
                    "yarn"
                } else {
                    "npm"
                };
                for name in &self.editor.scripts {
                    tasks.push((tool, vec!["run".to_string(), name.to_string()]));
                }
            }
            if has("Cargo.toml") {
                for name in ["run", "test", "check", "build"] {
                    tasks.push(("cargo", vec![name.to_string()]));
                }
            }
            let preview = has("index.html");
            if tasks.is_empty() && !preview {
                ui.weak(self.t("editor.noTasks"));
            }
            ui.add_enabled_ui(
                !self.busy && !self.editor.dirty() && self.download.is_none(),
                |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if preview && ui.button("index.html").clicked() {
                            self.open_document("index.html".into());
                            self.editor.preview = true;
                            self.editor.tasks = false;
                        }
                        for (tool, args) in tasks {
                            let label = format!("{tool} {}", args.join(" "));
                            if ui.button(&label).clicked() {
                                let id = auth::random_token();
                                self.editor.task_id = id.clone();
                                let sender = self.platform.sender.clone();
                                let project = self.project.clone();
                                self.editor.output.clear();
                                self.busy = true;
                                job(&self.app, "task", move |a| async move {
                                    run_agent_command(
                                        a.clone(),
                                        a.state(),
                                        a.state(),
                                        a.state(),
                                        a.state(),
                                        project,
                                        id,
                                        tool.into(),
                                        args,
                                        label,
                                        sender,
                                    )
                                    .await
                                });
                            }
                        }
                    });
                },
            );
        } else if ui.button(self.t("editor.stopTask")).clicked() {
            let _ = cancel_agent_command(a.state(), self.editor.task_id.clone());
        }
        if !self.editor.output.is_empty() {
            ScrollArea::both()
                .id_salt("task-output")
                .max_height(105.)
                .show(ui, |ui| {
                    ui.monospace(&self.editor.output);
                });
        }
    }
    fn editor(&mut self, ui: &mut Ui, area: Rect, p: Palette) {
        ui.painter().rect_filled(area, 0, p.canvas);
        ui.painter()
            .vline(area.left(), area.y_range(), Stroke::new(1f32, p.line));
        let box_area = Rect::from_min_max(area.min + vec2(16., 12.), area.max - vec2(15., 12.));
        region(ui, box_area, "editor", |ui| {
            let head = ui.allocate_space(vec2(box_area.width(), 26.)).1;
            text(
                ui,
                head.left_center() + vec2(0., 3.),
                Align2::LEFT_CENTER,
                self.t("editor.project"),
                13.,
                true,
                p.text,
            );
            let close = hit(
                ui,
                r(head.right() - 32., head.top(), 32., 32.),
                "close-editor",
                p,
                false,
            );
            self.assets
                .icon(ui, close.rect.center(), "close", 18., p.text);
            if close.clicked() {
                self.editor.open = false
            }
            let row = ui.allocate_space(vec2(box_area.width(), 50.)).1;
            surface(ui, row, 10, p.rail, p.line);
            let name = self
                .projects
                .iter()
                .find(|f| f.id == self.project)
                .map(|p| p.name.as_str())
                .unwrap_or(self.t("editor.noProject"));
            self.assets.icon(
                ui,
                row.left_center() + vec2(20., 0.),
                "folder",
                17.,
                p.muted,
            );
            ui.painter()
                .with_clip_rect(r(row.left() + 38., row.top(), row.width() - 194., 50.))
                .text(
                    row.left_center() + vec2(38., 0.),
                    Align2::LEFT_CENTER,
                    name,
                    font(13., false),
                    p.text,
                );
            for (i, key) in ["editor.codeSearch", "editor.run"].iter().enumerate() {
                let rect = if i == 0 {
                    r(row.right() - 157., row.top() + 11., 82., 28.)
                } else {
                    r(row.right() - 66., row.top() + 11., 55., 28.)
                };
                let active = !self.project.is_empty();
                surface(ui, rect, 7, if i == 0 { p.raised } else { p.field }, p.line);
                if active && hit(ui, rect, key, p, false).clicked() {
                    if i == 0 {
                        self.editor.search = !self.editor.search
                    } else {
                        self.editor.tasks = !self.editor.tasks
                    }
                }
                let color = if active { p.text } else { Color32::GRAY };
                if i == 1 {
                    let c = rect.left_center() + vec2(11., 0.);
                    ui.painter().add(Shape::convex_polygon(
                        vec![c - vec2(0., 4.), c + vec2(6., 0.), c + vec2(0., 4.)],
                        color,
                        Stroke::NONE,
                    ));
                }
                text(
                    ui,
                    rect.center() + vec2(5. * i as f32, 0.),
                    Align2::CENTER_CENTER,
                    self.t(key),
                    11.,
                    false,
                    color,
                );
            }
            if self.editor.tasks {
                self.tasks(ui)
            }
            let a = self.app.clone();
            let mut open = None;
            if self.editor.search {
                ui.horizontal(|ui| {
                    let query = ui.add(
                        TextEdit::singleline(&mut self.editor.query)
                            .desired_width(ui.available_width() - 96.),
                    );
                    if ui.button(self.t("editor.search")).clicked()
                        || query.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
                    {
                        match search_project_files(
                            a.state(),
                            a.state(),
                            a.state(),
                            self.project.clone(),
                            self.editor.query.clone(),
                        ) {
                            Ok(v) => self.editor.results = v,
                            Err(e) => self.error = e,
                        }
                    }
                });
                ScrollArea::vertical()
                    .max_height(100.)
                    .id_salt("found")
                    .show(ui, |ui| {
                        for m in &self.editor.results {
                            if ui
                                .link(format!("{}:{}  {}", m.path, m.line, m.preview))
                                .clicked()
                            {
                                open = Some(m.path.clone())
                            }
                        }
                    });
            }
            let title = ui.allocate_space(vec2(box_area.width(), 32.)).1;
            text(
                ui,
                title.left_center(),
                Align2::LEFT_CENTER,
                self.t("editor.files"),
                12.,
                true,
                p.muted,
            );
            if !self.project.is_empty() {
                let refresh = hit(
                    ui,
                    r(title.right() - 29., title.top(), 28., 28.),
                    "refresh-files",
                    p,
                    false,
                );
                text(
                    ui,
                    refresh.rect.center(),
                    Align2::CENTER_CENTER,
                    "↻",
                    15.,
                    false,
                    p.muted,
                );
                if refresh.clicked() {
                    self.refresh_files()
                }
                ui.put(
                    r(title.right() - 185., title.top() + 4., 150., 24.),
                    TextEdit::singleline(&mut self.editor.filter)
                        .hint_text(translate(&self.prefs.language, "editor.search")),
                );
            }
            ui.painter()
                .hline(title.x_range(), title.bottom(), Stroke::new(1f32, p.line));
            if self.editor.files.is_empty() {
                ui.add_space(29.);
            } else {
                let fav = self
                    .prefs
                    .favorites
                    .entry(self.project.clone())
                    .or_default();
                let filter = self.editor.filter.to_lowercase();
                ScrollArea::vertical()
                    .id_salt("files")
                    .max_height(122.)
                    .show(ui, |ui| {
                        let mut toggle = None;
                        for path in fav
                            .iter()
                            .filter(|v| self.editor.files.contains(v))
                            .chain(self.editor.files.iter().filter(|v| !fav.contains(v)))
                        {
                            if !path.to_lowercase().contains(&filter) {
                                continue;
                            }
                            ui.horizontal(|ui| {
                                if ui
                                    .small_button(if fav.contains(path) { "★" } else { "☆" })
                                    .clicked()
                                {
                                    toggle = Some(path.clone());
                                }
                                if ui
                                    .selectable_label(
                                        self.editor.file.as_ref().is_some_and(|f| &f.path == path),
                                        path,
                                    )
                                    .clicked()
                                {
                                    open = Some(path.clone())
                                }
                            });
                        }
                        if let Some(path) = toggle {
                            if fav.contains(&path) {
                                fav.retain(|v| v != &path)
                            } else if fav.len() < 100 {
                                fav.push(path)
                            }
                        }
                    });
            }
            let actions = ui.allocate_space(vec2(box_area.width(), 41.)).1;
            ui.painter()
                .hline(actions.x_range(), actions.top(), Stroke::new(1f32, p.line));
            ui.painter().hline(
                actions.x_range(),
                actions.bottom(),
                Stroke::new(1f32, p.line),
            );
            if hit(ui, actions, "show-actions", p, false).clicked() {
                self.editor.actions = !self.editor.actions;
            }
            let at = actions.left_center() + vec2(8., 3.);
            let (dx, dy) = if self.editor.actions {
                (vec2(0., 3.), vec2(4., 0.))
            } else {
                (vec2(3., 0.), vec2(0., 4.))
            };
            ui.painter().add(Shape::convex_polygon(
                vec![at - dx - dy, at + dx, at - dx + dy],
                p.muted,
                Stroke::NONE,
            ));
            text(
                ui,
                at + vec2(9., 0.),
                Align2::LEFT_CENTER,
                self.t("editor.actions"),
                12.,
                false,
                p.muted,
            );
            if self.editor.actions && !self.project.is_empty() {
                if ui.button("Build / Test").clicked() {
                    self.editor.tasks = !self.editor.tasks;
                }
                let label = self.t("editor.includeRules");
                ui.checkbox(
                    self.prefs
                        .include_project_instructions
                        .entry(self.project.clone())
                        .or_default(),
                    format!("AGENTS.md · {label}"),
                );
                ui.weak(self.t("editor.privacyNote"));
                ui.collapsing("Git", |ui| {
                    for entry in self.editor.git.iter().take(6) {
                        ui.horizontal_wrapped(|ui| {
                            let staged = !entry.status.starts_with([' ', '?']);
                            if ui.button(if staged { "−" } else { "+" }).clicked() {
                                let id = self.project.clone();
                                let paths = vec![entry.path.clone()];
                                job(&a, "git-modified", move |a| async move {
                                    git_stage_files(
                                        a.state(),
                                        a.state(),
                                        a.state(),
                                        id,
                                        paths,
                                        !staged,
                                    )
                                });
                            }
                            if ui
                                .button(format!("{}  {}", entry.status, entry.path))
                                .clicked()
                            {
                                match get_git_file_diff(
                                    a.state(),
                                    a.state(),
                                    a.state(),
                                    self.project.clone(),
                                    entry.path.clone(),
                                ) {
                                    Ok(v) => self.editor.diff = Some(v),
                                    Err(e) => self.error = e,
                                }
                            }
                        });
                    }
                    ui.add_enabled_ui(!self.busy && !self.editor.dirty(), |ui| {
                        ComboBox::from_id_salt("branches")
                            .selected_text("Git Branch")
                            .show_ui(ui, |ui| {
                                for branch in &self.editor.branches {
                                    if ui.button(branch).clicked() {
                                        let id = self.project.clone();
                                        let name = branch.clone();
                                        job(&a, "git-modified", move |a| async move {
                                            git_switch_branch(
                                                a.state(),
                                                a.state(),
                                                a.state(),
                                                id,
                                                name,
                                            )
                                        });
                                        self.editor.file = None;
                                        ui.close();
                                    }
                                }
                            });
                        ui.horizontal(|ui| {
                            ui.text_edit_singleline(&mut self.editor.branch);
                            if ui.button("Branch +").clicked() {
                                let id = self.project.clone();
                                let name = self.editor.branch.clone();
                                job(&a, "git-modified", move |a| async move {
                                    git_create_branch(a.state(), a.state(), a.state(), id, name)
                                });
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.text_edit_singleline(&mut self.editor.commit);
                            if ui.button("Commit").clicked() {
                                let id = self.project.clone();
                                let msg = self.editor.commit.clone();
                                job(&a, "git-modified", move |a| async move {
                                    git_commit_staged(a.state(), a.state(), a.state(), id, msg)
                                });
                            }
                        });
                    });
                });
            }
            if let Some(path) = open {
                self.open_document(path);
            }
            if self.editor.diff.is_some() {
                if ui.button(self.t("editor.backToEditor")).clicked() {
                    self.editor.diff = None;
                    return;
                }
                let diff = self.editor.diff.as_ref().unwrap();
                ScrollArea::both().show(ui, |ui| {
                    ui.colored_label(Color32::LIGHT_RED, &diff.before);
                    ui.colored_label(Color32::LIGHT_GREEN, &diff.after);
                });
                return;
            }
            let preview = self.t(if self.editor.preview {
                "editor.backToCode"
            } else {
                "editor.preview"
            });
            let save = self.t("editor.save");
            let attach = self.t("editor.attach");
            if !self.editor.tabs.is_empty() {
                let mut selected = None;
                let mut close = None;
                ScrollArea::horizontal().id_salt("tabs").show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for path in &self.editor.tabs {
                            let active = self.editor.file.as_ref().is_some_and(|f| &f.path == path);
                            if ui
                                .selectable_label(active, path.rsplit('/').next().unwrap_or(path))
                                .on_hover_text(path)
                                .clicked()
                                && !active
                            {
                                selected = Some(path.clone());
                            }
                            if ui.small_button("×").clicked() && (!active || !self.editor.dirty())
                            {
                                close = Some(path.clone());
                            }
                        }
                    });
                });
                if let Some(path) = close {
                    self.editor.tabs.retain(|v| v != &path);
                    if self.editor.file.as_ref().is_some_and(|f| f.path == path) {
                        self.editor.file = None;
                        selected = self.editor.tabs.last().cloned();
                    }
                }
                if let Some(path) = selected {
                    self.open_document(path);
                }
            }
            let find = self.t("editor.findInFile");
            let diff = self.t("editor.diff");
            if let Some(f) = &mut self.editor.file {
                ui.horizontal_wrapped(|ui| {
                    ui.strong(&f.path);
                    if ui.button(find).clicked()
                        || ui.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::F))
                    {
                        self.editor.find_open = !self.editor.find_open;
                    }
                    if ui.button(diff).clicked() {
                        self.editor.diff = Some(GitFileDiff {
                            before: self.editor.original.clone(),
                            after: f.content.clone(),
                        });
                    }
                    if ui.button(preview).clicked() {
                        self.editor.preview = !self.editor.preview;
                    }
                    if ui.button(save).clicked()
                        || ui.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::S))
                    {
                        match save_editor_file(
                            a.state(),
                            a.state(),
                            a.state(),
                            self.project.clone(),
                            f.path.clone(),
                            f.sha256.clone(),
                            f.content.clone(),
                        ) {
                            Ok(h) => {
                                f.sha256 = h;
                                self.editor.original = f.content.clone()
                            }
                            Err(e) => self.error = e,
                        }
                    }
                    if ui.button(attach).clicked() {
                        self.draft
                            .push_str(&format!("\n{}:\n{}\n", f.path, f.content));
                    }
                });
                if self.editor.find_open {
                    ui.horizontal(|ui| {
                        ui.add(
                            TextEdit::singleline(&mut self.editor.find)
                                .desired_width(160.)
                                .hint_text(find),
                        );
                        if !self.editor.find.is_empty() {
                            ui.label(f.content.matches(&self.editor.find).count().to_string());
                        }
                    });
                }
                ScrollArea::both()
                    .id_salt(("source", &f.path))
                    .show(ui, |ui| {
                        if self.editor.preview {
                            ui.set_max_width(area.width() - 32.);
                            if f.path.ends_with(".md") {
                                super::conversation::markdown(ui, &f.content, p, 14.);
                            } else if f.path.ends_with(".html") || f.path.ends_with(".htm") {
                                // Native static preview. No scripts, external resources or navigation.
                                let width = area.width() - 32.;
                                let id = Id::new((&f.path, &f.content, width.to_bits(), p.dark));
                                if self.editor.html.as_ref().is_none_or(|(key, _)| *key != id) {
                                    let job = html_preview(&f.content, width, p);
                                    self.editor.html =
                                        Some((id, ui.fonts_mut(|f| f.layout_job(job))));
                                }
                                if let Some((_, galley)) = &self.editor.html {
                                    ui.add(Label::new(galley.clone()).selectable(true));
                                }
                            } else {
                                ui.code(&f.content);
                            }
                            return;
                        }
                        let theme = egui_extras::syntax_highlighting::CodeTheme::from_memory(
                            ui.ctx(),
                            ui.style(),
                        );
                        let ext = f.path.rsplit('.').next().unwrap_or("");
                        let mut layout = |ui: &Ui, buf: &dyn TextBuffer, _: f32| {
                            let mut job = egui_extras::syntax_highlighting::highlight(
                                ui.ctx(),
                                ui.style(),
                                &theme,
                                buf.as_str(),
                                ext,
                            );
                            if self.editor.find_open && !self.editor.find.is_empty() {
                                let mut matches =
                                    buf.as_str().match_indices(&self.editor.find).peekable();
                                for section in &mut job.sections {
                                    while matches.peek().is_some_and(|(start, s)| {
                                        start + s.len() <= section.byte_range.start
                                    }) {
                                        matches.next();
                                    }
                                    if matches
                                        .peek()
                                        .is_some_and(|(start, _)| *start < section.byte_range.end)
                                    {
                                        section.format.background = Color32::from_rgb(125, 94, 34);
                                    }
                                }
                            }
                            ui.fonts_mut(|f| f.layout_job(job))
                        };
                        ui.horizontal_top(|ui| {
                            let numbers = (1..=f.content.lines().count().max(1))
                                .map(|n| n.to_string())
                                .collect::<Vec<_>>()
                                .join("\n");
                            ui.add(
                                Label::new(RichText::new(numbers).monospace().color(p.muted))
                                    .selectable(false),
                            );
                            ui.add(
                                TextEdit::multiline(&mut f.content)
                                    .id_salt(&f.path)
                                    .code_editor()
                                    .desired_width(f32::INFINITY)
                                    .layouter(&mut layout),
                            );
                        });
                    });
            } else {
                let at = ui.available_rect_before_wrap().center() - vec2(0., 2.);
                self.assets
                    .icon(ui, at - vec2(0., 26.), "file", 16., p.muted);
                text(
                    ui,
                    at,
                    Align2::CENTER_CENTER,
                    self.t("editor.emptyTitle"),
                    12.,
                    true,
                    p.text,
                );
                text(
                    ui,
                    at + vec2(0., 23.),
                    Align2::CENTER_CENTER,
                    self.t("editor.emptyHint"),
                    12.,
                    false,
                    p.muted,
                );
            }
        });
    }
}

// Parse a static document into native text spans. No JavaScript, form
// interactions, external resource loading, or browser process.
fn html_preview(source: &str, width: f32, p: Palette) -> egui::text::LayoutJob {
    use html2text::render::RichAnnotation as Tag;
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = width;
    for line in
        html2text::from_read_rich(source.as_bytes(), (width / 7.) as usize).unwrap_or_default()
    {
        for span in line.tagged_strings() {
            let mut style = TextFormat {
                font_id: font(14., false),
                color: p.text,
                line_height: Some(21.),
                ..Default::default()
            };
            for tag in &span.tag {
                match tag {
                    Tag::Strong => style.font_id = font(14., true),
                    Tag::Emphasis => style.italics = true,
                    Tag::Code | Tag::Preformat(_) => {
                        style.font_id = FontId::monospace(13.);
                        style.background = p.raised;
                    }
                    Tag::Link(_) => {
                        style.color = Color32::from_rgb(63, 143, 224);
                        style.underline = Stroke::new(1f32, style.color);
                    }
                    Tag::Strikeout => style.strikethrough = Stroke::new(1f32, p.muted),
                    Tag::Colour(c) => style.color = Color32::from_rgb(c.r, c.g, c.b),
                    Tag::BgColour(c) => style.background = Color32::from_rgb(c.r, c.g, c.b),
                    _ => {}
                }
            }
            job.append(&span.s, 0., style);
        }
        job.append("\n", 0., TextFormat::default());
    }
    job
}
#[test]
fn preview_keeps_formatted_text_only() {
    let result=html_preview("<strong>Demo</strong><script>doSomething()</script><a href='https://invalid.local'>Example</a>",460.,Palette::new(true));
    assert!(result.text.contains("Demo") && result.text.contains("Example"));
    assert!(!result.text.contains("doSomething") && !result.text.contains("invalid.local"));
}
