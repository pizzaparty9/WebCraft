//! Window chrome: title bar, menu bar, document tabs, tool rail and status bar.
//!
//! The window is undecorated, so these rows also provide dragging, minimise,
//! maximise and close.

use eframe::egui::{
    self, Align2, Color32, Context, FontId, Id, Margin, Pos2, Rect, RichText, Sense, Stroke,
    StrokeKind, Ui, Vec2, ViewportCommand,
};

use crate::{App, Mode, theme};

/// One pull-down entry: label on the left, shortcut on the right.
fn menu_item(ui: &mut Ui, label: &str, shortcut: &str) -> egui::Response {
    let mut b = egui::Button::new(RichText::new(label).size(11.5));
    if !shortcut.is_empty() {
        b = b.right_text(RichText::new(shortcut).size(10.0).color(theme::MENU_DIM));
    }
    ui.add(b)
}

/// Same, but greyed out (the reference has plenty of unavailable entries).
fn menu_item_enabled(ui: &mut Ui, enabled: bool, label: &str, shortcut: &str) -> egui::Response {
    let mut b = egui::Button::new(RichText::new(label).size(11.5));
    if !shortcut.is_empty() {
        b = b.right_text(RichText::new(shortcut).size(10.0).color(theme::MENU_DIM));
    }
    ui.add_enabled(enabled, b)
}

/// A menu entry with a leading tick, used for the panel and view toggles.
fn menu_check(ui: &mut Ui, checked: bool, label: &str, shortcut: &str) -> egui::Response {
    let text = if checked {
        format!("✔  {label}")
    } else {
        format!("     {label}")
    };
    let mut b = egui::Button::new(RichText::new(text).size(11.5));
    if !shortcut.is_empty() {
        b = b.right_text(RichText::new(shortcut).size(10.0).color(theme::MENU_DIM));
    }
    ui.add(b)
}

fn menu_heading(ui: &mut Ui, text: &str) {
    ui.add_space(2.0);
    ui.label(RichText::new(text).size(8.5).color(theme::MENU_DIM));
}

/// Dreamweaver appends the document language to an XHTML page's tab title.
fn tab_label(tab: &crate::Tab) -> String {
    if tab.kind == 0 {
        let head: String = tab.text.chars().take(512).collect();
        let lower = head.to_ascii_lowercase();
        if lower.contains("xhtml") {
            return format!("{} (XHTML)", tab.name);
        }
    }
    tab.name.clone()
}

impl App {
    /// The single 30-pixel title row: brand tile, the menus, the Code/Split/Design
    /// switch, the workspace picker and the window buttons. Keeping the menus on
    /// this row matches the reference window, which has no separate menu strip.
    pub fn title_bar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let rect = ui.max_rect();
        let p = ui.painter().clone();
        let chrome_top = Color32::from_rgb(0x3b, 0x3e, 0x44);
        theme::vgrad(&p, rect, chrome_top, theme::CHROME_DARK);
        p.line_segment(
            [rect.left_top(), rect.right_top()],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 18)),
        );
        p.line_segment(
            [rect.left_bottom(), rect.right_bottom()],
            Stroke::new(1.0, theme::BORDER),
        );
        theme::cast_shadow(
            &p,
            Rect::from_min_max(
                Pos2::new(rect.left(), rect.bottom() - 1.0),
                Pos2::new(rect.right(), rect.bottom() + 5.0),
            ),
            0,
            3,
            8,
            90,
        );

        // Brand tile: the green stag mark, cached once at startup, at the
        // size and place the reference puts its product badge.
        let mark = Rect::from_min_size(
            Pos2::new(rect.left() + 18.0, rect.center().y - 15.0),
            Vec2::new(30.0, 30.0),
        );
        let mark_resp = ui.interact(mark, Id::new("wc_brand"), Sense::click());
        theme::brand_mark(&p, mark, 5.0, 16.0, self.logo.as_ref());
        if mark_resp.clicked() {
            self.screen = crate::Screen::Welcome;
        }
        mark_resp.on_hover_text("WebCraft - welcome screen");

        // Menus, starting right after the tile.
        let menus_rect = Rect::from_min_max(
            Pos2::new(rect.left() + 54.0, rect.top() + 1.0),
            Pos2::new(rect.center().x - 132.0, rect.bottom()),
        );
        let mut menu_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(menus_rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        {
            menu_ui.spacing_mut().item_spacing = Vec2::ZERO;
            menu_ui.spacing_mut().button_padding = Vec2::new(11.0, 3.0);
            let vis = menu_ui.visuals_mut();
            vis.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
            vis.widgets.inactive.bg_fill = Color32::TRANSPARENT;
            vis.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x46, 0x46, 0x46);
            vis.widgets.hovered.bg_fill = Color32::from_rgb(0x46, 0x46, 0x46);
            vis.widgets.active.weak_bg_fill = Color32::from_rgb(0x2e, 0x5a, 0x82);
            menu_ui.style_mut().override_font_id = Some(FontId::proportional(12.8));
            egui::MenuBar::new()
                .config(theme::menu_config())
                .style(theme::menu_bar_style)
                .ui(&mut menu_ui, |ui| {
                    ui.spacing_mut().button_padding = Vec2::new(11.0, 3.0);
                    // The 2020 window's menu bar carries these nine menus only.
                    ui.menu_button("File", |ui| self.file_menu(ui));
                    ui.menu_button("Edit", |ui| self.edit_menu(ui));
                    ui.menu_button("View", |ui| self.view_menu(ui));
                    ui.menu_button("Insert", |ui| self.insert_menu(ui));
                    ui.menu_button("Tools", |ui| self.tools_menu(ui));
                    ui.menu_button("Find", |ui| self.find_menu(ui));
                    ui.menu_button("Site", |ui| self.site_menu(ui));
                    ui.menu_button("Window", |ui| self.window_menu(ui));
                    ui.menu_button("Help", |ui| self.help_menu(ui));
                });
        }

        // Right edge: workspace picker, one manage-workspaces glyph and the
        // window buttons. Keeping this cluster small matches the reference.
        let controls_w = 34.0 * 3.0;
        let icons_w = 26.0;
        let ws_w = 118.0;
        let right_edge = rect.right() - controls_w - 6.0;
        let icons_left = right_edge - icons_w;
        let ws_rect = Rect::from_min_size(
            Pos2::new(icons_left - ws_w - 8.0, rect.top() + 5.0),
            Vec2::new(ws_w, 20.0),
        );
        let mut ws_ui = ui.new_child(egui::UiBuilder::new().max_rect(ws_rect));
        {
            let vis = ws_ui.visuals_mut();
            vis.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
            vis.widgets.inactive.bg_fill = Color32::TRANSPARENT;
            vis.widgets.inactive.bg_stroke = Stroke::NONE;
            vis.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x3d, 0x3d, 0x3d);
            vis.widgets.hovered.bg_stroke = Stroke::NONE;
            ws_ui.spacing_mut().button_padding = Vec2::new(5.0, 1.0);
            ws_ui.menu_button(
                RichText::new(format!("{}  v", self.prefs.workspace)).size(11.0),
                |ui| {
                    ui.set_min_width(190.0);
                    for name in crate::workspace_names(&self.workspaces) {
                        let active = self.prefs.workspace == name;
                        let label = if active {
                            format!("* {name}")
                        } else {
                            format!("  {name}")
                        };
                        if ui.button(label).clicked() {
                            self.apply_workspace_by_name(&name);
                            ui.close();
                        }
                    }
                    ui.separator();
                    if ui.button("Save current as workspace...").clicked() {
                        self.dialog = crate::Dialog::SaveWorkspace;
                        ui.close();
                    }
                    if ui.button("Manage workspaces...").clicked() {
                        self.dialog = crate::Dialog::ManageWorkspaces;
                        ui.close();
                    }
                },
            );
        }

        let icon_rect = Rect::from_center_size(
            Pos2::new(icons_left + 11.0, rect.center().y),
            Vec2::splat(20.0),
        );
        let icon_resp = ui.interact(icon_rect, Id::new("dw_customize"), Sense::click());
        if icon_resp.hovered() {
            p.rect_filled(icon_rect, 2, Color32::from_rgb(0x42, 0x42, 0x42));
        }
        paint_icon(&p, icon_rect.shrink(3.0), IconKind::GearArrows, theme::TEXT);
        if icon_resp.clicked() {
            self.dialog = crate::Dialog::CustomizeWorkspace;
        }
        icon_resp.on_hover_text("Manage workspaces and panels");

        // Dragging: the empty part of the bar between the menus and the right
        // cluster, plus the far left margin.
        let drag = Rect::from_min_max(
            Pos2::new(rect.center().x - 160.0, rect.top()),
            Pos2::new(ws_rect.left() - 8.0, rect.bottom()),
        );
        let drag_left = Rect::from_min_max(
            Pos2::new(rect.left(), rect.top()),
            Pos2::new(rect.left() + 6.0, rect.bottom()),
        );
        for d in [drag, drag_left] {
            let resp = ui.interact(
                d,
                Id::new(("dw_title_drag", d.left() as i32)),
                Sense::drag(),
            );
            if resp.drag_started() {
                ctx.send_viewport_cmd(ViewportCommand::StartDrag);
            }
        }

        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let mut close = false;
        for (i, kind) in ["min", "max", "close"].iter().enumerate() {
            let r = Rect::from_min_size(
                Pos2::new(rect.right() - 34.0 * (3 - i) as f32, rect.top()),
                Vec2::new(34.0, rect.height()),
            );
            let resp = ui.interact(r, Id::new(("dw_win", i)), Sense::click());
            let hot = resp.hovered();
            if hot {
                p.rect_filled(
                    r,
                    0,
                    if *kind == "close" {
                        Color32::from_rgb(0xc4, 0x2b, 0x1c)
                    } else {
                        Color32::from_rgb(0x42, 0x42, 0x42)
                    },
                );
            }
            let c = r.center();
            let col = if hot && *kind == "close" {
                Color32::WHITE
            } else {
                theme::TEXT_DIM
            };
            let g = Stroke::new(1.1, col);
            match *kind {
                "min" => {
                    p.line_segment(
                        [
                            Pos2::new(c.x - 5.0, c.y + 4.0),
                            Pos2::new(c.x + 5.0, c.y + 4.0),
                        ],
                        g,
                    );
                }
                "max" => {
                    if maximized {
                        p.rect_stroke(
                            Rect::from_center_size(
                                Pos2::new(c.x - 1.0, c.y + 1.0),
                                Vec2::splat(8.0),
                            ),
                            0,
                            g,
                            StrokeKind::Inside,
                        );
                        p.rect_stroke(
                            Rect::from_center_size(
                                Pos2::new(c.x + 1.0, c.y - 1.0),
                                Vec2::splat(8.0),
                            ),
                            0,
                            g,
                            StrokeKind::Inside,
                        );
                    } else {
                        p.rect_stroke(
                            Rect::from_center_size(c, Vec2::splat(8.5)),
                            0,
                            g,
                            StrokeKind::Inside,
                        );
                    }
                }
                _ => {
                    p.line_segment(
                        [
                            Pos2::new(c.x - 5.0, c.y - 5.0),
                            Pos2::new(c.x + 5.0, c.y + 5.0),
                        ],
                        g,
                    );
                    p.line_segment(
                        [
                            Pos2::new(c.x + 5.0, c.y - 5.0),
                            Pos2::new(c.x - 5.0, c.y + 5.0),
                        ],
                        g,
                    );
                }
            }
            if resp.clicked() {
                match *kind {
                    "min" => ctx.send_viewport_cmd(ViewportCommand::Minimized(true)),
                    "max" => ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized)),
                    _ => close = true,
                }
            }
        }
        if close {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    /// The narrow row between the menu bar and the document tabs. In the
    /// reference window this strip is mostly empty and carries the centred
    /// Code / Split / Design switch, with the left edge reserved for the tool
    /// rail that continues below it.
    pub fn document_toolbar(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect();
        let p = ui.painter().clone();
        theme::vgrad(
            &p,
            rect,
            Color32::from_rgb(0x3a, 0x3d, 0x43),
            Color32::from_rgb(0x31, 0x33, 0x38),
        );
        p.line_segment(
            [rect.left_top(), rect.right_top()],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 14)),
        );
        p.line_segment(
            [rect.left_bottom(), rect.right_bottom()],
            Stroke::new(1.0, theme::BORDER),
        );
        // The toolbar sits above the document, so its lower edge is darker
        // than the canvas underneath.
        p.line_segment(
            [
                Pos2::new(rect.left(), rect.bottom() - 2.0),
                Pos2::new(rect.right(), rect.bottom() - 2.0),
            ],
            Stroke::new(1.0, Color32::from_black_alpha(70)),
        );

        // Flat labels with a blue active word, as in the reference window. The
        // old boxed segmented control read as a separate widget; the reference
        // switch sits directly on the toolbar.
        let labels = [
            ("Code", Mode::Code),
            ("Split", Mode::Split),
            ("Design", Mode::Design),
        ];
        let font = FontId::proportional(12.5);
        let mut widths = [0.0f32; 3];
        for (i, (label, _)) in labels.iter().enumerate() {
            let w = ui.fonts_mut(|f| {
                f.layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE)
                    .size()
                    .x
            });
            widths[i] = (w + 24.0).max(46.0);
        }
        let total = widths.iter().sum::<f32>() + 18.0;
        let mut x = rect.center().x - total * 0.5;
        for (i, (label, mode)) in labels.iter().enumerate() {
            let w = widths[i];
            let r = Rect::from_min_size(
                Pos2::new(x, rect.top() + 6.0),
                Vec2::new(w, rect.height() - 12.0),
            );
            let resp = ui.interact(r, Id::new(("dw_mode", label)), Sense::click());
            let active = (self.mode == *mode
                || (*mode == Mode::Split && self.mode == Mode::SplitH))
                && !(*mode == Mode::Design && self.live_mode);
            if resp.hovered() {
                p.rect_filled(r, 3, Color32::from_rgba_unmultiplied(255, 255, 255, 14));
            }
            p.text(
                r.center(),
                Align2::CENTER_CENTER,
                *label,
                font.clone(),
                if active {
                    Color32::from_rgb(0x64, 0xb3, 0xf7)
                } else if resp.hovered() {
                    Color32::WHITE
                } else {
                    Color32::from_rgb(0xbc, 0xc1, 0xc9)
                },
            );
            if resp.clicked() {
                self.mode = *mode;
                self.live_mode = false;
            }
            x += w;
        }
        // The caret opens a small view menu, matching the reference dropdown.
        let tri = Rect::from_min_size(
            Pos2::new(x + 2.0, rect.top() + 6.0),
            Vec2::new(16.0, rect.height() - 12.0),
        );
        let tri_resp = ui.interact(tri, Id::new("dw_design_menu"), Sense::click());
        if tri_resp.hovered() {
            p.rect_filled(tri, 3, Color32::from_rgba_unmultiplied(255, 255, 255, 14));
        }
        let tc = Pos2::new(tri.center().x, tri.center().y + 1.0);
        p.add(egui::Shape::convex_polygon(
            vec![
                Pos2::new(tc.x - 4.0, tc.y - 2.0),
                Pos2::new(tc.x + 4.0, tc.y - 2.0),
                Pos2::new(tc.x, tc.y + 3.0),
            ],
            if self.live_mode {
                Color32::from_rgb(0x54, 0xa5, 0xf0)
            } else {
                theme::TEXT_DIM
            },
            Stroke::NONE,
        ));
        egui::Popup::menu(&tri_resp).show(|ui| {
            ui.set_min_width(196.0);
            if menu_check(ui, self.mode == Mode::Code, "Code", "Ctrl+1").clicked() {
                self.mode = Mode::Code;
                self.live_mode = false;
                ui.close();
            }
            if menu_check(ui, self.mode == Mode::Split, "Split Vertically", "Ctrl+2").clicked() {
                self.mode = Mode::Split;
                self.live_mode = false;
                ui.close();
            }
            if menu_check(
                ui,
                self.mode == Mode::SplitH,
                "Split Horizontally",
                "Ctrl+Shift+2",
            )
            .clicked()
            {
                self.mode = Mode::SplitH;
                self.live_mode = false;
                ui.close();
            }
            if menu_check(ui, self.mode == Mode::Design, "Design", "Ctrl+3").clicked() {
                self.mode = Mode::Design;
                self.live_mode = false;
                ui.close();
            }
            ui.separator();
            if menu_check(
                ui,
                self.mode == Mode::Design && self.live_mode,
                "Live View",
                "",
            )
            .clicked()
            {
                self.mode = Mode::Design;
                self.live_mode = true;
                ui.close();
            }
        });
        tri_resp.on_hover_text("View mode");
    }

    fn file_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(300.0);
        if menu_item(ui, "New…", "Ctrl+N").clicked() {
            ui.close();
            self.d = crate::DialogBufs::default();
            self.dialog = crate::Dialog::NewDocument;
        }
        if menu_item(ui, "Open…", "Ctrl+O").clicked() {
            ui.close();
            // Opening a project starts with its folder: pick the site, then
            // scan it, mount index.html and rebuild the live page model.
            self.open_folder_dialog();
        }
        if menu_item(ui, "Open Workspace…", "Ctrl+Alt+O").clicked() {
            ui.close();
            // Pick any local website folder: the DOM arena and the open file
            // buffers are rebuilt from that folder, its subfolders start
            // collapsed, and index.html is loaded automatically.
            self.open_folder_dialog();
        }
        if menu_item(ui, "Import Site Folder…", "Ctrl+Alt+I").clicked() {
            ui.close();
            // The same import, with a path box: type or paste the folder.
            self.open_import_dialog();
        }
        if menu_item(ui, "Open File…", "Ctrl+Shift+O").clicked() {
            ui.close();
            self.open_file_dialog();
        }
        if menu_item(ui, "New Site…", "").clicked() {
            ui.close();
            self.show_new_site = true;
        }
        if menu_item(ui, "Welcome Screen", "").clicked() {
            ui.close();
            self.screen = crate::Screen::Welcome;
        }
        ui.menu_button(RichText::new("Open Recent").size(11.5), |ui| {
            ui.set_min_width(250.0);
            let recents: Vec<std::path::PathBuf> = self.recents.iter().take(10).cloned().collect();
            if recents.is_empty() {
                menu_item_enabled(ui, false, "No recent files", "");
            }
            for path in recents {
                let label = path
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| path.display().to_string());
                if menu_item(ui, &label, "").clicked() {
                    self.open_document_in_site(path);
                    ui.close();
                }
            }
            ui.separator();
            menu_check(ui, true, "Reopen Documents on Startup", "");
        });
        ui.separator();
        if menu_item(ui, "Close", "Ctrl+W").clicked() {
            ui.close();
            self.close_tab(self.active);
        }
        if menu_item(ui, "Close All", "Ctrl+Shift+W").clicked() {
            ui.close();
            self.close_all_tabs();
        }
        if menu_item(ui, "Save", "Ctrl+S").clicked() {
            ui.close();
            self.save_active();
        }
        if menu_item(ui, "Save As…", "Ctrl+Shift+S").clicked() {
            ui.close();
            self.save_as();
        }
        if menu_item(ui, "Save All", "").clicked() {
            ui.close();
            self.save_all();
        }
        menu_item_enabled(ui, false, "Save All Related Files", "");
        if menu_item(ui, "Save as Template…", "").clicked() {
            ui.close();
            self.dialog = crate::Dialog::Templates;
        }
        ui.separator();
        if menu_item(ui, "Revert", "").clicked() {
            ui.close();
            self.reload_disk();
        }
        ui.separator();
        if menu_item(ui, "Attach Style Sheet…", "").clicked() {
            ui.close();
            self.open_file_dialog();
        }
        ui.menu_button(RichText::new("Import").size(11.5), |ui| {
            ui.set_min_width(210.0);
            if menu_item(ui, "PhotoCraft Slices…", "").clicked() {
                self.d = crate::DialogBufs::default();
                self.dialog = crate::Dialog::PhotoshopImport;
                ui.close();
            }
            if menu_item(ui, "XML into Template…", "").clicked() {
                self.dialog = crate::Dialog::Templates;
                ui.close();
            }
            if menu_item(ui, "Tabular Data…", "").clicked() {
                self.insert_snippet("Table");
                ui.close();
            }
            menu_item_enabled(ui, false, "Word Document…", "");
        });
        ui.menu_button(RichText::new("Export").size(11.5), |ui| {
            ui.set_min_width(210.0);
            if menu_item(ui, "Site…", "").clicked() {
                self.dialog = crate::Dialog::PutSite;
                ui.close();
            }
            if menu_item(ui, "Site as ZIP…", "").clicked() {
                ui.close();
                self.export_site_zip();
            }
            menu_item_enabled(ui, false, "CSS…", "");
            menu_item_enabled(ui, false, "XML…", "");
        });
        ui.separator();
        if menu_item(ui, "Print Code…", "Ctrl+P").clicked() {
            self.toast("Printing is handled by your printer — the code is ready.");
            ui.close();
        }
        ui.menu_button(RichText::new("Real-time Preview").size(11.5), |ui| {
            ui.set_min_width(210.0);
            if menu_item(ui, "In Browser", "F12").clicked() {
                self.open_browser();
                ui.close();
            }
            if menu_item(ui, "On the Testing Server", "").clicked() {
                self.open_testing_server();
                ui.close();
            }
            menu_item_enabled(ui, false, "On a Device…", "");
        });
        ui.separator();
        ui.menu_button(RichText::new("Validate").size(11.5), |ui| {
            ui.set_min_width(210.0);
            if menu_item(ui, "Markup (W3C)…", "").clicked() {
                self.run_lint();
                ui.close();
            }
            if menu_item(ui, "CSS…", "").clicked() {
                self.run_lint();
                ui.close();
            }
        });
        if menu_item(ui, "Compare with Remote Server", "").clicked() {
            self.toast("Compare needs a connected server — try Site › Connect to Server.");
            ui.close();
        }
        if menu_item(ui, "Design Notes…", "").clicked() {
            self.toast("Design notes are kept in the file header comments.");
            ui.close();
        }
        if menu_item(ui, "Page Properties…", "Ctrl+J").clicked() {
            self.open_page_properties();
            ui.close();
        }
        ui.separator();
        if menu_item(ui, "Exit", "Ctrl+Q").clicked() {
            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
        }
    }

    fn edit_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(262.0);
        if menu_item(ui, "Undo", "Ctrl+Z").clicked() {
            self.undo();
            ui.close();
        }
        if menu_item(ui, "Redo", "Ctrl+Y").clicked() {
            self.redo();
            ui.close();
        }
        ui.separator();
        if menu_item(ui, "Cut", "Ctrl+X").clicked() {
            self.cut_code_selection();
            ui.close();
        }
        if menu_item(ui, "Copy", "Ctrl+C").clicked() {
            self.copy_code_selection();
            ui.close();
        }
        menu_item_enabled(ui, false, "Paste", "Ctrl+V");
        menu_item_enabled(ui, false, "Paste Special…", "Ctrl+Shift+V");
        ui.separator();
        if menu_item(ui, "Select All", "Ctrl+A").clicked() {
            self.select_all_code();
            ui.close();
        }
        if menu_item(ui, "Select Parent Tag", "Ctrl+[").clicked() {
            self.select_parent_element();
            ui.close();
        }
        if menu_item(ui, "Select Child", "Ctrl+]").clicked() {
            self.select_first_child();
            ui.close();
        }
        ui.separator();
        if menu_item(ui, "Go to Line…", "Ctrl+G").clicked() {
            self.goto_text = self.caret.0.max(1).to_string();
            self.goto_open = true;
            self.find_open = false;
            ui.close();
        }
        if menu_item(ui, "Toggle Comment", "Ctrl+/").clicked() {
            self.toggle_comment();
            ui.close();
        }
        ui.menu_button(RichText::new("Text Cleanup").size(11.5), |ui| {
            ui.set_min_width(230.0);
            if menu_item(ui, "Trim Trailing Spaces", "").clicked() {
                self.text_cleanup(false);
                ui.close();
            }
            if menu_item(ui, "Normalize Line Endings", "").clicked() {
                self.text_cleanup(true);
                ui.close();
            }
        });
        menu_item_enabled(ui, false, "Show Code Hints", "Ctrl+Space");
        ui.separator();
        ui.menu_button(RichText::new("Code Collapse").size(11.5), |ui| {
            ui.set_min_width(220.0);
            menu_item_enabled(ui, false, "Collapse Full Tag", "");
            menu_item_enabled(ui, false, "Collapse Selection", "");
            menu_item_enabled(ui, false, "Collapse Outside Selection", "");
            menu_item_enabled(ui, false, "Expand All", "");
        });
        ui.separator();
        if menu_item(ui, "Quick Tag Editor…", "Ctrl+T").clicked() {
            self.open_quick_tag_editor();
            ui.close();
        }
        ui.menu_button(RichText::new("Link").size(11.5), |ui| {
            ui.set_min_width(200.0);
            if menu_item(ui, "Hyperlink…", "").clicked() {
                self.insert_snippet("Hyperlink");
                ui.close();
            }
            menu_item_enabled(ui, false, "Email Link…", "");
            menu_item_enabled(ui, false, "Remove Link", "");
        });
        ui.menu_button(RichText::new("Table").size(11.5), |ui| {
            ui.set_min_width(200.0);
            if menu_item(ui, "Insert Table…", "").clicked() {
                self.insert_snippet("Table");
                ui.close();
            }
            ui.separator();
            if menu_item(ui, "Insert Row Above", "").clicked() {
                self.table_insert_row(true);
                ui.close();
            }
            if menu_item(ui, "Insert Row Below", "").clicked() {
                self.table_insert_row(false);
                ui.close();
            }
            if menu_item(ui, "Delete Row", "").clicked() {
                self.table_delete_row();
                ui.close();
            }
            ui.separator();
            if menu_item(ui, "Insert Column", "").clicked() {
                self.table_insert_col();
                ui.close();
            }
            if menu_item(ui, "Delete Column", "").clicked() {
                self.table_delete_col();
                ui.close();
            }
        });
        ui.menu_button(RichText::new("Image").size(11.5), |ui| {
            ui.set_min_width(200.0);
            if menu_item(ui, "Insert Image…", "").clicked() {
                self.insert_snippet("Image");
                ui.close();
            }
            menu_item_enabled(ui, false, "Image Alt Text…", "");
            menu_item_enabled(ui, false, "Optimize…", "");
        });
        ui.separator();
        menu_item_enabled(ui, false, "Template Properties…", "");
        ui.menu_button(RichText::new("Repeating Entries").size(11.5), |ui| {
            ui.set_min_width(210.0);
            menu_item_enabled(ui, false, "Create Repeating Entry", "");
            menu_item_enabled(ui, false, "Update Repeating Entries", "");
        });
        ui.separator();
        ui.menu_button(RichText::new("Code").size(11.5), |ui| {
            ui.set_min_width(210.0);
            if menu_item(ui, "Insert Comment", "").clicked() {
                self.insert_snippet("Comment");
                ui.close();
            }
            if menu_item(ui, "Format Source Code", "").clicked() {
                self.clean_up_html();
                ui.close();
            }
            if menu_item(ui, "Duplicate Element", "Ctrl+D").clicked() {
                self.duplicate_selected();
                ui.close();
            }
            if menu_item(ui, "Remove Tag", "").clicked() {
                self.delete_selected();
                ui.close();
            }
        });
        ui.menu_button(RichText::new("Text").size(11.5), |ui| {
            ui.set_min_width(200.0);
            if menu_item(ui, "Bold", "Ctrl+B").clicked() {
                self.toggle_text_style("bold");
                ui.close();
            }
            if menu_item(ui, "Italic", "Ctrl+I").clicked() {
                self.toggle_text_style("italic");
                ui.close();
            }
            if menu_item(ui, "Underline", "").clicked() {
                self.toggle_text_style("underline");
                ui.close();
            }
            if menu_item(ui, "Strikethrough", "").clicked() {
                self.toggle_text_style("strike");
                ui.close();
            }
            if menu_item(ui, "Clear Formatting", "").clicked() {
                self.clear_formatting();
                ui.close();
            }
        });
        ui.menu_button(RichText::new("Paragraph Format").size(11.5), |ui| {
            ui.set_min_width(200.0);
            for (level, label) in [
                (1u8, "Heading 1"),
                (2, "Heading 2"),
                (3, "Heading 3"),
                (4, "Heading 4"),
                (5, "Heading 5"),
                (6, "Heading 6"),
            ] {
                if menu_item(ui, label, &format!("Ctrl+Alt+{level}")).clicked() {
                    self.heading_snippet(level);
                    ui.close();
                }
            }
            if menu_item(ui, "Paragraph", "Ctrl+Alt+0").clicked() {
                self.set_paragraph_format("p");
                ui.close();
            }
            menu_item_enabled(ui, false, "Preformatted", "");
        });
        ui.menu_button(RichText::new("List").size(11.5), |ui| {
            ui.set_min_width(200.0);
            if menu_item(ui, "Unordered List", "").clicked() {
                self.wrap_list_with(false);
                ui.close();
            }
            if menu_item(ui, "Ordered List", "").clicked() {
                self.wrap_list_with(true);
                ui.close();
            }
            if menu_item(ui, "List Item", "").clicked() {
                self.insert_snippet("List Item");
                ui.close();
            }
        });
        ui.menu_button(RichText::new("Align").size(11.5), |ui| {
            ui.set_min_width(200.0);
            for (align, label, key) in [
                ("left", "Left", "Ctrl+Shift+L"),
                ("center", "Center", "Ctrl+Shift+C"),
                ("right", "Right", "Ctrl+Shift+R"),
                ("justify", "Justify", "Ctrl+Shift+J"),
            ] {
                if menu_item(ui, label, key).clicked() {
                    self.align_selected(align);
                    ui.close();
                }
            }
        });
        if menu_item(ui, "Indent", "Ctrl+Alt+]").clicked() {
            self.indent_selected(1);
            ui.close();
        }
        if menu_item(ui, "Outdent", "Ctrl+Alt+[").clicked() {
            self.indent_selected(-1);
            ui.close();
        }
        ui.separator();
        ui.menu_button(RichText::new("Sync Settings").size(11.5), |ui| {
            ui.set_min_width(200.0);
            menu_item_enabled(ui, false, "Sync from Server", "");
            menu_item_enabled(ui, false, "Sync to Server", "");
        });
        ui.separator();
        if menu_item(ui, "Keyboard Shortcuts…", "").clicked() {
            self.dialog = crate::Dialog::Shortcuts;
            ui.close();
        }
        if menu_item(ui, "Preferences…", "Ctrl+U").clicked() {
            self.d = crate::DialogBufs::default();
            self.dialog = crate::Dialog::Preferences;
            ui.close();
        }
    }

    fn view_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(246.0);
        if menu_check(ui, self.mode == Mode::Code, "Code", "").clicked() {
            self.mode = Mode::Code;
            ui.close();
        }
        ui.menu_button(RichText::new("Split").size(11.5), |ui| {
            ui.set_min_width(210.0);
            if menu_check(ui, self.mode == Mode::Split, "Split Vertically", "").clicked() {
                self.mode = Mode::Split;
                ui.close();
            }
            if menu_check(ui, self.mode == Mode::SplitH, "Split Horizontally", "").clicked() {
                self.mode = Mode::SplitH;
                ui.close();
            }
            if menu_check(ui, self.mode == Mode::SplitH, "Design View on Top", "").clicked() {
                self.mode = Mode::SplitH;
                ui.close();
            }
        });
        ui.menu_button(RichText::new("View Mode").size(11.5), |ui| {
            ui.set_min_width(180.0);
            if menu_check(ui, self.mode == Mode::Code, "Code", "").clicked() {
                self.mode = Mode::Code;
                ui.close();
            }
            if menu_check(ui, self.mode == Mode::Design && self.live_mode, "Live", "").clicked() {
                self.mode = Mode::Design;
                self.live_mode = true;
                ui.close();
            }
            if menu_check(
                ui,
                self.mode == Mode::Design && !self.live_mode,
                "Design",
                "",
            )
            .clicked()
            {
                self.mode = Mode::Design;
                self.live_mode = false;
                ui.close();
            }
        });
        if menu_item(ui, "Switch Views", "Ctrl+`").clicked() {
            self.mode = if self.mode == Mode::Code {
                Mode::Design
            } else {
                Mode::Code
            };
            ui.close();
        }
        ui.separator();
        if menu_check(
            ui,
            self.live_mode && self.mode == Mode::Design,
            "Live Code",
            "",
        )
        .clicked()
        {
            self.mode = Mode::Code;
            ui.close();
        }
        if menu_item(ui, "Inspect", "Alt+Shift+F11").clicked() {
            self.show_dom = true;
            self.bottom_tab = 0;
            self.mode = Mode::Design;
            self.live_mode = true;
            ui.close();
        }
        if menu_item(ui, "Refresh Design View", "F5").clicked() {
            self.reload();
            ui.close();
        }
        ui.separator();
        ui.menu_button(RichText::new("Design View Options").size(11.5), |ui| {
            ui.set_min_width(230.0);
            ui.menu_button(RichText::new("Visual Aids").size(11.5), |ui| {
                ui.set_min_width(220.0);
                if menu_item(ui, "Hide All", "Ctrl+Shift+I").clicked() {
                    self.rulers = false;
                    self.layout_grid = false;
                    self.visual_aids = false;
                    self.persist_chrome();
                    ui.close();
                }
                ui.separator();
                menu_item_enabled(ui, false, "CSS Layout Backgrounds", "");
                menu_item_enabled(ui, false, "CSS Layout Box Model", "");
                menu_item_enabled(ui, false, "CSS Layout Outlines", "");
                menu_item_enabled(ui, false, "Table Widths", "");
                menu_item_enabled(ui, false, "Table Borders", "");
                menu_item_enabled(ui, false, "Image Maps", "");
                menu_item_enabled(ui, false, "Invisible Elements", "");
            });
            ui.menu_button(RichText::new("Style Rendering").size(11.5), |ui| {
                ui.set_min_width(200.0);
                menu_item_enabled(ui, false, "Show Styles", "");
                menu_item_enabled(ui, false, "Show CSS", "");
            });
            if menu_check(ui, self.visual_aids, "Guides", "").clicked() {
                self.visual_aids = !self.visual_aids;
                ui.close();
            }
            menu_item_enabled(ui, false, "Tracing Image", "");
            if menu_check(ui, self.layout_grid, "Grid", "").clicked() {
                self.layout_grid = !self.layout_grid;
                ui.close();
            }
            ui.menu_button(RichText::new("Window Size").size(11.5), |ui| {
                ui.set_min_width(190.0);
                for (i, label) in ["Desktop (100%)", "Tablet (768px)", "Phone (390px)"]
                    .iter()
                    .enumerate()
                {
                    if menu_check(ui, self.device == i as u8, label, "").clicked() {
                        self.set_device(i as u8);
                        ui.close();
                    }
                }
            });
            ui.menu_button(RichText::new("Magnification").size(11.5), |ui| {
                ui.set_min_width(170.0);
                for pct in [50, 75, 100, 125, 150, 200] {
                    let z = pct as f32 / 100.0;
                    if menu_check(ui, (self.zoom - z).abs() < 0.01, &format!("{pct}%"), "")
                        .clicked()
                    {
                        self.set_zoom(z);
                        ui.close();
                    }
                }
                ui.separator();
                if menu_item(ui, "Fit All", "").clicked() {
                    self.set_zoom(1.0);
                    ui.close();
                }
            });
            if menu_check(ui, self.rulers, "Rulers", "Ctrl+Alt+R").clicked() {
                self.rulers = !self.rulers;
                self.persist_chrome();
                ui.close();
            }
            if menu_item(ui, "Clear Guides", "").clicked() {
                self.guides.clear();
                self.toast("Guides cleared");
                ui.close();
            }
            ui.separator();
            if menu_item(ui, "Fullscreen", "F11").clicked() {
                self.fullscreen_design = !self.fullscreen_design;
                if self.fullscreen_design {
                    self.mode = Mode::Design;
                }
                ui.close();
            }
        });
        ui.separator();
        ui.menu_button(RichText::new("Related Files").size(11.5), |ui| {
            ui.set_min_width(220.0);
            menu_item_enabled(ui, false, "Open Related File", "");
            menu_item_enabled(ui, false, "Refresh Related Files", "");
        });
        ui.menu_button(RichText::new("Related Files Options").size(11.5), |ui| {
            ui.set_min_width(230.0);
            menu_item_enabled(ui, false, "Show All Related Files", "");
            menu_item_enabled(ui, false, "Auto-detect Related Files", "");
        });
        ui.separator();
        if menu_item(ui, "Fullscreen Design View", "F11").clicked() {
            self.fullscreen_design = !self.fullscreen_design;
            if self.fullscreen_design {
                self.mode = Mode::Design;
            }
            ui.close();
        }
    }

    fn insert_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(262.0);
        if menu_item(ui, "Website Build Plan…", "Ctrl+Alt+B").clicked() {
            self.open_build_plan();
            ui.close();
        }
        ui.separator();
        if menu_item(ui, "Div", "").clicked() {
            self.insert_snippet("Div");
            ui.close();
        }
        if menu_item(ui, "Image", "Ctrl+Alt+I").clicked() {
            self.insert_snippet("Image");
            ui.close();
        }
        if menu_item(ui, "Paragraph", "").clicked() {
            self.insert_snippet("Paragraph");
            ui.close();
        }
        ui.menu_button(RichText::new("Heading").size(11.5), |ui| {
            ui.set_min_width(180.0);
            for (level, label) in [
                (1u8, "Heading 1"),
                (2, "Heading 2"),
                (3, "Heading 3"),
                (4, "Heading 4"),
                (5, "Heading 5"),
                (6, "Heading 6"),
            ] {
                if menu_item(ui, label, &format!("Ctrl+Alt+{level}")).clicked() {
                    self.heading_snippet(level);
                    ui.close();
                }
            }
        });
        if menu_item(ui, "Table…", "Ctrl+Alt+T").clicked() {
            self.open_table_dialog();
            ui.close();
        }
        if menu_item(ui, "Figure", "").clicked() {
            self.insert_snippet("Figure");
            ui.close();
        }
        if menu_item(ui, "Unordered List", "").clicked() {
            self.wrap_list_with(false);
            ui.close();
        }
        if menu_item(ui, "Ordered List", "").clicked() {
            self.wrap_list_with(true);
            ui.close();
        }
        if menu_item(ui, "List Item", "").clicked() {
            self.insert_snippet("List Item");
            ui.close();
        }
        if menu_item(ui, "Hyperlink", "").clicked() {
            self.insert_snippet("Hyperlink");
            ui.close();
        }
        ui.separator();
        for label in [
            "Header",
            "Navigation",
            "Main",
            "Aside",
            "Article",
            "Section",
            "Footer",
        ] {
            if menu_item(ui, label, "").clicked() {
                self.insert_snippet(label);
                ui.close();
            }
        }
        ui.separator();
        ui.menu_button(RichText::new("HTML").size(11.5), |ui| {
            ui.set_min_width(210.0);
            for label in [
                "Div",
                "Paragraph",
                "Span",
                "Comment",
                "Horizontal Rule",
                "Line Break",
                "Meta",
                "Keywords",
                "Description",
                "Viewport",
                "Script",
            ] {
                if menu_item(ui, label, "").clicked() {
                    self.insert_snippet(label);
                    ui.close();
                }
            }
            if menu_item(ui, "Rollover Image…", "").clicked() {
                self.d.roll_normal.clear();
                self.d.roll_highlight.clear();
                self.d.roll_link.clear();
                self.d.roll_alt.clear();
                self.dialog = crate::Dialog::RolloverImage;
                ui.close();
            }
        });
        ui.menu_button(RichText::new("Form").size(11.5), |ui| {
            ui.set_min_width(205.0);
            if menu_item(ui, "Form Builder…", "Ctrl+Alt+F").clicked() {
                self.open_form_dialog();
                ui.close();
            }
            ui.separator();
            for label in [
                "Form",
                "Input",
                "Textarea",
                "Checkbox",
                "Radio",
                "Select",
                "Button",
                "Label",
                "Fieldset",
                "Email Link",
            ] {
                if menu_item(ui, label, "").clicked() {
                    self.insert_snippet(label);
                    ui.close();
                }
            }
        });
        ui.menu_button(RichText::new("Bootstrap Components").size(11.5), |ui| {
            ui.set_min_width(228.0);
            ui.menu_button(RichText::new("Container").size(11.5), |ui| {
                ui.set_min_width(185.0);
                for label in ["Container", "Container-Fluid", "Grid Row"] {
                    if menu_item(ui, label, "").clicked() {
                        self.insert_snippet(label);
                        ui.close();
                    }
                }
            });
            ui.menu_button(RichText::new("Navbar").size(11.5), |ui| {
                ui.set_min_width(190.0);
                for label in [
                    "Navbar",
                    "Navbar fixed to top",
                    "Navbar fixed to bottom",
                    "Inverted Navbar",
                ] {
                    if menu_item(ui, label, "").clicked() {
                        self.insert_snippet(label);
                        ui.close();
                    }
                }
            });
            for label in [
                "Carousel",
                "Cards",
                "Responsive Image",
                "Media Object",
                "Responsive Video Embed",
                "Jumbotron",
                "Badges",
                "Spinners",
                "Tabs",
                "Accordion",
                "Pagination",
                "Breadcrumbs",
            ] {
                if menu_item(ui, label, "").clicked() {
                    self.insert_snippet(label);
                    ui.close();
                }
            }
            ui.menu_button(RichText::new("Buttons").size(11.5), |ui| {
                ui.set_min_width(190.0);
                for label in ["Bootstrap Button", "Button Group"] {
                    if menu_item(ui, label, "").clicked() {
                        self.insert_snippet(label);
                        ui.close();
                    }
                }
            });
        });
        ui.menu_button(RichText::new("jQuery Mobile").size(11.5), |ui| {
            ui.set_min_width(200.0);
            menu_item_enabled(ui, false, "Page", "");
            menu_item_enabled(ui, false, "List View", "");
            menu_item_enabled(ui, false, "Button", "");
        });
        ui.menu_button(RichText::new("jQuery UI").size(11.5), |ui| {
            ui.set_min_width(200.0);
            menu_item_enabled(ui, false, "Accordion", "");
            menu_item_enabled(ui, false, "Datepicker", "");
            menu_item_enabled(ui, false, "Dialog", "");
        });
        menu_item_enabled(ui, false, "Customize Favorites", "");
        ui.separator();
        ui.menu_button(RichText::new("Template").size(11.5), |ui| {
            ui.set_min_width(220.0);
            if menu_item(ui, "Create Template…", "").clicked() {
                self.dialog = crate::Dialog::Templates;
                ui.close();
            }
            menu_item_enabled(ui, false, "Make Editable Region", "");
            menu_item_enabled(ui, false, "Make Repeating Region", "");
        });
        ui.menu_button(RichText::new("Recent Snippets").size(11.5), |ui| {
            ui.set_min_width(230.0);
            let saved: Vec<(usize, String)> = self
                .snippets
                .items
                .iter()
                .enumerate()
                .map(|(i, s)| (i, s.name.clone()))
                .collect();
            if saved.is_empty() {
                menu_item_enabled(ui, false, "No saved snippets yet", "");
            } else {
                for (index, name) in saved {
                    if menu_item(ui, &name, "").clicked() {
                        self.insert_user_snippet(index);
                        ui.close();
                    }
                }
            }
            ui.separator();
            if menu_item(ui, "New Snippet…", "Shift+F9").clicked() {
                self.open_snippet_dialog(None);
                ui.close();
            }
        });
        ui.separator();
        if menu_item(ui, "New CSS Rule…", "").clicked() {
            self.d.rule_sel.clear();
            self.dialog = crate::Dialog::NewCssRule;
            ui.close();
        }
        if menu_item(ui, "AP Div", "Ctrl+Alt+D").clicked() {
            self.new_ap_div();
            ui.close();
        }
    }

    fn modify_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(258.0);
        if menu_item(ui, "Page Properties…", "Ctrl+J").clicked() {
            self.open_page_properties();
            ui.close();
        }
        ui.separator();
        ui.menu_button(RichText::new("CSS Styles").size(11.5), |ui| {
            ui.set_min_width(220.0);
            if menu_item(ui, "New CSS Rule…", "").clicked() {
                self.d.rule_sel.clear();
                self.dialog = crate::Dialog::NewCssRule;
                ui.close();
            }
            if menu_item(ui, "Attach Style Sheet…", "").clicked() {
                self.open_file_dialog();
                ui.close();
            }
            if menu_item(ui, "Show CSS Designer", "").clicked() {
                self.right_tab = 3;
                ui.close();
            }
        });
        let image_selected = self
            .selected
            .and_then(|id| self.dom.get(id))
            .map(|n| n.tag.eq_ignore_ascii_case("img"))
            .unwrap_or(false);
        if menu_item_enabled(
            ui,
            image_selected,
            "Convert Image to CSS Background Slice",
            "",
        )
        .clicked()
        {
            self.convert_image_to_slice();
            ui.close();
        }
        ui.separator();
        if menu_item(ui, "Clean Up HTML", "").clicked() {
            self.clean_up_html();
            ui.close();
        }
        if menu_item(ui, "Format Source Code", "").clicked() {
            self.clean_up_html();
            ui.close();
        }
        ui.separator();
        ui.menu_button(RichText::new("Table").size(11.5), |ui| {
            ui.set_min_width(200.0);
            if menu_item(ui, "Insert Row Above", "").clicked() {
                self.table_insert_row(true);
                ui.close();
            }
            if menu_item(ui, "Insert Row Below", "").clicked() {
                self.table_insert_row(false);
                ui.close();
            }
            if menu_item(ui, "Delete Row", "").clicked() {
                self.table_delete_row();
                ui.close();
            }
            ui.separator();
            if menu_item(ui, "Insert Column", "").clicked() {
                self.table_insert_col();
                ui.close();
            }
            if menu_item(ui, "Delete Column", "").clicked() {
                self.table_delete_col();
                ui.close();
            }
            menu_item_enabled(ui, false, "Merge Cells", "");
        });
    }

    fn format_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(240.0);
        if menu_item(ui, "Bold", "Ctrl+B").clicked() {
            self.toggle_text_style("bold");
            ui.close();
        }
        if menu_item(ui, "Italic", "Ctrl+I").clicked() {
            self.toggle_text_style("italic");
            ui.close();
        }
        if menu_item(ui, "Underline", "").clicked() {
            self.toggle_text_style("underline");
            ui.close();
        }
        if menu_item(ui, "Strikethrough", "").clicked() {
            self.toggle_text_style("strike");
            ui.close();
        }
        if menu_item(ui, "Clear Formatting", "").clicked() {
            self.clear_formatting();
            ui.close();
        }
        if menu_item(ui, "Increase Font Size", "Ctrl+Shift+>").clicked() {
            self.bump_font_size(1);
            ui.close();
        }
        if menu_item(ui, "Decrease Font Size", "Ctrl+Shift+<").clicked() {
            self.bump_font_size(-1);
            ui.close();
        }
        ui.separator();
        ui.menu_button(RichText::new("Paragraph Format").size(11.5), |ui| {
            ui.set_min_width(200.0);
            for (level, label) in [
                (1u8, "Heading 1"),
                (2, "Heading 2"),
                (3, "Heading 3"),
                (4, "Heading 4"),
                (5, "Heading 5"),
                (6, "Heading 6"),
            ] {
                if menu_item(ui, label, &format!("Ctrl+Alt+{level}")).clicked() {
                    self.heading_snippet(level);
                    ui.close();
                }
            }
            if menu_item(ui, "Paragraph", "Ctrl+Alt+0").clicked() {
                self.set_paragraph_format("p");
                ui.close();
            }
        });
        ui.menu_button(RichText::new("List").size(11.5), |ui| {
            ui.set_min_width(200.0);
            if menu_item(ui, "Unordered List", "").clicked() {
                self.wrap_list_with(false);
                ui.close();
            }
            if menu_item(ui, "Ordered List", "").clicked() {
                self.wrap_list_with(true);
                ui.close();
            }
            if menu_item(ui, "List Item", "").clicked() {
                self.insert_snippet("List Item");
                ui.close();
            }
        });
        ui.menu_button(RichText::new("Align").size(11.5), |ui| {
            ui.set_min_width(200.0);
            for (align, label, key) in [
                ("left", "Left", "Ctrl+Shift+L"),
                ("center", "Center", "Ctrl+Shift+C"),
                ("right", "Right", "Ctrl+Shift+R"),
                ("justify", "Justify", "Ctrl+Shift+J"),
            ] {
                if menu_item(ui, label, key).clicked() {
                    self.align_selected(align);
                    ui.close();
                }
            }
        });
        if menu_item(ui, "Indent", "Ctrl+Alt+]").clicked() {
            self.indent_selected(1);
            ui.close();
        }
        if menu_item(ui, "Outdent", "Ctrl+Alt+[").clicked() {
            self.indent_selected(-1);
            ui.close();
        }
        ui.separator();
        ui.menu_button(RichText::new("CSS Styles").size(11.5), |ui| {
            ui.set_min_width(220.0);
            if menu_item(ui, "New CSS Rule…", "").clicked() {
                self.d.rule_sel.clear();
                self.dialog = crate::Dialog::NewCssRule;
                ui.close();
            }
            if menu_item(ui, "Attach Style Sheet…", "").clicked() {
                self.open_file_dialog();
                ui.close();
            }
        });
    }

    fn tools_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(270.0);
        if menu_item(ui, "Compile", "F9").clicked() {
            self.run_lint();
            ui.close();
        }
        if menu_item(ui, "Code Navigator…", "Ctrl+Alt+N").clicked() {
            self.d = crate::DialogBufs::default();
            self.dialog = crate::Dialog::FindInFiles;
            ui.close();
        }
        if menu_item(ui, "Tag Libraries…", "").clicked() {
            self.toast("Tag libraries: HTML5, CSS3 and WebCraft snippets are installed.");
            ui.close();
        }
        menu_item_enabled(ui, false, "Externalize JavaScript…", "");
        if menu_item(ui, "Clean Up HTML…", "").clicked() {
            self.clean_up_html();
            ui.close();
        }
        if menu_item(ui, "Clean Up Word HTML…", "").clicked() {
            self.clean_up_html();
            ui.close();
        }
        menu_item_enabled(
            ui,
            false,
            "Clean Up Web Fonts Script Tag (Current Page)",
            "",
        );
        menu_item_enabled(ui, false, "Spell Check", "Shift+F7");
        menu_item_enabled(ui, false, "Manage Fonts…", "");
        ui.separator();
        ui.menu_button(RichText::new("Library").size(11.5), |ui| {
            ui.set_min_width(220.0);
            menu_item_enabled(ui, false, "Add Object to Library", "");
            menu_item_enabled(ui, false, "Update Current Page", "");
            menu_item_enabled(ui, false, "Update Pages…", "");
        });
        ui.menu_button(RichText::new("Templates").size(11.5), |ui| {
            ui.set_min_width(220.0);
            if menu_item(ui, "Create Template…", "").clicked() {
                self.dialog = crate::Dialog::Templates;
                ui.close();
            }
            menu_item_enabled(ui, false, "Make Editable Region", "");
            menu_item_enabled(ui, false, "Make Repeating Region", "");
        });
        ui.menu_button(RichText::new("Commands").size(11.5), |ui| {
            self.commands_menu(ui);
        });
        ui.menu_button(RichText::new("HTML").size(11.5), |ui| {
            ui.set_min_width(220.0);
            if menu_item(ui, "Insert Comment", "").clicked() {
                self.insert_snippet("Comment");
                ui.close();
            }
            if menu_item(ui, "Insert Div", "").clicked() {
                self.insert_snippet("Div");
                ui.close();
            }
            if menu_item(ui, "Format Source Code", "").clicked() {
                self.clean_up_html();
                ui.close();
            }
            menu_item_enabled(ui, false, "Convert to XHTML", "");
        });
        ui.menu_button(RichText::new("CSS").size(11.5), |ui| {
            ui.set_min_width(240.0);
            if menu_item(ui, "Attach Style Sheet…", "").clicked() {
                self.open_file_dialog();
                ui.close();
            }
            if menu_item(ui, "New CSS Rule…", "").clicked() {
                self.d.rule_sel.clear();
                self.dialog = crate::Dialog::NewCssRule;
                ui.close();
            }
            menu_item_enabled(ui, false, "Convert Inline CSS to Rule…", "");
            menu_item_enabled(ui, false, "Move CSS Rules…", "");
        });
        ui.separator();
        // The reference folds Modify and Format away from the top bar; keep
        // those commands reachable here rather than losing them.
        ui.menu_button(RichText::new("Modify").size(11.5), |ui| {
            self.modify_menu(ui)
        });
        ui.menu_button(RichText::new("Format").size(11.5), |ui| {
            self.format_menu(ui)
        });
        ui.separator();
        ui.menu_button(RichText::new("AI").size(11.5), |ui| {
            ui.set_min_width(240.0);
            if menu_item(ui, "AI Chat Window…", "Ctrl+Alt+C").clicked() {
                self.chat.open = !self.chat.open;
                ui.close();
            }
            if menu_item(ui, "AI Assistant…", "Ctrl+Alt+A").clicked() {
                self.dialog = crate::Dialog::AiAssistant;
                ui.close();
            }
            if menu_item(ui, "AI Provider Settings…", "").clicked() {
                self.dialog = crate::Dialog::AiSettings;
                ui.close();
            }
            ui.separator();
            if menu_item(ui, "Build Website with AI…", "").clicked() {
                self.dialog = crate::Dialog::AiAssistant;
                ui.close();
            }
            if menu_item(ui, "Restore Pre-AI Snapshot", "").clicked() {
                self.ai_restore_snapshot();
                ui.close();
            }
        });
    }

    fn find_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(300.0);
        if menu_item(ui, "Find in Current Document…", "Ctrl+F").clicked() {
            self.find_open = true;
            ui.close();
        }
        if menu_item(ui, "Find and Replace in Files…", "Ctrl+Shift+F").clicked() {
            self.d = crate::DialogBufs::default();
            self.dialog = crate::Dialog::FindInFiles;
            ui.close();
        }
        if menu_item(ui, "Replace in Current Document…", "Ctrl+H").clicked() {
            self.find_open = true;
            self.replace_open = true;
            ui.close();
        }
        if menu_item(ui, "Find Next", "F3").clicked() {
            self.find_next();
            ui.close();
        }
        if menu_item(ui, "Find Previous", "Shift+F3").clicked() {
            self.find_previous();
            ui.close();
        }
        menu_item_enabled(ui, false, "Find All and Select", "Ctrl+Shift+F3");
        ui.separator();
        menu_item_enabled(ui, false, "Add Next Match to Selection", "Ctrl+R");
        menu_item_enabled(
            ui,
            false,
            "Skip and Add Next Match to Selection",
            "Ctrl+Alt+R",
        );
    }

    fn commands_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(240.0);
        if menu_item(ui, "Check the Markup", "").clicked() {
            self.run_lint();
            ui.close();
        }
        if menu_item(ui, "Clean Up HTML", "").clicked() {
            self.clean_up_html();
            ui.close();
        }
        if menu_item(ui, "Check Links Sitewide", "").clicked() {
            self.check_links();
            ui.close();
        }
        ui.separator();
        if menu_item(ui, "Duplicate Element", "Ctrl+D").clicked() {
            self.duplicate_selected();
            ui.close();
        }
        if menu_item(ui, "Remove Tag", "").clicked() {
            self.delete_selected();
            ui.close();
        }
        ui.separator();
        if menu_item(ui, "Put Site…", "Ctrl+Shift+U").clicked() {
            self.dialog = crate::Dialog::PutSite;
            ui.close();
        }
        if menu_item(ui, "Get Site", "Ctrl+Shift+D").clicked() {
            self.get_site();
            ui.close();
        }
    }

    fn site_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(268.0);
        if menu_item(ui, "New Site…", "").clicked() {
            self.show_new_site = true;
            ui.close();
        }
        if menu_item(ui, "Manage Sites…", "").clicked() {
            self.dialog = crate::Dialog::ManageSites;
            ui.close();
        }
        ui.separator();
        if menu_item(ui, "Get", "Ctrl+Shift+D").clicked() {
            self.get_site();
            ui.close();
        }
        menu_item_enabled(ui, false, "Check Out", "Ctrl+Alt+Shift+D");
        if menu_item(ui, "Put", "Ctrl+Shift+U").clicked() {
            self.dialog = crate::Dialog::PutSite;
            ui.close();
        }
        menu_item_enabled(ui, false, "Check In", "Ctrl+Alt+U");
        menu_item_enabled(ui, false, "Undo Check Out", "");
        menu_item_enabled(ui, false, "Show Checked Out By…", "");
        ui.separator();
        if menu_item(ui, "Generate RSS Feed (feed.xml)", "").clicked() {
            self.generate_rss_feed();
            ui.close();
        }
        if menu_item(ui, "Insert RSS Link in Head", "").clicked() {
            self.insert_rss_link();
            ui.close();
        }
        ui.separator();
        if menu_item(ui, "Locate in Site", "").clicked() {
            self.locate_in_site();
            ui.close();
        }
        menu_item_enabled(ui, false, "Reports…", "");
        ui.menu_button(RichText::new("Site Options").size(11.5), |ui| {
            ui.set_min_width(230.0);
            if menu_item(ui, "Manage Sites…", "").clicked() {
                self.dialog = crate::Dialog::ManageSites;
                ui.close();
            }
            if menu_item(ui, "Define Servers…", "").clicked() {
                self.dialog = crate::Dialog::DefineServers;
                ui.close();
            }
            menu_item_enabled(ui, false, "General…", "");
        });
        ui.menu_button(RichText::new("Advanced").size(11.5), |ui| {
            ui.set_min_width(240.0);
            if menu_item(ui, "Version Control…", "").clicked() {
                self.dialog = crate::Dialog::Git;
                ui.close();
            }
            if menu_item(ui, "Connect to Server…", "Ctrl+Alt+S").clicked() {
                self.dialog = crate::Dialog::ConnectServer;
                ui.close();
            }
        });
        ui.separator();
        menu_heading(ui, "SITE ROOT");
        let root = self.root.display().to_string();
        ui.label(RichText::new(root).size(8.5).color(theme::MENU_DIM));
        if menu_item(ui, "Rescan Site Files", "").clicked() {
            self.scan_files();
            self.toast("File tree refreshed");
            ui.close();
        }
        if menu_item(ui, "Open Site Folder…", "").clicked() {
            self.open_folder_dialog();
            ui.close();
        }
    }

    fn window_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(272.0);
        let panels_on = self.show_files || self.show_dom || self.show_props;
        if menu_item(
            ui,
            if panels_on {
                "Hide Panels"
            } else {
                "Show Panels"
            },
            "F4",
        )
        .clicked()
        {
            self.show_files = !panels_on;
            self.show_dom = !panels_on;
            self.show_props = !panels_on;
            self.persist_chrome();
            ui.close();
        }
        ui.menu_button(RichText::new("Toolbars").size(11.5), |ui| {
            ui.set_min_width(230.0);
            menu_check(ui, true, "Document", "");
            menu_item_enabled(ui, false, "Standard", "");
            menu_item_enabled(ui, false, "Coding", "");
            if menu_check(ui, self.show_rail, "Left Toolbar", "").clicked() {
                self.show_rail = !self.show_rail;
                self.persist_chrome();
                ui.close();
            }
            if menu_check(ui, self.show_right, "Right Dock", "").clicked() {
                self.show_right = !self.show_right;
                self.persist_chrome();
                ui.close();
            }
            ui.separator();
            if menu_item(ui, "Customize Toolbar…", "").clicked() {
                self.dialog = crate::Dialog::CustomizeToolbar;
                ui.close();
            }
        });
        ui.menu_button(RichText::new("Arrange").size(11.5), |ui| {
            ui.set_min_width(210.0);
            menu_item_enabled(ui, false, "Cascade", "");
            menu_item_enabled(ui, false, "Tile", "");
            menu_item_enabled(ui, false, "Combine as Tabs", "");
            ui.separator();
            if menu_item(ui, "Reset Panel Layout", "").clicked() {
                self.reset_panel_layout();
                ui.close();
            }
        });
        ui.menu_button(RichText::new("Workspace Layout").size(11.5), |ui| {
            ui.set_min_width(250.0);
            for name in crate::workspace_names(&self.workspaces) {
                let active = self.prefs.workspace == name;
                if menu_check(ui, active, &name, "").clicked() {
                    self.apply_workspace_by_name(&name);
                    ui.close();
                }
            }
            ui.separator();
            if menu_item(ui, "Save Current as Workspace…", "").clicked() {
                self.dialog = crate::Dialog::SaveWorkspace;
                ui.close();
            }
            if menu_item(ui, "Manage Workspaces…", "").clicked() {
                self.dialog = crate::Dialog::ManageWorkspaces;
                ui.close();
            }
        });
        ui.separator();
        if menu_item(ui, "Assets", "").clicked() {
            self.bottom_tab = 1;
            self.show_dom = true;
            ui.close();
        }
        menu_item_enabled(ui, false, "Behaviors", "Shift+F4");
        if menu_item(ui, "CC Libraries", "").clicked() {
            self.right_tab = 1;
            self.show_files = true;
            ui.close();
        }
        if menu_item(ui, "Code Inspector", "F10").clicked() {
            self.mode = Mode::Code;
            ui.close();
        }
        if menu_item(ui, "CSS Designer", "Shift+F11").clicked() {
            self.right_tab = 3;
            self.show_files = true;
            ui.close();
        }
        menu_item_enabled(ui, false, "CSS Transitions", "");
        if menu_item(ui, "DOM", "Ctrl+F7").clicked() {
            self.bottom_tab = 0;
            self.show_dom = true;
            ui.close();
        }
        menu_item_enabled(ui, false, "Extract", "");
        if menu_check(ui, self.show_files, "Files", "F8").clicked() {
            self.show_files = !self.show_files;
            self.persist_chrome();
            ui.close();
        }
        if menu_item(ui, "Insert", "Ctrl+F2").clicked() {
            self.right_tab = 2;
            self.show_files = true;
            ui.close();
        }
        menu_item_enabled(ui, false, "jQuery Mobile Swatches", "");
        if menu_item(ui, "Git", "").clicked() {
            self.dialog = crate::Dialog::Git;
            ui.close();
        }
        if menu_check(ui, self.show_props, "Properties", "Ctrl+F3").clicked() {
            self.show_props = !self.show_props;
            self.persist_chrome();
            ui.close();
        }
        ui.menu_button(RichText::new("Results").size(11.5), |ui| {
            ui.set_min_width(220.0);
            menu_item_enabled(ui, false, "Output", "Shift+F6");
            if menu_item(ui, "Search", "F7").clicked() {
                self.d = crate::DialogBufs::default();
                self.dialog = crate::Dialog::FindInFiles;
                ui.close();
            }
            if menu_item(ui, "Validation", "").clicked() {
                self.run_lint();
                ui.close();
            }
            if menu_item(ui, "Link Checker", "").clicked() {
                self.check_links();
                ui.close();
            }
            menu_item_enabled(ui, false, "Site Reports", "");
            if menu_item(ui, "FTP Log", "").clicked() {
                self.dialog = crate::Dialog::ConnectServer;
                ui.close();
            }
        });
        if menu_check(ui, self.chat.open, "AI Chat", "Ctrl+Alt+C").clicked() {
            self.chat.open = !self.chat.open;
            ui.close();
        }
        if menu_item(ui, "Snippets", "Shift+F9").clicked() {
            self.bottom_tab = 2;
            self.show_dom = true;
            ui.close();
        }
        ui.separator();
        menu_item_enabled(ui, false, "Find Extensions on Exchange…", "");
        ui.menu_button(RichText::new("Extensions").size(11.5), |ui| {
            ui.set_min_width(210.0);
            menu_item_enabled(ui, false, "Manage Extensions", "");
            menu_item_enabled(ui, false, "Install Extension…", "");
        });
        ui.separator();
        let tabs: Vec<String> = self.tabs.iter().map(|t| t.name.clone()).collect();
        if tabs.is_empty() {
            menu_item_enabled(ui, false, "(No Open Documents)", "");
        }
        for (i, name) in tabs.iter().enumerate() {
            if menu_check(ui, self.active == i, name, "").clicked() {
                self.active = i;
                self.reload();
                ui.close();
            }
        }
        ui.separator();
        menu_heading(ui, "FLOATING PANELS");
        for (id, label) in crate::FLOAT_PANELS {
            let mut floating = self.panel_is_floating(id);
            if ui
                .checkbox(&mut floating, RichText::new(label).size(11.5))
                .changed()
            {
                if floating {
                    self.float_panel(id);
                } else {
                    self.dock_panel(id);
                }
            }
        }
        ui.separator();
        if menu_item(ui, "Find Bar", "").clicked() {
            self.find_open = true;
            ui.close();
        }
        if menu_item(ui, "Reset Panel Layout", "").clicked() {
            self.reset_panel_layout();
            ui.close();
        }
    }

    fn help_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(286.0);
        if menu_item(ui, "WebCraft Tutorial", "").clicked() {
            self.about = true;
            ui.close();
        }
        ui.menu_button(RichText::new("Quick Tutorial").size(11.5), |ui| {
            ui.set_min_width(230.0);
            if menu_item(ui, "Your first page", "").clicked() {
                self.screen = crate::Screen::Welcome;
                ui.close();
            }
            if menu_item(ui, "Design and code side by side", "").clicked() {
                self.mode = Mode::Split;
                ui.close();
            }
            if menu_item(ui, "Build a site with AI", "").clicked() {
                self.dialog = crate::Dialog::AiAssistant;
                ui.close();
            }
        });
        if menu_item(ui, "Reset Contextual Feature Tips", "").clicked() {
            self.toast("Feature tips reset");
            ui.close();
        }
        if menu_item(ui, "WebCraft Help", "F1").clicked() {
            self.about = true;
            ui.close();
        }
        if menu_item(ui, "Community Forum", "").clicked() {
            self.toast("Community: share tips from Help › About WebCraft.");
            ui.close();
        }
        if menu_item(ui, "Submit Bug / Feature Request", "").clicked() {
            self.toast("Use the report command in your Craft Anything workspace.");
            ui.close();
        }
        ui.separator();
        menu_item_enabled(ui, false, "Manage Account…", "");
        menu_item_enabled(ui, false, "Sign In…", "");
        if menu_item(ui, "Updates…", "").clicked() {
            self.toast("WebCraft is up to date.");
            ui.close();
        }
        ui.separator();
        if menu_item(ui, "Keyboard Shortcuts…", "").clicked() {
            self.dialog = crate::Dialog::Shortcuts;
            ui.close();
        }
        if menu_item(ui, "AI Provider Settings…", "").clicked() {
            self.dialog = crate::Dialog::AiSettings;
            ui.close();
        }
        ui.separator();
        if menu_item(ui, "About WebCraft", "").clicked() {
            self.about = true;
            ui.close();
        }
    }

    pub fn document_tabs(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect();
        let p = ui.painter();
        theme::vgrad(
            p,
            rect,
            Color32::from_rgb(0x26, 0x28, 0x2d),
            Color32::from_rgb(0x1f, 0x21, 0x25),
        );
        p.line_segment(
            [rect.left_bottom(), rect.right_bottom()],
            Stroke::new(1.0, theme::BORDER),
        );

        // The rail column keeps its full-height slot: the strip starts to its
        // right, with the same dark app surface showing through the gap.
        let stub_w = 40.0;
        theme::vgrad(
            p,
            Rect::from_min_size(rect.left_top(), Vec2::new(stub_w, rect.height())),
            Color32::from_rgb(0x3a, 0x3d, 0x43),
            Color32::from_rgb(0x30, 0x32, 0x37),
        );
        p.line_segment(
            [
                Pos2::new(rect.left() + stub_w, rect.top()),
                Pos2::new(rect.left() + stub_w, rect.bottom()),
            ],
            Stroke::new(1.0, theme::BORDER),
        );
        let doc = Rect::from_center_size(
            Pos2::new(rect.left() + stub_w * 0.55, rect.center().y + 2.0),
            Vec2::new(11.0, 13.0),
        );
        p.rect_stroke(
            doc,
            1,
            Stroke::new(1.0, theme::TEXT_DIM),
            StrokeKind::Inside,
        );
        p.line_segment(
            [
                Pos2::new(doc.left() + 2.5, doc.center().y - 1.0),
                Pos2::new(doc.right() - 2.5, doc.center().y - 1.0),
            ],
            Stroke::new(1.0, theme::TEXT_DIM),
        );

        let mut activate = None;
        let mut close = None;
        let mut ctx_save = None;
        let mut ctx_others = None;
        let mut ctx_copy = None;
        let mut x = rect.left() + stub_w + 6.0;
        let clip = Rect::from_min_max(
            Pos2::new(rect.left(), rect.top()),
            Pos2::new(rect.right() - 150.0, rect.bottom()),
        );
        let tp = p.with_clip_rect(clip);
        for (i, tab) in self.tabs.iter().enumerate() {
            let label = tab_label(tab);
            let tw = (label.chars().count() as f32 * 6.4 + 48.0).clamp(100.0, 190.0);
            let r = Rect::from_min_size(
                Pos2::new(x, rect.top() + 1.0),
                Vec2::new(tw, rect.height() - 2.0),
            );
            if r.right() > clip.right() {
                break;
            }
            let resp = ui.interact(r, Id::new(("dw_tab", i)), Sense::click());
            let active = i == self.active;
            if active {
                theme::vgrad(
                    &tp,
                    r,
                    Color32::from_rgb(0x3f, 0x42, 0x49),
                    Color32::from_rgb(0x32, 0x35, 0x3a),
                );
                tp.line_segment(
                    [r.left_top(), r.right_top()],
                    Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 40)),
                );
                tp.line_segment(
                    [r.left_bottom(), r.right_bottom()],
                    Stroke::new(1.0, Color32::from_rgb(0x4a, 0x4e, 0x55)),
                );
                // A one-pixel shadow under the tab makes it sit proud of the
                // tab bar, like the raised file tabs in a desktop IDE.
                tp.line_segment(
                    [
                        Pos2::new(r.left(), r.bottom() + 1.0),
                        Pos2::new(r.right(), r.bottom() + 1.0),
                    ],
                    Stroke::new(1.0, Color32::from_black_alpha(90)),
                );
            } else if resp.hovered() {
                theme::vgrad(
                    &tp,
                    r,
                    Color32::from_rgb(0x30, 0x33, 0x38),
                    Color32::from_rgb(0x27, 0x29, 0x2d),
                );
            }
            tp.line_segment(
                [r.right_top(), r.right_bottom()],
                Stroke::new(1.0, theme::BORDER),
            );
            tp.text(
                Pos2::new(r.left() + 12.0, r.center().y),
                Align2::LEFT_CENTER,
                &label,
                FontId::proportional(11.5),
                if active {
                    Color32::from_rgb(0xe1, 0xe1, 0xe1)
                } else {
                    theme::TEXT_DIM
                },
            );
            if tab.dirty() {
                tp.circle_filled(Pos2::new(r.right() - 27.0, r.center().y), 2.6, theme::TEXT);
            }
            let xr = Rect::from_center_size(
                Pos2::new(r.right() - 13.0, r.center().y),
                Vec2::splat(14.0),
            );
            let hover_x = ui.rect_contains_pointer(xr);
            if active || hover_x {
                if hover_x {
                    tp.rect_filled(xr, 2, Color32::from_rgb(0x50, 0x50, 0x50));
                }
                let c = xr.center();
                let g = Stroke::new(
                    1.0,
                    if hover_x {
                        Color32::WHITE
                    } else {
                        theme::TEXT_FAINT
                    },
                );
                tp.line_segment(
                    [
                        Pos2::new(c.x - 3.0, c.y - 3.0),
                        Pos2::new(c.x + 3.0, c.y + 3.0),
                    ],
                    g,
                );
                tp.line_segment(
                    [
                        Pos2::new(c.x + 3.0, c.y - 3.0),
                        Pos2::new(c.x - 3.0, c.y + 3.0),
                    ],
                    g,
                );
                let xresp = ui.interact(xr, Id::new(("dw_tab_close", i)), Sense::click());
                if xresp.clicked() {
                    close = Some(i);
                }
            }
            if resp.clicked() {
                activate = Some(i);
            }
            if resp.middle_clicked() {
                close = Some(i);
            }
            resp.context_menu(|ui| {
                if ui.button("Save").clicked() {
                    ctx_save = Some(i);
                    ui.close();
                }
                ui.separator();
                if ui.button("Close tab").clicked() {
                    close = Some(i);
                    ui.close();
                }
                if ui.button("Close other tabs").clicked() {
                    ctx_others = Some(i);
                    ui.close();
                }
                ui.separator();
                if ui.button("Copy filename").clicked() {
                    ctx_copy = Some(i);
                    ui.close();
                }
            });
            x += tw + 3.0;
        }

        // A small + after the last tab starts a new document, the same quick
        // entry the recent web build put beside its file tabs.
        if x < clip.right() - 24.0 {
            let plus =
                Rect::from_center_size(Pos2::new(x + 10.0, rect.center().y), Vec2::splat(18.0));
            let presp = ui.interact(plus, Id::new("dw_tab_new"), Sense::click());
            if presp.hovered() {
                tp.rect_filled(plus, 2, theme::HOVER_ROW);
            }
            let c = plus.center();
            let g = Stroke::new(
                1.0,
                if presp.hovered() {
                    theme::TEXT
                } else {
                    theme::TEXT_DIM
                },
            );
            tp.line_segment([Pos2::new(c.x - 4.0, c.y), Pos2::new(c.x + 4.0, c.y)], g);
            tp.line_segment([Pos2::new(c.x, c.y - 4.0), Pos2::new(c.x, c.y + 4.0)], g);
            if presp.clicked() {
                self.dialog = crate::Dialog::NewDocument;
            }
            presp.on_hover_text("New document");
        }

        // Right side: dirty/live state and the zoom read-out. The LIVE pill is
        // also the live-view toggle: green while Live is showing, dim in Code
        // or Design, and a click switches the canvas into Live.
        let live = Rect::from_min_size(
            Pos2::new(rect.right() - 138.0, rect.center().y - 8.0),
            Vec2::new(52.0, 16.0),
        );
        let live_resp = ui.interact(live, Id::new("dw_live_toggle"), Sense::click());
        let live_on = self.mode == Mode::SplitH || (self.mode == Mode::Design && self.live_mode);
        if live_on {
            theme::raised(
                &p,
                live,
                8,
                Color32::from_rgb(0x26, 0x36, 0x28),
                Color32::from_rgb(0x3c, 0x5c, 0x3e),
                110,
            );
        } else {
            theme::sunken(&p, live, 8, Color32::from_rgb(0x26, 0x28, 0x2c));
        }
        if live_resp.hovered() {
            p.rect_stroke(
                live,
                8,
                Stroke::new(1.0, Color32::from_rgb(0x5a, 0x60, 0x69)),
                StrokeKind::Inside,
            );
        }
        let dot = Pos2::new(live.left() + 9.0, live.center().y);
        if live_on {
            p.circle_filled(
                dot,
                6.0,
                Color32::from_rgba_unmultiplied(0x63, 0xc2, 0x55, 40),
            );
            p.circle_filled(
                dot,
                4.0,
                Color32::from_rgba_unmultiplied(0x63, 0xc2, 0x55, 70),
            );
        }
        p.circle_filled(
            dot,
            3.0,
            if live_on {
                Color32::from_rgb(0x74, 0xd9, 0x66)
            } else {
                Color32::from_rgb(0x6f, 0x7a, 0x6f)
            },
        );
        p.text(
            Pos2::new(live.left() + 17.0, live.center().y),
            Align2::LEFT_CENTER,
            "LIVE",
            FontId::proportional(8.5),
            if live_on {
                Color32::from_rgb(0x9d, 0xcf, 0x94)
            } else {
                theme::TEXT_FAINT
            },
        );
        if live_resp.clicked() {
            self.live_mode = !self.live_mode;
            if self.live_mode {
                self.mode = Mode::Design;
            }
        }
        live_resp.on_hover_text(if live_on {
            "Turn Live view off"
        } else {
            "Show the page in Live view"
        });
        p.text(
            Pos2::new(rect.right() - 72.0, rect.center().y),
            Align2::LEFT_CENTER,
            format!("{:.0}%", self.preview_scale * 100.0),
            FontId::proportional(10.0),
            theme::TEXT_DIM,
        );

        if let Some(i) = activate {
            self.active = i;
            self.scroll_line = Some(1);
            self.reload();
        }
        if let Some(i) = close {
            self.close_tab(i);
        }
        if let Some(i) = ctx_save {
            self.active = i;
            self.save_active();
        }
        if let Some(i) = ctx_others {
            let keep = self.tabs.get(i).map(|t| t.path.clone());
            if let Some(keep) = keep {
                self.tabs.retain(|t| t.path == keep);
                self.active = 0;
                self.settle_after_tab_close();
                self.reload();
                self.toast("Other tabs closed");
            }
        }
        if let Some(i) = ctx_copy {
            if let Some(tab) = self.tabs.get(i) {
                let name = tab.name.clone();
                ui.ctx().copy_text(name);
                self.toast("Filename copied");
            }
        }
    }

    /// A thin strip under the tab bar listing the CSS/JS files related to the
    /// open page (or the pages for a CSS/JS tab), like Dreamweaver's Related
    /// Files bar.
    pub fn related_files_strip(&mut self, ui: &mut Ui) {
        let width = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 30.0), Sense::hover());
        let p = ui.painter();
        theme::vgrad(
            p,
            rect,
            Color32::from_rgb(0x34, 0x37, 0x3c),
            Color32::from_rgb(0x2c, 0x2e, 0x33),
        );
        p.line_segment(
            [rect.left_top(), rect.right_top()],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 12)),
        );
        p.line_segment(
            [rect.left_bottom(), rect.right_bottom()],
            Stroke::new(1.0, theme::BORDER),
        );
        p.text(
            Pos2::new(rect.left() + 48.0, rect.center().y),
            Align2::LEFT_CENTER,
            "Related Files:",
            FontId::proportional(9.0),
            theme::TEXT_FAINT,
        );
        let related = self.related_files();
        let mut x = rect.left() + 124.0;
        if related.is_empty() {
            p.text(
                Pos2::new(x, rect.center().y),
                Align2::LEFT_CENTER,
                "none yet",
                FontId::proportional(9.0),
                Color32::from_rgb(0x55, 0x55, 0x55),
            );
            return;
        }
        let mut open = None;
        for (path, _kind) in related {
            let name = path
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            let w = name.len() as f32 * 5.6 + 14.0;
            if x + w > rect.right() - 8.0 {
                break;
            }
            let r = Rect::from_min_size(Pos2::new(x, rect.top() + 4.0), Vec2::new(w, 16.0));
            let resp = ui.interact(
                r,
                Id::new(("dw_related", path.display().to_string())),
                Sense::click(),
            );
            let hovered = resp.hovered();
            theme::raised(
                p,
                r,
                3,
                if hovered {
                    Color32::from_rgb(0x47, 0x4b, 0x52)
                } else {
                    Color32::from_rgb(0x38, 0x3b, 0x41)
                },
                Color32::from_rgb(0x1d, 0x1f, 0x23),
                if hovered { 70 } else { 30 },
            );
            p.text(
                Pos2::new(r.left() + 7.0, r.center().y),
                Align2::LEFT_CENTER,
                &name,
                FontId::proportional(9.0),
                if hovered {
                    theme::TEXT
                } else {
                    theme::TEXT_DIM
                },
            );
            if resp.clicked() {
                open = Some(path);
            }
            x += w + 5.0;
        }
        if let Some(path) = open {
            self.open_path(path.clone());
            self.screen = crate::Screen::Editor;
        }
    }

    pub fn left_rail(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect();
        theme::vgrad(
            ui.painter(),
            rect,
            Color32::from_rgb(0x39, 0x3c, 0x41),
            Color32::from_rgb(0x2d, 0x2f, 0x34),
        );
        ui.painter().line_segment(
            [rect.right_top(), rect.right_bottom()],
            Stroke::new(1.0, theme::BORDER),
        );
        ui.painter().line_segment(
            [rect.left_top(), rect.left_bottom()],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 10)),
        );

        // Grouped like the reference rail: document, view modes, insert tools,
        // annotations, panels and the assistants. A divider separates groups.
        let groups: &[&[(IconKind, &str, usize)]] = &[
            &[
                (IconKind::NewFile, "New document", 0),
                (IconKind::Switch, "Switch view mode", 1),
            ],
            &[
                (IconKind::Code, "Code view", 2),
                (IconKind::Live, "Design view", 3),
                (IconKind::Grid, "CSS Designer", 4),
                (IconKind::Target, "Targeted inspect", 5),
            ],
            &[
                (IconKind::Insert, "Insert elements", 6),
                (IconKind::Layers, "AP Elements", 7),
                (IconKind::Image, "Assets", 8),
                (IconKind::Compare, "Live / Built compare", 9),
            ],
            &[
                (IconKind::Comment, "Insert comment", 10),
                (IconKind::Tree, "DOM tree", 11),
            ],
            &[
                (IconKind::Files, "Files", 12),
                (IconKind::Find, "Find in document", 13),
                (IconKind::Server, "Remote server", 14),
            ],
            &[
                (IconKind::Ai, "AI Assistant", 15),
                (IconKind::Git, "Version control", 16),
                (IconKind::Table, "Insert table", 17),
            ],
        ];
        // The home screen has no document tabs above the rail, so its icons
        // start a little lower, lining up with the reference's first row.
        let top_pad = if self.screen == crate::Screen::Welcome {
            57.0
        } else {
            0.0
        };
        if self.screen == crate::Screen::Welcome {
            // Drag grip above the first group (a dotted handle in the capture).
            for row in 0..3 {
                for col in 0..2 {
                    ui.painter().circle_filled(
                        Pos2::new(
                            rect.center().x - 2.0 + col as f32 * 4.0,
                            rect.top() + 16.0 + row as f32 * 4.0,
                        ),
                        0.9,
                        Color32::from_rgb(0x4c, 0x4c, 0x4c),
                    );
                }
            }
        }
        let mut y = rect.top() + 7.0 + top_pad;
        for (gi, group) in groups.iter().enumerate() {
            if gi > 0 {
                ui.painter().line_segment(
                    [
                        Pos2::new(rect.left() + 8.0, y + 5.0),
                        Pos2::new(rect.right() - 8.0, y + 5.0),
                    ],
                    Stroke::new(1.0, Color32::from_rgb(0x20, 0x22, 0x26)),
                );
                ui.painter().line_segment(
                    [
                        Pos2::new(rect.left() + 8.0, y + 6.0),
                        Pos2::new(rect.right() - 8.0, y + 6.0),
                    ],
                    Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 12)),
                );
                y += 11.0;
            }
            for (kind, tip, idx) in group.iter() {
                let (kind, tip, idx) = (*kind, *tip, *idx);
                if self.prefs.rail_hidden.contains(&idx) {
                    continue;
                }
                let r = Rect::from_min_size(Pos2::new(rect.left() + 2.0, y), Vec2::new(34.0, 34.0));
                let resp = ui.interact(r, Id::new(("dw_rail", idx)), Sense::click());
                let active = match idx {
                    2 => self.mode == Mode::Code,
                    3 => self.mode == Mode::Design,
                    4 => self.show_files && self.right_tab == 3,
                    6 => self.show_files && self.right_tab == 2,
                    7 => self.panel_is_floating("ap_elements"),
                    8 => self.show_dom && self.bottom_tab == 1,
                    9 => self.panel_is_floating("live_built"),
                    11 => self.show_dom && self.bottom_tab == 0,
                    12 => self.show_files && self.right_tab == 0,
                    14 => self.panel_is_floating("remote"),
                    _ => false,
                };
                if resp.hovered() {
                    theme::raised(
                        ui.painter(),
                        r,
                        4,
                        Color32::from_rgb(0x43, 0x47, 0x4e),
                        Color32::from_rgb(0x1f, 0x21, 0x25),
                        70,
                    );
                }
                if active {
                    theme::raised(
                        ui.painter(),
                        r,
                        4,
                        Color32::from_rgb(0x35, 0x42, 0x4f),
                        Color32::from_rgb(0x22, 0x2e, 0x39),
                        80,
                    );
                    ui.painter().rect_filled(
                        Rect::from_min_size(
                            Pos2::new(rect.left() + 1.0, r.top() + 5.0),
                            Vec2::new(2.0, 24.0),
                        ),
                        1,
                        theme::ACCENT,
                    );
                }
                paint_icon(
                    ui.painter(),
                    r.shrink(9.0),
                    kind,
                    if active {
                        Color32::WHITE
                    } else {
                        theme::TEXT_DIM
                    },
                );
                if resp.clicked() {
                    match idx {
                        0 => {
                            self.d = crate::DialogBufs::default();
                            self.dialog = crate::Dialog::NewDocument;
                        }
                        1 => {
                            self.mode = match self.mode {
                                Mode::Code => Mode::Split,
                                Mode::Split => Mode::SplitH,
                                Mode::SplitH => Mode::Design,
                                Mode::Design => Mode::Code,
                            };
                            self.toast(match self.mode {
                                Mode::Code => "Code view",
                                Mode::Split => "Split vertically",
                                Mode::SplitH => "Split horizontally",
                                Mode::Design => "Design view",
                            });
                        }
                        2 => self.mode = Mode::Code,
                        3 => self.mode = Mode::Design,
                        4 => {
                            self.right_tab = 3;
                            self.show_files = true;
                        }
                        5 => {
                            self.mode = Mode::Design;
                            self.toast("Targeted inspect: click an element in the live view");
                        }
                        6 => {
                            self.right_tab = 2;
                            self.show_files = true;
                        }
                        7 => self.float_panel("ap_elements"),
                        8 => {
                            self.bottom_tab = 1;
                            self.show_dom = true;
                        }
                        9 => self.float_panel("live_built"),
                        10 => self.insert_snippet("Comment"),
                        11 => {
                            self.bottom_tab = 0;
                            self.show_dom = true;
                        }
                        12 => {
                            self.right_tab = 0;
                            self.show_files = true;
                        }
                        13 => self.find_open = true,
                        14 => self.float_panel("remote"),
                        15 => self.dialog = crate::Dialog::AiAssistant,
                        16 => self.dialog = crate::Dialog::Git,
                        17 => self.insert_snippet("Table"),
                        _ => {}
                    }
                }
                resp.on_hover_text(tip);
                y += 36.0;
            }
        }

        // Help pinned to the bottom.
        let hr = Rect::from_min_size(
            Pos2::new(rect.left() + 5.0, rect.bottom() - 44.0),
            Vec2::new(34.0, 34.0),
        );
        let resp = ui.interact(hr, Id::new("dw_rail_help"), Sense::click());
        if resp.hovered() {
            ui.painter()
                .rect_filled(hr, 3, Color32::from_rgb(0x3a, 0x3a, 0x3a));
        }
        paint_icon(
            ui.painter(),
            hr.shrink(9.0),
            IconKind::Help,
            theme::TEXT_DIM,
        );
        if resp.clicked() {
            self.about = true;
        }
        resp.on_hover_text("About WebCraft");
    }

    pub fn status_bar(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect();
        let p = ui.painter().clone();
        theme::vgrad(
            &p,
            rect,
            Color32::from_rgb(0x2b, 0x2d, 0x32),
            Color32::from_rgb(0x37, 0x3a, 0x40),
        );
        p.line_segment(
            [rect.left_top(), rect.right_top()],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 16)),
        );
        p.line_segment(
            [
                Pos2::new(rect.left(), rect.top() + 1.0),
                Pos2::new(rect.right(), rect.top() + 1.0),
            ],
            Stroke::new(1.0, theme::BORDER),
        );

        if self.screen == crate::Screen::Welcome {
            p.circle_filled(
                Pos2::new(rect.left() + 16.0, rect.center().y),
                3.0,
                Color32::from_rgb(0x5f, 0xc0, 0x54),
            );
            let count = self.files.iter().filter(|f| !f.dir).count();
            p.text(
                Pos2::new(rect.left() + 25.0, rect.center().y),
                Align2::LEFT_CENTER,
                format!("{count} files in the workspace"),
                FontId::proportional(10.0),
                theme::TEXT_DIM,
            );
            p.text(
                Pos2::new(rect.right() - 12.0, rect.center().y),
                Align2::RIGHT_CENTER,
                "Rust engine · DOM ready",
                FontId::proportional(10.0),
                theme::TEXT_FAINT,
            );
            return;
        }

        let chip = Rect::from_center_size(
            Pos2::new(rect.left() + 20.0, rect.center().y),
            Vec2::new(24.0, 15.0),
        );
        p.rect_filled(chip, 2, theme::ACCENT_SOFT);
        p.text(
            chip.center(),
            Align2::CENTER_CENTER,
            "</>",
            FontId::monospace(8.0),
            Color32::from_rgb(0x9d, 0xc4, 0xe4),
        );

        // Breadcrumb trail: each clickable crumb selects that ancestor.
        let chain = self
            .selected
            .map(|id| self.node_chain(id))
            .unwrap_or_default();
        let keep: Vec<usize> = if chain.len() > 4 {
            chain[chain.len() - 4..].to_vec()
        } else {
            chain
        };
        let crumb_font = FontId::proportional(10.0);
        // Keep the breadcrumb trail clear of the right-hand readouts. The
        // cluster on the right is drawn from the window edge inward, so give
        // it a fixed reservation and clip the trail instead of letting the
        // two collide on narrow windows.
        let compact_status = rect.width() < 760.0;
        let right_reserve = if compact_status { 286.0 } else { 384.0 };
        let crumb_limit = (rect.right() - right_reserve).max(chip.right() + 8.0);
        let mut x = chip.right() + 8.0;
        if keep.is_empty() {
            p.text(
                Pos2::new(x, rect.center().y),
                Align2::LEFT_CENTER,
                "No selection",
                crumb_font.clone(),
                theme::TEXT_DIM,
            );
            x += 90.0;
        } else {
            for (i, id) in keep.iter().enumerate() {
                let label = self.node_label(*id);
                let w = label.chars().count() as f32 * 5.4 + 10.0;
                if x + w + 8.0 > crumb_limit {
                    p.text(
                        Pos2::new(x, rect.center().y),
                        Align2::LEFT_CENTER,
                        "…",
                        crumb_font.clone(),
                        theme::TEXT_FAINT,
                    );
                    break;
                }
                let r =
                    Rect::from_min_size(Pos2::new(x, rect.center().y - 9.0), Vec2::new(w, 18.0));
                let last = i == keep.len() - 1;
                let resp = ui.interact(r, Id::new(("dw_crumb", i, *id)), Sense::click());
                if resp.hovered() {
                    p.rect_filled(r, 2, theme::HOVER_ROW);
                }
                p.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    label,
                    crumb_font.clone(),
                    if last { theme::TEXT } else { theme::TEXT_FAINT },
                );
                if resp.clicked() {
                    self.select_node(*id, true);
                }
                x += w + 2.0;
                if !last {
                    p.text(
                        Pos2::new(x + 1.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        "›",
                        crumb_font.clone(),
                        theme::TEXT_FAINT,
                    );
                    x += 13.0;
                }
            }
        }

        if !self.dom_errors.is_empty() {
            let msg = format!("⚠ {}", self.dom_errors.len());
            let w = msg.chars().count() as f32 * 6.0 + 12.0;
            if x + 4.0 + w > crumb_limit {
                x = crumb_limit;
            } else {
                let r = Rect::from_min_size(
                    Pos2::new(x + 4.0, rect.center().y - 9.0),
                    Vec2::new(w, 18.0),
                );
                let resp = ui.interact(r, Id::new("dw_lint_badge"), Sense::click());
                if resp.hovered() {
                    p.rect_filled(r, 2, theme::HOVER_ROW);
                }
                p.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    msg,
                    FontId::proportional(10.0),
                    Color32::from_rgb(0xd8, 0xb4, 0x5d),
                );
                if resp.clicked() {
                    self.run_lint();
                }
                resp.on_hover_text("Open the markup check (lint) for this document");
            }
        }

        let mut x = rect.right() - 11.0;
        // The reference status bar ends with: language, page size, INS, zoom and
        // the validate button. Draw that cluster from the right edge inward.
        let validate =
            Rect::from_center_size(Pos2::new(x - 8.0, rect.center().y), Vec2::new(18.0, 18.0));
        let vresp = ui.interact(validate, Id::new("dw_status_validate"), Sense::click());
        if vresp.hovered() {
            p.rect_filled(validate, 2, theme::HOVER_ROW);
        }
        // Small page-with-a-tick glyph.
        let page = Rect::from_center_size(validate.center(), Vec2::new(9.0, 12.0));
        p.rect_stroke(
            page,
            1,
            Stroke::new(
                1.0,
                if vresp.hovered() {
                    theme::TEXT
                } else {
                    theme::TEXT_DIM
                },
            ),
            egui::StrokeKind::Inside,
        );
        p.line_segment(
            [
                Pos2::new(page.left() + 2.0, page.center().y),
                Pos2::new(page.center().x, page.bottom() - 3.0),
            ],
            Stroke::new(1.0, Color32::from_rgb(0x7a, 0xc0, 0x6a)),
        );
        p.line_segment(
            [
                Pos2::new(page.center().x, page.bottom() - 3.0),
                Pos2::new(page.right() - 1.0, page.top() + 3.0),
            ],
            Stroke::new(1.0, Color32::from_rgb(0x7a, 0xc0, 0x6a)),
        );
        if vresp.clicked() {
            self.run_lint();
        }
        vresp.on_hover_text("Validate the current document's markup");

        x = validate.left() - 8.0;
        let zoom = format!("{:.0}%", self.preview_scale * 100.0);
        let zoom_r = Rect::from_min_size(
            Pos2::new(x - 44.0, rect.center().y - 8.0),
            Vec2::new(44.0, 16.0),
        );
        let zresp = ui.interact(zoom_r, Id::new("dw_status_zoom"), Sense::click());
        p.text(
            Pos2::new(zoom_r.right() - 2.0, zoom_r.center().y),
            Align2::RIGHT_CENTER,
            if (self.preview_scale - 1.0).abs() < 0.005 {
                "1:1".to_string()
            } else {
                zoom
            },
            FontId::proportional(10.0),
            if zresp.hovered() {
                theme::TEXT
            } else {
                theme::TEXT_DIM
            },
        );
        if zresp.clicked() {
            self.preview_scale = 1.0;
        }
        zresp.on_hover_text("Reset the live view to 100%");

        x = zoom_r.left() - 10.0;
        p.text(
            Pos2::new(x, rect.center().y),
            Align2::RIGHT_CENTER,
            "INS",
            FontId::proportional(10.0),
            theme::TEXT,
        );
        // Underline marks insert mode as active, like the captured status bar.
        p.line_segment(
            [
                Pos2::new(x - 17.0, rect.center().y + 6.0),
                Pos2::new(x, rect.center().y + 6.0),
            ],
            Stroke::new(1.0, theme::TEXT_DIM),
        );

        x -= 34.0;
        let size_r = Rect::from_min_size(
            Pos2::new(x - 92.0, rect.center().y - 8.0),
            Vec2::new(92.0, 16.0),
        );
        p.rect_stroke(
            size_r,
            2,
            Stroke::new(1.0, theme::BORDER_SOFT),
            egui::StrokeKind::Inside,
        );
        p.text(
            Pos2::new(size_r.left() + 5.0, size_r.center().y),
            Align2::LEFT_CENTER,
            format!("{:.0} x {:.0}", self.preview_page.0, self.preview_page.1),
            FontId::proportional(10.0),
            theme::TEXT_DIM,
        );
        p.text(
            Pos2::new(size_r.right() - 6.0, size_r.center().y),
            Align2::RIGHT_CENTER,
            "v",
            FontId::proportional(8.0),
            theme::TEXT_DIM,
        );

        x = size_r.left() - 6.0;
        let lang_name = self
            .tabs
            .get(self.active)
            .map(|t| {
                let ext = t
                    .name
                    .rsplit('.')
                    .next()
                    .unwrap_or("html")
                    .to_ascii_lowercase();
                match ext.as_str() {
                    "php" | "php3" | "php4" | "php5" | "phtml" => "PHP",
                    "jsp" => "JSP",
                    "asp" | "aspx" => "ASP",
                    "cfm" | "cfml" => "CFML",
                    "shtml" | "shtm" => "SSI",
                    "cgi" | "pl" => "CGI",
                    "css" => "CSS",
                    "js" | "mjs" | "ts" | "jsx" | "tsx" => "JS",
                    "json" => "JSON",
                    "xml" => "XML",
                    "svg" => "SVG",
                    _ => "HTML",
                }
            })
            .unwrap_or("HTML");
        let lang_r = Rect::from_min_size(
            Pos2::new(x - 60.0, rect.center().y - 8.0),
            Vec2::new(60.0, 16.0),
        );
        p.rect_stroke(
            lang_r,
            2,
            Stroke::new(1.0, theme::BORDER_SOFT),
            egui::StrokeKind::Inside,
        );
        p.text(
            Pos2::new(lang_r.left() + 6.0, lang_r.center().y),
            Align2::LEFT_CENTER,
            lang_name,
            FontId::proportional(10.0),
            theme::TEXT_DIM,
        );
        p.text(
            Pos2::new(lang_r.right() - 6.0, lang_r.center().y),
            Align2::RIGHT_CENTER,
            "v",
            FontId::proportional(8.0),
            theme::TEXT_DIM,
        );

        // Cursor line/column and encoding, ported from the recent web build so
        // the status bar answers "where am I?" without opening another panel.
        // Design view has no caret, so the reference leaves them out there.
        if !self.tabs.is_empty() && !compact_status && self.mode != Mode::Design {
            let mut cx = lang_r.left() - 12.0;
            let caret_text = format!("Ln {}, Col {}", self.caret.0.max(1), self.caret.1.max(1));
            p.text(
                Pos2::new(cx, rect.center().y),
                Align2::RIGHT_CENTER,
                &caret_text,
                FontId::proportional(10.0),
                theme::TEXT_DIM,
            );
            cx -= caret_text.chars().count() as f32 * 5.3 + 14.0;
            p.text(
                Pos2::new(cx, rect.center().y),
                Align2::RIGHT_CENTER,
                "UTF-8",
                FontId::proportional(10.0),
                theme::TEXT_FAINT,
            );
        }
    }

    pub fn about_window(&mut self, ctx: &Context) {
        if !self.about {
            return;
        }
        let mut open = self.about;
        egui::Window::new("About WebCraft")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .min_width(470.0)
            .show(ctx, |ui| {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::new(34.0, 34.0), Sense::hover());
                    theme::brand_mark(ui.painter(), r, 6.0, 18.0, self.logo.as_ref());
                    ui.vertical(|ui| {
                        ui.label(RichText::new("WebCraft").size(15.0).color(theme::TEXT));
                        ui.label(
                            RichText::new("Native Rust visual authoring workspace")
                                .size(10.5)
                                .color(theme::TEXT_DIM),
                        );
                    });
                });
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(8.0);
                ui.label(
                    RichText::new(
                        "One Rust engine parses the document, builds the DOM and lays out the live \
                         view. The source editor and the canvas share the same byte offsets, so a \
                         click in either direction selects the exact same element.",
                    )
                    .size(11.5)
                    .color(theme::TEXT_DIM),
                );
                ui.add_space(10.0);
                egui::Grid::new("dw_about_keys")
                    .num_columns(2)
                    .spacing([22.0, 4.0])
                    .show(ui, |ui| {
                        for (k, v) in [
                            ("Ctrl+O", "Open a site folder"),
                            ("Ctrl+Shift+O", "Open a single file"),
                            ("Ctrl+S", "Save the active document"),
                            ("Ctrl+F / F3", "Find / find next"),
                            ("Ctrl+1 / 2 / 3", "Code, split or design view"),
                            ("Ctrl+W", "Close the active tab"),
                        ] {
                            ui.label(RichText::new(k).monospace().size(10.5).color(theme::TEXT));
                            ui.label(RichText::new(v).size(10.5).color(theme::TEXT_DIM));
                            ui.end_row();
                        }
                    });
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Sample site. No Adobe assets or trademarks included.")
                            .size(9.5)
                            .color(theme::TEXT_FAINT),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            self.about = false;
                        }
                    });
                });
            });
        if !open {
            self.about = false;
        }
    }

    pub fn toast_overlay(&mut self, ctx: &Context) {
        let Some((msg, _)) = self.toast.clone() else {
            return;
        };
        egui::Area::new(Id::new("dw_toast"))
            .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -38.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(Color32::from_rgb(0x2b, 0x33, 0x2b))
                    .stroke(Stroke::new(1.0, Color32::from_rgb(0x4a, 0x5c, 0x46)))
                    .corner_radius(4)
                    .inner_margin(Margin::symmetric(12, 7))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (r, _) =
                                ui.allocate_exact_size(Vec2::new(12.0, 12.0), Sense::hover());
                            ui.painter().circle_filled(
                                r.center(),
                                4.0,
                                Color32::from_rgb(0x63, 0xc2, 0x55),
                            );
                            ui.label(RichText::new(msg).size(10.5).color(theme::TEXT));
                        });
                    });
            });
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum IconKind {
    Files,
    Tree,
    Braces,
    Find,
    Help,
    Live,
    Grid,
    Gear,
    GearArrows,
    Insert,
    Layers,
    Image,
    Server,
    Compare,
    NewFile,
    Ai,
    Git,
    Switch,
    Code,
    Target,
    Comment,
    Table,
}

fn paint_icon(p: &egui::Painter, r: Rect, kind: IconKind, color: Color32) {
    let s = Stroke::new(1.2, color);
    let c = r.center();
    match kind {
        IconKind::Files => {
            let a = Rect::from_center_size(Pos2::new(c.x - 2.0, c.y - 1.0), Vec2::new(11.0, 14.0));
            let b = Rect::from_center_size(Pos2::new(c.x + 3.0, c.y + 2.0), Vec2::new(11.0, 14.0));
            p.rect_stroke(b, 1, s, StrokeKind::Inside);
            p.rect_filled(a, 1, theme::PANEL_ALT);
            p.rect_stroke(a, 1, s, StrokeKind::Inside);
            p.line_segment(
                [
                    Pos2::new(a.left() + 3.0, a.center().y - 2.0),
                    Pos2::new(a.right() - 3.0, a.center().y - 2.0),
                ],
                Stroke::new(1.0, color),
            );
            p.line_segment(
                [
                    Pos2::new(a.left() + 3.0, a.center().y + 2.0),
                    Pos2::new(a.right() - 3.0, a.center().y + 2.0),
                ],
                Stroke::new(1.0, color),
            );
        }
        IconKind::Tree => {
            p.line_segment(
                [
                    Pos2::new(c.x - 6.0, c.y - 7.0),
                    Pos2::new(c.x - 6.0, c.y + 7.0),
                ],
                s,
            );
            for y in [-5.0, 0.0, 5.0] {
                p.line_segment(
                    [Pos2::new(c.x - 6.0, c.y + y), Pos2::new(c.x - 1.0, c.y + y)],
                    s,
                );
                p.rect_filled(
                    Rect::from_center_size(Pos2::new(c.x + 3.0, c.y + y), Vec2::new(7.0, 3.0)),
                    1,
                    color,
                );
            }
        }
        IconKind::Braces => {
            p.text(
                c,
                Align2::CENTER_CENTER,
                "{ }",
                FontId::monospace(11.0),
                color,
            );
        }
        IconKind::Find => {
            p.circle_stroke(Pos2::new(c.x - 1.0, c.y - 1.0), 5.0, s);
            p.line_segment(
                [
                    Pos2::new(c.x + 3.0, c.y + 3.0),
                    Pos2::new(c.x + 7.0, c.y + 7.0),
                ],
                Stroke::new(1.5, color),
            );
        }
        IconKind::Help => {
            p.text(
                c,
                Align2::CENTER_CENTER,
                "?",
                FontId::proportional(13.0),
                color,
            );
        }
        IconKind::Live => {
            p.circle_stroke(c, 5.5, s);
            p.circle_filled(c, 2.4, Color32::from_rgb(0x63, 0xc2, 0x55));
        }
        IconKind::Grid => {
            for dx in [-5.0, 1.0] {
                for dy in [-5.0, 1.0] {
                    p.rect_stroke(
                        Rect::from_min_size(Pos2::new(c.x + dx, c.y + dy), Vec2::splat(4.5)),
                        0,
                        Stroke::new(1.0, color),
                        StrokeKind::Inside,
                    );
                }
            }
        }
        IconKind::Gear => {
            p.circle_stroke(c, 4.6, s);
            for i in 0..8 {
                let angle = i as f32 * std::f32::consts::PI / 4.0;
                let dir = Vec2::new(angle.cos(), angle.sin());
                p.line_segment([c + dir * 5.6, c + dir * 8.0], s);
            }
            p.circle_filled(c, 1.5, color);
        }
        IconKind::GearArrows => {
            // The reference's workspace glyph: a small gear followed by two
            // opposing arrows, drawn as strokes so it stays crisp.
            let gear = Pos2::new(c.x - 3.0, c.y);
            p.circle_stroke(gear, 4.2, Stroke::new(1.1, color));
            for i in 0..8 {
                let angle = i as f32 * std::f32::consts::PI / 4.0;
                let dir = Vec2::new(angle.cos(), angle.sin());
                p.line_segment(
                    [gear + dir * 5.0, gear + dir * 6.8],
                    Stroke::new(1.0, color),
                );
            }
            p.circle_filled(gear, 1.3, color);
            let ax = c.x + 5.0;
            for (dy, right) in [(-3.0, true), (3.0, false)] {
                let y = c.y + dy;
                p.line_segment(
                    [Pos2::new(ax - 3.0, y), Pos2::new(ax + 3.0, y)],
                    Stroke::new(1.0, color),
                );
                let tip = if right { ax + 5.0 } else { ax - 5.0 };
                let back = if right { ax + 2.0 } else { ax - 2.0 };
                p.line_segment(
                    [Pos2::new(tip, y), Pos2::new(back, y - 2.2)],
                    Stroke::new(1.0, color),
                );
                p.line_segment(
                    [Pos2::new(tip, y), Pos2::new(back, y + 2.2)],
                    Stroke::new(1.0, color),
                );
            }
        }
        IconKind::Insert => {
            p.rect_stroke(r, 2, s, StrokeKind::Inside);
            p.line_segment([Pos2::new(c.x, c.y - 5.0), Pos2::new(c.x, c.y + 5.0)], s);
            p.line_segment([Pos2::new(c.x - 5.0, c.y), Pos2::new(c.x + 5.0, c.y)], s);
        }
        IconKind::Layers => {
            for (i, w) in [13.0, 9.5, 6.0].into_iter().enumerate() {
                let y = c.y - 5.0 + i as f32 * 5.0;
                p.line_segment(
                    [Pos2::new(c.x - w / 2.0, y), Pos2::new(c.x + w / 2.0, y)],
                    s,
                );
            }
        }
        IconKind::Image => {
            let outer = r.shrink(1.0);
            p.rect_stroke(outer, 2, s, StrokeKind::Inside);
            p.circle_filled(Pos2::new(outer.left() + 4.2, outer.top() + 4.2), 1.6, color);
            p.line_segment(
                [
                    Pos2::new(outer.left() + 1.5, outer.bottom() - 2.5),
                    Pos2::new(outer.center().x, outer.center().y),
                ],
                s,
            );
            p.line_segment(
                [
                    Pos2::new(outer.center().x, outer.center().y),
                    Pos2::new(outer.left() + 8.0, outer.bottom() - 4.5),
                ],
                s,
            );
            p.line_segment(
                [
                    Pos2::new(outer.left() + 8.0, outer.bottom() - 4.5),
                    Pos2::new(outer.right() - 1.5, outer.bottom() - 1.5),
                ],
                s,
            );
        }
        IconKind::Server => {
            for dy in [-5.5, 0.5] {
                let b = Rect::from_center_size(Pos2::new(c.x, c.y + dy), Vec2::new(13.0, 6.0));
                p.rect_stroke(b, 1, s, StrokeKind::Inside);
                p.circle_filled(Pos2::new(b.right() - 3.0, b.center().y), 1.0, color);
            }
        }
        IconKind::Compare => {
            let a = Rect::from_center_size(Pos2::new(c.x - 4.5, c.y), Vec2::new(7.5, 11.0));
            let b = Rect::from_center_size(Pos2::new(c.x + 4.5, c.y), Vec2::new(7.5, 11.0));
            p.rect_stroke(a, 1, s, StrokeKind::Inside);
            p.rect_stroke(b, 1, s, StrokeKind::Inside);
        }
        IconKind::NewFile => {
            let page = Rect::from_center_size(Pos2::new(c.x, c.y), Vec2::new(10.0, 12.5));
            p.rect_stroke(page, 1, s, StrokeKind::Inside);
            p.line_segment(
                [
                    Pos2::new(page.left() + 2.5, c.y - 2.0),
                    Pos2::new(page.right() - 2.5, c.y - 2.0),
                ],
                Stroke::new(1.0, color),
            );
            p.line_segment(
                [
                    Pos2::new(page.left() + 2.5, c.y + 1.5),
                    Pos2::new(page.right() - 2.5, c.y + 1.5),
                ],
                Stroke::new(1.0, color),
            );
        }
        IconKind::Ai => {
            // Four-point spark.
            p.line_segment([Pos2::new(c.x, c.y - 8.0), Pos2::new(c.x, c.y + 8.0)], s);
            p.line_segment([Pos2::new(c.x - 8.0, c.y), Pos2::new(c.x + 8.0, c.y)], s);
            p.line_segment(
                [
                    Pos2::new(c.x - 4.5, c.y - 4.5),
                    Pos2::new(c.x + 4.5, c.y + 4.5),
                ],
                Stroke::new(1.0, color),
            );
            p.line_segment(
                [
                    Pos2::new(c.x + 4.5, c.y - 4.5),
                    Pos2::new(c.x - 4.5, c.y + 4.5),
                ],
                Stroke::new(1.0, color),
            );
        }
        IconKind::Git => {
            p.circle_stroke(Pos2::new(c.x - 4.5, c.y - 4.5), 2.4, s);
            p.circle_stroke(Pos2::new(c.x - 4.5, c.y + 4.5), 2.4, s);
            p.circle_stroke(Pos2::new(c.x + 5.0, c.y), 2.4, s);
            p.line_segment(
                [
                    Pos2::new(c.x - 4.5, c.y - 2.1),
                    Pos2::new(c.x - 4.5, c.y + 2.1),
                ],
                s,
            );
            p.line_segment(
                [
                    Pos2::new(c.x - 4.5, c.y - 4.5),
                    Pos2::new(c.x + 2.6, c.y - 1.0),
                ],
                s,
            );
        }
        IconKind::Switch => {
            // Two arrows crossing: up on the left, down on the right.
            p.line_segment(
                [
                    Pos2::new(c.x - 4.0, c.y + 6.0),
                    Pos2::new(c.x - 4.0, c.y - 6.0),
                ],
                s,
            );
            p.line_segment(
                [
                    Pos2::new(c.x - 7.0, c.y - 3.0),
                    Pos2::new(c.x - 4.0, c.y - 6.5),
                ],
                s,
            );
            p.line_segment(
                [
                    Pos2::new(c.x - 1.0, c.y - 3.0),
                    Pos2::new(c.x - 4.0, c.y - 6.5),
                ],
                s,
            );
            p.line_segment(
                [
                    Pos2::new(c.x + 4.0, c.y - 6.0),
                    Pos2::new(c.x + 4.0, c.y + 6.0),
                ],
                s,
            );
            p.line_segment(
                [
                    Pos2::new(c.x + 1.0, c.y + 3.0),
                    Pos2::new(c.x + 4.0, c.y + 6.5),
                ],
                s,
            );
            p.line_segment(
                [
                    Pos2::new(c.x + 7.0, c.y + 3.0),
                    Pos2::new(c.x + 4.0, c.y + 6.5),
                ],
                s,
            );
        }
        IconKind::Code => {
            p.text(
                c,
                Align2::CENTER_CENTER,
                "</>",
                FontId::monospace(9.5),
                color,
            );
        }
        IconKind::Target => {
            p.circle_stroke(c, 6.0, s);
            p.circle_stroke(c, 1.6, s);
            for (dx, dy) in [(0.0, -1.0), (0.0, 1.0), (-1.0, 0.0), (1.0, 0.0)] {
                p.line_segment(
                    [
                        Pos2::new(c.x + dx * 6.0, c.y + dy * 6.0),
                        Pos2::new(c.x + dx * 8.5, c.y + dy * 8.5),
                    ],
                    s,
                );
            }
        }
        IconKind::Comment => {
            let b = Rect::from_center_size(Pos2::new(c.x, c.y - 1.0), Vec2::new(15.0, 11.0));
            p.rect_stroke(b, 2, s, StrokeKind::Inside);
            p.line_segment(
                [
                    Pos2::new(b.left() + 4.0, b.bottom()),
                    Pos2::new(b.left() + 4.0, b.bottom() + 3.5),
                ],
                s,
            );
            p.line_segment(
                [
                    Pos2::new(b.left() + 4.0, b.bottom() + 3.5),
                    Pos2::new(b.left() + 7.0, b.bottom()),
                ],
                s,
            );
            for dy in [-2.0, 1.5] {
                p.line_segment(
                    [
                        Pos2::new(b.left() + 3.0, c.y + dy - 0.5),
                        Pos2::new(b.right() - 3.0, c.y + dy - 0.5),
                    ],
                    Stroke::new(1.0, color),
                );
            }
        }
        IconKind::Table => {
            let b = Rect::from_center_size(c, Vec2::new(15.0, 13.0));
            p.rect_stroke(b, 1, s, StrokeKind::Inside);
            for i in 1..3 {
                let x = b.left() + b.width() * i as f32 / 3.0;
                p.line_segment(
                    [Pos2::new(x, b.top()), Pos2::new(x, b.bottom())],
                    Stroke::new(1.0, color),
                );
                let y = b.top() + b.height() * i as f32 / 3.0;
                p.line_segment(
                    [Pos2::new(b.left(), y), Pos2::new(b.right(), y)],
                    Stroke::new(1.0, color),
                );
            }
        }
    }
}
