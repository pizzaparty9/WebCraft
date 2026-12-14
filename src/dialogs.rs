//! Modal dialogs for the native workspace. Each dialog is a small egui
//! window; all of them mirror the dialogs of the test website, including the
//! simulated deploy/Git tools and the AI Assistant.

use std::path::PathBuf;

use eframe::egui::{
    self, Align2, Color32, ComboBox, Context, FontId, Layout, Margin, RichText, ScrollArea, Sense,
    Stroke, StrokeKind, Ui, Vec2,
};

use crate::ftp::RemoteNode;
use crate::{App, Dialog, Mode, attr, theme};

const OK_GREEN: Color32 = Color32::from_rgb(0x63, 0xc2, 0x55);
const WARN_AMBER: Color32 = Color32::from_rgb(0xd8, 0xb4, 0x5d);
const ERR_RED: Color32 = Color32::from_rgb(0xd8, 0x6a, 0x5a);
const INFO_BLUE: Color32 = Color32::from_rgb(0x6f, 0xb4, 0xe8);

/// The model choice used by the AI Assistant, AI Provider Settings and AI
/// Chat: a drop down filled from the server's own list, a Refresh button and
/// a plain text box for any model name the list does not show.
///
/// Returns true when the name changed, so the caller can save the settings.
pub(crate) fn model_picker(
    ui: &mut Ui,
    ai: &mut crate::ai::AiState,
    provider: u8,
    id: &str,
) -> bool {
    if provider == 0 {
        ui.label(
            RichText::new("The offline demo uses its built-in generator — no model to choose.")
                .size(9.0)
                .color(theme::TEXT_FAINT),
        );
        return false;
    }
    let old = if provider == 2 {
        ai.remote_model.clone()
    } else {
        ai.ollama_model.clone()
    };
    let mut current = old.clone();
    let models = ai.models_for(provider).to_vec();

    ui.horizontal(|ui| {
        ui.label(RichText::new("Model").size(9.5).color(theme::TEXT_DIM));
        ComboBox::from_id_salt(("wc_ai_model", provider, id))
            .selected_text(
                RichText::new(if current.trim().is_empty() {
                    "Choose a model".to_string()
                } else {
                    current.clone()
                })
                .size(10.0),
            )
            .width(238.0)
            .show_ui(ui, |ui| {
                if models.is_empty() {
                    ui.label(
                        RichText::new("No models listed yet — press Refresh.")
                            .size(9.0)
                            .color(theme::TEXT_FAINT),
                    );
                }
                for model in &models {
                    ui.selectable_value(&mut current, model.clone(), model.as_str());
                }
            });
        if ui
            .add(egui::Button::new(RichText::new("Refresh").size(9.5)))
            .on_hover_text("Ask the server which models it offers")
            .clicked()
        {
            ai.refresh_models_for(provider);
        }
        if ai.model_pending.is_some() {
            ui.spinner();
        }
    });

    ui.horizontal(|ui| {
        ui.label(RichText::new("or type").size(9.0).color(theme::TEXT_FAINT));
        ui.add(
            egui::TextEdit::singleline(&mut current)
                .hint_text("model name")
                .desired_width(238.0)
                .font(FontId::monospace(10.5)),
        )
        .on_hover_text("Any model name the server offers, even one not listed here");
    });

    if ai.model_pending.is_some() {
        ui.label(
            RichText::new("Reading the model list from the server…")
                .size(8.5)
                .color(theme::TEXT_FAINT),
        );
    } else if ai.model_note_for == provider && !ai.model_note.is_empty() {
        ui.label(
            RichText::new(&ai.model_note)
                .size(8.5)
                .color(theme::TEXT_FAINT),
        );
    }

    if current != old {
        if provider == 2 {
            ai.remote_model = current;
        } else {
            ai.ollama_model = current;
        }
        true
    } else {
        false
    }
}

/// How long the model may stay silent before a request gives up. Slow local
/// models need much more than the old five minutes, so 30 minutes is the
/// default and the choice is saved.
pub(crate) fn wait_picker(ui: &mut Ui, ai: &mut crate::ai::AiState, id: &str) -> bool {
    let old = ai.timeout_secs;
    let mut current = old;
    ui.horizontal(|ui| {
        ui.label(RichText::new("Wait up to").size(9.5).color(theme::TEXT_DIM));
        ComboBox::from_id_salt(("wc_ai_wait", id))
            .selected_text(RichText::new(crate::ai::wait_words(current)).size(10.0))
            .width(94.0)
            .show_ui(ui, |ui| {
                for minutes in [5u64, 10, 15, 30, 60, 120, 240] {
                    let secs = minutes * 60;
                    ui.selectable_value(
                        &mut current,
                        secs,
                        RichText::new(crate::ai::wait_words(secs)).size(10.0),
                    );
                }
            });
        ui.label(
            RichText::new("of silence")
                .size(8.5)
                .color(theme::TEXT_FAINT),
        );
    });
    if current != old {
        ai.timeout_secs = current;
        true
    } else {
        false
    }
}

/// Ask the model for its reasoning as well as its answer. Models without a
/// thinking mode simply skip it.
pub(crate) fn thinking_toggle(ui: &mut Ui, ai: &mut crate::ai::AiState) -> bool {
    let old = ai.think;
    ui.checkbox(&mut ai.think, RichText::new("Show thinking").size(9.5))
        .on_hover_text("Stream the reasoning a thinking model writes before its answer");
    old != ai.think
}

/// The live read-out shared by the assistant and settings windows: the
/// model's reasoning and its answer, as they arrive.
fn ai_live_stream(ui: &mut Ui, ai: &crate::ai::AiState) {
    if ai.pending.is_none() {
        return;
    }
    ui.add_space(4.0);
    egui::Frame::NONE
        .fill(theme::PANEL_ALT)
        .inner_margin(Margin::symmetric(7, 5))
        .corner_radius(3.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spinner();
                let phase = match ai.live_phase {
                    1 => "Thinking",
                    2 => "Writing",
                    _ => "Waiting for the first token",
                };
                ui.label(
                    RichText::new(format!(
                        "{phase}… {} characters so far",
                        ai.live_text.chars().count() + ai.live_think.chars().count()
                    ))
                    .size(9.0)
                    .color(theme::TEXT_DIM),
                );
            });
            if !ai.live_think.is_empty() {
                ui.label(
                    RichText::new("THINKING")
                        .size(8.0)
                        .strong()
                        .color(theme::TEXT_FAINT),
                );
                ScrollArea::vertical()
                    .id_salt("dw_ai_build_think")
                    .max_height(90.0)
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(&ai.live_think)
                                    .monospace()
                                    .size(8.5)
                                    .color(theme::TEXT_DIM),
                            )
                            .wrap(),
                        );
                    });
            }
            if !ai.live_text.is_empty() {
                ScrollArea::vertical()
                    .id_salt("dw_ai_build_text")
                    .max_height(120.0)
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!("{} |", ai.live_text))
                                    .monospace()
                                    .size(9.0)
                                    .color(theme::TEXT),
                            )
                            .wrap(),
                        );
                    });
            }
        });
}

impl App {
    pub fn dialog_window(&mut self, ctx: &Context) {
        match self.dialog {
            Dialog::None => {}
            Dialog::NewDocument => self.dlg_new_document(ctx),
            Dialog::OpenDocument => self.dlg_open_document(ctx),
            Dialog::FindInFiles => self.dlg_find_in_files(ctx),
            Dialog::PageProperties => self.dlg_page_properties(ctx),
            Dialog::Lint => self.dlg_lint(ctx),
            Dialog::CheckLinks => self.dlg_check_links(ctx),
            Dialog::PutSite => self.dlg_put_site(ctx),
            Dialog::ManageSites => self.dlg_manage_sites(ctx),
            Dialog::Git => self.dlg_git(ctx),
            Dialog::RolloverImage => self.dlg_rollover(ctx),
            Dialog::PhotoshopImport => self.dlg_photoshop_import(ctx),
            Dialog::NewCssRule => self.dlg_new_css_rule(ctx),
            Dialog::Templates => self.dlg_templates(ctx),
            Dialog::BuildPlan => self.dlg_build_plan(ctx),
            Dialog::Preferences => self.dlg_preferences(ctx),
            Dialog::CustomizeWorkspace => self.dlg_customize(ctx),
            Dialog::CustomizeToolbar => self.dlg_customize_toolbar(ctx),
            Dialog::SaveWorkspace => self.dlg_save_workspace(ctx),
            Dialog::ManageWorkspaces => self.dlg_manage_workspaces(ctx),
            Dialog::DefineServers => self.dlg_define_servers(ctx),
            Dialog::ConnectServer => self.dlg_connect_server(ctx),
            Dialog::AiAssistant => self.dlg_ai_assistant(ctx),
            Dialog::AiBuildLocation => self.dlg_ai_build_location(ctx),
            Dialog::AiSettings => self.dlg_ai_settings(ctx),
            Dialog::Shortcuts => self.dlg_shortcuts(ctx),
            Dialog::QuickTag => self.dlg_quick_tag(ctx),
            Dialog::RenameFile => self.dlg_rename_file(ctx),
            Dialog::NewFile => self.dlg_new_file(ctx),
            Dialog::ImportSite => self.dlg_import_site(ctx),
            Dialog::InsertTable => self.dlg_insert_table(ctx),
            Dialog::FormBuilder => self.dlg_form_builder(ctx),
            Dialog::Snippet => self.dlg_snippet(ctx),
        }
    }

    // ---------------------------------------------------------- simple dialogs

    fn dlg_new_document(&mut self, ctx: &Context) {
        let mut open = true;
        egui::Window::new("New Document")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(720.0)
            .frame(
                theme::dialog_frame(ctx)
                    .fill(theme::CHROME)
                    .inner_margin(Margin::same(0)),
            )
            .show(ctx, |ui| {
                let body_top = ui.cursor().min;
                // Left rail: the three pages of the dialog.
                ui.horizontal_top(|ui| {
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.add_space(6.0);
                        ui.set_width(132.0);
                        for (i, label) in ["New Document", "Starter Templates", "Site Templates"]
                            .iter()
                            .enumerate()
                        {
                            let active = self.d.new_doc_tab == i as u8;
                            let (r, resp) =
                                ui.allocate_exact_size(Vec2::new(132.0, 40.0), Sense::click());
                            let p = ui.painter();
                            if active {
                                p.rect_filled(
                                    egui::Rect::from_min_max(
                                        egui::Pos2::new(body_top.x, r.top()),
                                        egui::Pos2::new(r.right() + 8.0, r.bottom()),
                                    ),
                                    0,
                                    theme::SELECT_ROW,
                                );
                            } else if resp.hovered() {
                                p.rect_filled(r, 0, theme::HOVER_ROW);
                            }
                            let icon = egui::Rect::from_center_size(
                                egui::Pos2::new(r.left() + 17.0, r.center().y),
                                Vec2::new(15.0, 17.0),
                            );
                            let ink = if active { theme::TEXT } else { theme::TEXT_DIM };
                            p.rect_stroke(icon, 1, Stroke::new(1.0, ink), StrokeKind::Inside);
                            match i {
                                0 => {
                                    for k in 0..3 {
                                        let y = icon.top() + 4.0 + k as f32 * 4.0;
                                        p.line_segment(
                                            [
                                                egui::Pos2::new(icon.left() + 4.0, y),
                                                egui::Pos2::new(icon.right() - 4.0, y),
                                            ],
                                            Stroke::new(1.0, ink),
                                        );
                                    }
                                }
                                1 => {
                                    p.line_segment(
                                        [
                                            egui::Pos2::new(icon.left() + 2.0, icon.top() + 6.0),
                                            egui::Pos2::new(icon.right() - 2.0, icon.top() + 6.0),
                                        ],
                                        Stroke::new(1.0, ink),
                                    );
                                    p.rect_filled(
                                        egui::Rect::from_min_size(
                                            egui::Pos2::new(icon.left() + 3.0, icon.top() + 9.0),
                                            Vec2::new(4.0, 4.0),
                                        ),
                                        0,
                                        ink,
                                    );
                                }
                                _ => {
                                    p.line_segment(
                                        [
                                            egui::Pos2::new(icon.left() + 4.0, icon.center().y),
                                            egui::Pos2::new(icon.right() - 4.0, icon.center().y),
                                        ],
                                        Stroke::new(1.0, ink),
                                    );
                                    p.line_segment(
                                        [
                                            egui::Pos2::new(icon.center().x, icon.top() + 4.0),
                                            egui::Pos2::new(icon.center().x, icon.bottom() - 4.0),
                                        ],
                                        Stroke::new(1.0, ink),
                                    );
                                }
                            }
                            p.text(
                                egui::Pos2::new(r.left() + 34.0, r.center().y),
                                Align2::LEFT_CENTER,
                                *label,
                                FontId::proportional(11.0),
                                ink,
                            );
                            if resp.clicked() {
                                self.d.new_doc_tab = i as u8;
                            }
                        }
                    });
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.add_space(8.0);
                        ui.set_width(556.0);
                        match self.d.new_doc_tab {
                            1 => self.newdoc_starters(ui),
                            2 => self.newdoc_site_templates(ui),
                            _ => self.newdoc_document(ui),
                        }
                    });
                    ui.add_space(8.0);
                });
                // A drawn rule instead of `ui.separator()`, which stretches an
                // auto-sized window to its available height.
                let body = ui.min_rect();
                ui.painter().line_segment(
                    [
                        egui::Pos2::new(body_top.x + 140.0, body_top.y),
                        egui::Pos2::new(body_top.x + 140.0, body.bottom().min(body_top.y + 420.0)),
                    ],
                    Stroke::new(1.0, theme::BORDER_SOFT),
                );
                ui.add_space(8.0);
                ui.separator();
                // Footer: Help / Preferences… on the left, Cancel / Create right.
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    let wide = Vec2::new(108.0, 23.0);
                    if ui
                        .add(egui::Button::new(RichText::new("Help").size(10.5)).min_size(wide))
                        .clicked()
                    {
                        self.dialog = Dialog::Shortcuts;
                    }
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Preferences…").size(10.5))
                                .min_size(wide),
                        )
                        .clicked()
                    {
                        self.dialog = Dialog::Preferences;
                    }
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(12.0);
                        let template_pick = self
                            .templates
                            .get(self.d.from_template_pick.max(0) as usize)
                            .cloned();
                        let can_create = self.d.new_doc_tab != 2 || template_pick.is_some();
                        let create = egui::Button::new(RichText::new("Create").strong().size(10.5))
                            .min_size(wide)
                            .stroke(Stroke::new(1.0, theme::TEXT));
                        if ui.add_enabled(can_create, create).clicked() {
                            match self.d.new_doc_tab {
                                1 => self.create_from_template(
                                    self.d.new_doc_folder,
                                    self.d.new_doc_page,
                                ),
                                2 => {
                                    let title = self.d.from_template_title.clone();
                                    if let Some(template) = template_pick {
                                        self.new_page_from_template(&template, &title);
                                    }
                                }
                                _ => {
                                    let (n, t, k) = (
                                        self.d.new_doc_name.clone(),
                                        self.d.new_doc_title.clone(),
                                        self.d.new_doc_kind,
                                    );
                                    self.create_document(&n, &t, k);
                                }
                            }
                            self.dialog = Dialog::None;
                        }
                        if ui
                            .add(
                                egui::Button::new(RichText::new("Cancel").size(10.5))
                                    .min_size(wide),
                            )
                            .clicked()
                        {
                            self.dialog = Dialog::None;
                        }
                    });
                });
                ui.add_space(9.0);
            });
        if !open {
            self.dialog = Dialog::None;
        }
    }

    /// New Document ▸ Document Type + Framework, with the name and title the
    /// created file gets.
    fn newdoc_document(&mut self, ui: &mut Ui) {
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(196.0);
                ui.label(
                    RichText::new("Document Type:")
                        .size(9.0)
                        .color(theme::TEXT_DIM),
                );
                ui.add_space(2.0);
                const TYPES: [(&str, &str); 12] = [
                    ("</>", "HTML"),
                    ("#", "CSS"),
                    ("L", "LESS"),
                    ("S", "SCSS"),
                    ("S", "Sass"),
                    ("JS", "JavaScript"),
                    ("{}", "JSON"),
                    ("PHP", "PHP"),
                    ("<>", "XML"),
                    ("<>", "SVG"),
                    ("</>", "HTML template"),
                    ("<?>", "PHP template"),
                ];
                for (i, (mark, name)) in TYPES.iter().enumerate() {
                    let active = crate::document_kind_for_type(i as u8) == self.d.new_doc_kind;
                    let (r, resp) =
                        ui.allocate_exact_size(Vec2::new(196.0, 23.0), egui::Sense::click());
                    let p = ui.painter();
                    if active {
                        p.rect_filled(r, 0, theme::SELECT_ROW);
                    } else if resp.hovered() {
                        p.rect_filled(r, 0, theme::HOVER_ROW);
                    }
                    let chip = egui::Rect::from_min_size(
                        egui::Pos2::new(r.left() + 6.0, r.center().y - 7.0),
                        Vec2::new(18.0, 14.0),
                    );
                    p.rect_filled(chip, 3.0, Color32::from_rgb(0x2f, 0x35, 0x3c));
                    p.text(
                        chip.center(),
                        Align2::CENTER_CENTER,
                        *mark,
                        FontId::monospace(6.8),
                        Color32::from_rgb(0xc7, 0xd3, 0xdc),
                    );
                    p.text(
                        egui::Pos2::new(r.left() + 32.0, r.center().y),
                        Align2::LEFT_CENTER,
                        *name,
                        FontId::proportional(11.0),
                        theme::TEXT,
                    );
                    if resp.clicked() {
                        self.d.new_doc_kind = crate::document_kind_for_type(i as u8);
                    }
                }
            });
            ui.add_space(16.0);
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("Framework:").size(9.0).color(theme::TEXT_DIM));
                // NONE / BOOTSTRAP read as flat tabs: the active one is white
                // with a short underline, and carries the help marker.
                ui.horizontal(|ui| {
                    for (i, name) in ["NONE", "BOOTSTRAP"].iter().enumerate() {
                        let active = self.d.new_doc_framework as usize == i;
                        let color = if active { theme::TEXT } else { theme::TEXT_DIM };
                        let resp = ui.add(
                            egui::Button::new(
                                RichText::new(*name).size(10.5).strong().color(color),
                            )
                            .frame(false),
                        );
                        if active {
                            let r = resp.rect;
                            ui.painter().line_segment(
                                [r.left_bottom(), r.right_bottom()],
                                Stroke::new(1.0, theme::TEXT),
                            );
                        }
                        if resp.clicked() {
                            self.d.new_doc_framework = i as u8;
                        }
                        ui.add_space(10.0);
                    }
                    let (ir, _) =
                        ui.allocate_exact_size(Vec2::new(12.0, 16.0), egui::Sense::hover());
                    ui.painter()
                        .circle_stroke(ir.center(), 5.0, Stroke::new(1.0, theme::TEXT_DIM));
                    ui.painter().text(
                        ir.center(),
                        Align2::CENTER_CENTER,
                        "i",
                        FontId::monospace(7.0),
                        theme::TEXT_DIM,
                    );
                });
                ui.add_space(6.0);
                if self.d.new_doc_framework == 1 {
                    egui::Frame::NONE
                        .fill(Color32::from_rgb(0x2b, 0x2b, 0x2b))
                        .inner_margin(Margin::symmetric(14, 12))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Bootstrap CSS:")
                                        .size(10.0)
                                        .color(theme::TEXT_DIM),
                                );
                                ui.add_space(10.0);
                                ui.radio_value(
                                    &mut self.d.bootstrap_existing,
                                    false,
                                    RichText::new("Create new").size(10.0),
                                );
                                ui.radio_value(
                                    &mut self.d.bootstrap_existing,
                                    true,
                                    RichText::new("Use existing").size(10.0),
                                );
                            });
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Attach CSS:")
                                        .size(10.0)
                                        .color(theme::TEXT_DIM),
                                );
                                ui.add_space(16.0);
                                ui.add_enabled(
                                    self.d.bootstrap_existing,
                                    egui::TextEdit::singleline(&mut self.d.bootstrap_css)
                                        .desired_width(190.0)
                                        .hint_text("css/bootstrap.css")
                                        .font(FontId::monospace(10.0)),
                                );
                                if ui
                                    .add_enabled(
                                        self.d.bootstrap_existing,
                                        egui::Button::new(RichText::new("…").size(10.0))
                                            .min_size(Vec2::new(22.0, 19.0)),
                                    )
                                    .clicked()
                                {
                                    if let Some(p) = rfd::FileDialog::new()
                                        .add_filter("Stylesheet", &["css"])
                                        .pick_file()
                                    {
                                        self.d.bootstrap_css = p.display().to_string();
                                    }
                                }
                                if ui
                                    .add_enabled(
                                        self.d.bootstrap_existing,
                                        egui::Button::new(RichText::new("×").size(10.0))
                                            .min_size(Vec2::new(22.0, 19.0)),
                                    )
                                    .clicked()
                                {
                                    self.d.bootstrap_css.clear();
                                }
                            });
                            ui.add_space(10.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Design:").size(10.0).color(theme::TEXT_DIM),
                                );
                                ui.add_space(22.0);
                                ui.checkbox(
                                    &mut self.d.bootstrap_layout,
                                    RichText::new("Include a pre-built layout").size(10.0),
                                );
                            });
                            ui.add_space(10.0);
                            ui.horizontal(|ui| {
                                ui.add_space(48.0);
                                if ui
                                    .add(
                                        egui::Button::new(RichText::new("Customize").size(10.0))
                                            .min_size(Vec2::new(96.0, 22.0)),
                                    )
                                    .clicked()
                                {
                                    self.toast("Bootstrap grid: 12 columns, 5 breakpoints");
                                }
                            });
                            ui.add_space(8.0);
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    RichText::new(
                                        "Click Customize to edit the grid and breakpoint values",
                                    )
                                    .size(8.8)
                                    .color(theme::TEXT_FAINT),
                                );
                            });
                        });
                } else {
                    ui.label(
                        RichText::new("No framework: a clean page with your own markup.")
                            .size(9.0)
                            .color(theme::TEXT_FAINT),
                    );
                }
            });
        });
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("NAME").size(9.0).color(theme::TEXT_DIM));
            ui.add(
                egui::TextEdit::singleline(&mut self.d.new_doc_name)
                    .desired_width(190.0)
                    .font(FontId::monospace(10.5)),
            );
            ui.add_space(12.0);
            ui.label(RichText::new("TITLE").size(9.0).color(theme::TEXT_DIM));
            ui.add(
                egui::TextEdit::singleline(&mut self.d.new_doc_title)
                    .desired_width(220.0)
                    .font(FontId::proportional(10.5)),
            );
        });
        ui.add_space(8.0);
        ui.vertical_centered(|ui| {
            ui.label(
                RichText::new("Use Extract to build your page from Photoshop comps")
                    .size(8.8)
                    .color(theme::TEXT_FAINT),
            );
        });
    }

    /// Starter Templates ▸ sample folder, sample page and a live preview card.
    fn newdoc_starters(&mut self, ui: &mut Ui) {
        const FOLDERS: [&str; 4] = [
            "Basic Layouts",
            "Bootstrap Templates",
            "Email Templates",
            "Responsive Starters",
        ];
        let pages: &[&str] = match self.d.new_doc_folder {
            1 => &[
                "Agency",
                "eCommerce",
                "Portfolio",
                "Product",
                "Real Estate",
                "Resume",
            ],
            2 => &["Basic", "Fluid", "Hybrid", "Responsive"],
            3 => &["About page", "Blog post", "eCommerce"],
            _ => &[
                "Basic - Multi column",
                "Basic - Simple grid",
                "Basic - Single page",
            ],
        };
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(150.0);
                ui.label(
                    RichText::new("Sample Folder:")
                        .size(9.0)
                        .color(theme::TEXT_DIM),
                );
                ui.add_space(2.0);
                for (i, name) in FOLDERS.iter().enumerate() {
                    let active = self.d.new_doc_folder as usize == i;
                    let (r, resp) =
                        ui.allocate_exact_size(Vec2::new(146.0, 22.0), egui::Sense::click());
                    let p = ui.painter();
                    if active {
                        p.rect_filled(r, 0, theme::SELECT_ROW);
                    } else if resp.hovered() {
                        p.rect_filled(r, 0, theme::HOVER_ROW);
                    }
                    p.rect_filled(
                        egui::Rect::from_min_size(
                            egui::Pos2::new(r.left() + 5.0, r.center().y - 5.0),
                            Vec2::new(10.0, 10.0),
                        ),
                        1.5,
                        Color32::from_rgb(0xd7, 0xb8, 0x6a),
                    );
                    p.text(
                        egui::Pos2::new(r.left() + 21.0, r.center().y),
                        Align2::LEFT_CENTER,
                        *name,
                        FontId::proportional(10.5),
                        theme::TEXT,
                    );
                    if resp.clicked() {
                        self.d.new_doc_folder = i as u8;
                        self.d.new_doc_page = 0;
                    }
                }
            });
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.set_width(168.0);
                ui.label(
                    RichText::new("Sample Page:")
                        .size(9.0)
                        .color(theme::TEXT_DIM),
                );
                ui.add_space(2.0);
                for (i, name) in pages.iter().enumerate() {
                    let active = self.d.new_doc_page as usize == i;
                    let (r, resp) =
                        ui.allocate_exact_size(Vec2::new(164.0, 22.0), egui::Sense::click());
                    let p = ui.painter();
                    if active {
                        p.rect_filled(r, 0, theme::SELECT_ROW);
                    } else if resp.hovered() {
                        p.rect_filled(r, 0, theme::HOVER_ROW);
                    }
                    p.text(
                        egui::Pos2::new(r.left() + 4.0, r.center().y),
                        Align2::LEFT_CENTER,
                        *name,
                        FontId::proportional(10.3),
                        theme::TEXT,
                    );
                    if resp.clicked() {
                        self.d.new_doc_page = i as u8;
                    }
                }
            });
            ui.add_space(12.0);
            ui.vertical(|ui| {
                let (well, _) =
                    ui.allocate_exact_size(Vec2::new(206.0, 176.0), egui::Sense::hover());
                ui.painter()
                    .rect_filled(well, 4.0, Color32::from_rgb(0x33, 0x34, 0x35));
                let card = well.shrink(12.0);
                ui.painter()
                    .rect_filled(card, 2.0, Color32::from_rgb(0xef, 0xee, 0xea));
                template_preview(
                    ui.painter(),
                    card.shrink2(Vec2::new(10.0, 8.0)),
                    self.d.new_doc_folder as usize,
                    self.d.new_doc_page as usize,
                );
                if self.d.new_doc_folder == 3 {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(responsive_caption(self.d.new_doc_page))
                            .size(8.3)
                            .color(theme::TEXT_FAINT),
                    );
                }
            });
        });
    }

    /// Site Templates ▸ the site row plus the empty template list.
    fn newdoc_site_templates(&mut self, ui: &mut Ui) {
        let site = self
            .root
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Unnamed Site".into());
        let templates = self.templates.clone();
        if !templates.is_empty() && self.d.from_template_pick < 0 {
            self.d.from_template_pick = 0;
        }
        if self.d.from_template_pick as usize >= templates.len() {
            self.d.from_template_pick = if templates.is_empty() { -1 } else { 0 };
        }
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(154.0);
                ui.label(RichText::new("Site:").size(9.0).color(theme::TEXT_DIM));
                ui.add_space(3.0);
                let (row, _) = ui.allocate_exact_size(Vec2::new(150.0, 22.0), egui::Sense::hover());
                ui.painter().rect_filled(row, 0, theme::SELECT_ROW);
                ui.painter().text(
                    egui::Pos2::new(row.left() + 6.0, row.center().y),
                    Align2::LEFT_CENTER,
                    "▣",
                    FontId::proportional(10.0),
                    theme::TEXT_DIM,
                );
                ui.painter().text(
                    egui::Pos2::new(row.left() + 22.0, row.center().y),
                    Align2::LEFT_CENTER,
                    &site,
                    FontId::proportional(10.5),
                    theme::TEXT,
                );
            });
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.set_width(236.0);
                ui.label(
                    RichText::new(format!("Templates for Site \u{201c}{site}\u{201d}:"))
                        .size(9.0)
                        .color(theme::TEXT_DIM),
                );
                ui.add_space(3.0);
                let (list, _) =
                    ui.allocate_exact_size(Vec2::new(232.0, 108.0), egui::Sense::hover());
                ui.painter().rect_filled(list, 2.0, Color32::from_rgb(0x1a, 0x1b, 0x1c));
                ui.painter().rect_stroke(
                    list,
                    2.0,
                    egui::Stroke::new(1.0, theme::BORDER),
                    egui::StrokeKind::Inside,
                );
                if templates.is_empty() {
                    ui.painter().text(
                        egui::Pos2::new(list.left() + 8.0, list.top() + 12.0),
                        Align2::LEFT_CENTER,
                        "\u{ab}No items\u{bb}",
                        FontId::proportional(10.0),
                        theme::TEXT_FAINT,
                    );
                } else {
                    let mut list_ui = ui.new_child(
                        egui::UiBuilder::new().max_rect(list.shrink(2.0)),
                    );
                    egui::ScrollArea::vertical()
                        .id_salt("wc_site_template_list")
                        .max_height(list.height() - 4.0)
                        .show(&mut list_ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            for (i, path) in templates.iter().enumerate() {
                                let (row, resp) = ui.allocate_exact_size(
                                    Vec2::new(list.width() - 6.0, 22.0),
                                    egui::Sense::click(),
                                );
                                let active = self.d.from_template_pick == i as i64;
                                if active {
                                    ui.painter().rect_filled(row, 1.0, theme::SELECT_ROW);
                                } else if resp.hovered() {
                                    ui.painter().rect_filled(row, 1.0, theme::HOVER_ROW);
                                }
                                ui.painter().rect_filled(
                                    egui::Rect::from_center_size(
                                        egui::Pos2::new(row.left() + 9.0, row.center().y),
                                        Vec2::new(11.0, 13.0),
                                    ),
                                    1.0,
                                    Color32::from_rgb(0x6f, 0xb4, 0xe8),
                                );
                                ui.painter().text(
                                    egui::Pos2::new(row.left() + 20.0, row.center().y),
                                    Align2::LEFT_CENTER,
                                    path.file_name()
                                        .map(|s| s.to_string_lossy().to_string())
                                        .unwrap_or_default(),
                                    FontId::proportional(10.2),
                                    theme::TEXT,
                                );
                                if resp.clicked() {
                                    self.d.from_template_pick = i as i64;
                                }
                            }
                        });
                }
                ui.add_space(5.0);
                if templates.is_empty() {
                    ui.label(
                        RichText::new("Save an existing page as a template (File ▸ Save as Template) and it appears here.")
                            .size(8.3)
                            .color(theme::TEXT_FAINT),
                    );
                } else {
                    ui.label(
                        RichText::new("Pick a template on the left. New pages keep its layout and locked regions.")
                            .size(8.3)
                            .color(theme::TEXT_FAINT),
                    );
                }
            });
            ui.add_space(8.0);
            ui.vertical(|ui| {
                let (well, _) = ui.allocate_exact_size(Vec2::new(130.0, 150.0), egui::Sense::hover());
                ui.painter().rect_filled(well, 4.0, Color32::from_rgb(0x33, 0x34, 0x35));
                let card = well.shrink(8.0);
                if templates.is_empty() {
                    ui.painter().rect_filled(card, 2.0, Color32::from_rgb(0x27, 0x28, 0x2a));
                    ui.painter().text(
                        card.center(),
                        Align2::CENTER_CENTER,
                        "No\ntemplate\nyet",
                        FontId::proportional(9.0),
                        theme::TEXT_FAINT,
                    );
                } else {
                    ui.painter().rect_filled(card, 2.0, Color32::from_rgb(0xef, 0xee, 0xea));
                    template_page_preview(ui.painter(), card.shrink(6.0));
                }
                ui.add_space(4.0);
                if let Some(path) = templates.get(self.d.from_template_pick.max(0) as usize) {
                    ui.label(
                        RichText::new(
                            path.file_name()
                                .map(|s| s.to_string_lossy().to_string())
                                .unwrap_or_default(),
                        )
                        .size(8.5)
                        .color(theme::TEXT_DIM),
                    );
                }
            });
        });
        ui.add_space(6.0);
        ui.label(
            RichText::new("PAGE TITLE FOR THE NEW PAGE")
                .size(8.5)
                .color(theme::TEXT_DIM),
        );
        ui.add(
            egui::TextEdit::singleline(&mut self.d.from_template_title)
                .hint_text("New page")
                .desired_width(332.0),
        );
    }

    fn dlg_open_document(&mut self, ctx: &Context) {
        let files: Vec<(PathBuf, u8)> = self
            .files
            .iter()
            .filter(|f| !f.dir && f.kind <= 2)
            .map(|f| (f.path.clone(), f.kind))
            .collect();
        egui::Window::new("Open Document")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(460.0)
            .frame(
                theme::dialog_frame(ctx)
                    .fill(theme::CHROME)
                    .inner_margin(Margin::same(12)),
            )
            .show(ctx, |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.d.open_doc_filter)
                        .hint_text("Filter files")
                        .desired_width(f32::INFINITY)
                        .font(FontId::proportional(10.5)),
                );
                ui.add_space(6.0);
                let filter = self.d.open_doc_filter.to_lowercase();
                ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    for (path, kind) in &files {
                        let name = path
                            .file_name()
                            .map(|s| s.to_string_lossy().to_string())
                            .unwrap_or_default();
                        if !filter.is_empty() && !name.to_lowercase().contains(&filter) {
                            continue;
                        }
                        let (badge, color) = match kind {
                            1 => ("#", Color32::from_rgb(0x6f, 0xb4, 0xe8)),
                            2 => ("JS", Color32::from_rgb(0xd6, 0xa5, 0x6d)),
                            _ => ("<>", Color32::from_rgb(0x7e, 0xc0, 0x7e)),
                        };
                        ui.horizontal(|ui| {
                            ui.add_space(2.0);
                            let badge_r = ui
                                .allocate_exact_size(Vec2::new(22.0, 16.0), egui::Sense::hover())
                                .0;
                            ui.painter()
                                .rect_filled(badge_r, 2, color.gamma_multiply(0.35));
                            ui.painter().text(
                                badge_r.center(),
                                Align2::CENTER_CENTER,
                                badge,
                                FontId::monospace(9.0),
                                color,
                            );
                            if ui
                                .selectable_label(false, RichText::new(&name).size(11.5))
                                .clicked()
                            {
                                self.open_file_by_index(path);
                                self.dialog = Dialog::None;
                            }
                        });
                    }
                });
                ui.add_space(4.0);
                if ui.button("Cancel").clicked() {
                    self.dialog = Dialog::None;
                }
            });
    }

    fn dlg_find_in_files(&mut self, ctx: &Context) {
        egui::Window::new("Find in Files")
            .collapsible(false)
            .resizable(true)
            .default_size(Vec2::new(560.0, 420.0))
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(
                theme::dialog_frame(ctx)
                    .fill(theme::CHROME)
                    .inner_margin(Margin::same(12)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.d.find_files_query)
                            .hint_text("Search every file in the site")
                            .desired_width(320.0)
                            .font(FontId::monospace(11.0)),
                    );
                    ui.checkbox(&mut self.d.find_files_case, RichText::new("Aa").size(10.0));
                    if ui.button(RichText::new("Find All").size(11.0)).clicked() {
                        self.run_find_in_files();
                    }
                });
                ui.add_space(6.0);
                ui.label(
                    RichText::new(if self.d.find_files_results.is_empty() {
                        "No results yet.".to_string()
                    } else {
                        format!("{} result(s)", self.d.find_files_results.len())
                    })
                    .size(9.5)
                    .color(theme::TEXT_FAINT),
                );
                ui.add_space(4.0);
                let results = self.d.find_files_results.clone();
                ScrollArea::vertical().show(ui, |ui| {
                    for (path, line, text) in &results {
                        let name = path
                            .file_name()
                            .map(|s| s.to_string_lossy().to_string())
                            .unwrap_or_default();
                        ui.horizontal(|ui| {
                            if ui
                                .button(
                                    RichText::new(format!("{name}:{line}"))
                                        .monospace()
                                        .size(10.0)
                                        .color(INFO_BLUE),
                                )
                                .clicked()
                            {
                                self.open_line_in_file(path, *line);
                                self.dialog = Dialog::None;
                            }
                            ui.label(RichText::new(text).size(10.0).color(theme::TEXT_DIM));
                        });
                    }
                });
                ui.add_space(4.0);
                if ui.button("Close").clicked() {
                    self.dialog = Dialog::None;
                }
            });
    }

    fn dlg_page_properties(&mut self, ctx: &Context) {
        egui::Window::new("Page Properties")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(400.0)
            .frame(
                theme::dialog_frame(ctx)
                    .fill(theme::CHROME)
                    .inner_margin(Margin::same(14)),
            )
            .show(ctx, |ui| {
                ui.label(RichText::new("TITLE").size(9.0).color(theme::TEXT_DIM));
                ui.add(
                    egui::TextEdit::singleline(&mut self.d.page_title)
                        .desired_width(f32::INFINITY)
                        .font(FontId::proportional(11.5)),
                );
                ui.add_space(6.0);
                egui::Grid::new("dw_page_props")
                    .num_columns(3)
                    .spacing([8.0, 6.0])
                    .show(ui, |ui| {
                        for (label, buf) in [
                            ("BACKGROUND", &mut self.d.page_bg),
                            ("TEXT", &mut self.d.page_color),
                        ] {
                            ui.label(RichText::new(label).size(9.0).color(theme::TEXT_DIM));
                            ui.add(
                                egui::TextEdit::singleline(buf)
                                    .desired_width(150.0)
                                    .font(FontId::monospace(10.5)),
                            );
                            let mut c = color32_from_hex(buf);
                            if ui.color_edit_button_srgba(&mut c).changed() {
                                *buf = hex_from_color32(c);
                            }
                            ui.end_row();
                        }
                    });
                ui.add_space(6.0);
                ui.label(
                    RichText::new("DEFAULT FONT")
                        .size(9.0)
                        .color(theme::TEXT_DIM),
                );
                ComboBox::from_id_salt("dw_page_font")
                    .selected_text(self.d.page_font.clone())
                    .show_ui(ui, |ui| {
                        for font in [
                            "Georgia",
                            "Arial",
                            "Verdana",
                            "Times New Roman",
                            "Courier New",
                            "Consolas",
                        ] {
                            ui.selectable_value(&mut self.d.page_font, font.to_string(), font);
                        }
                    });
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "Written to the <title> and the body rule of the first open stylesheet.",
                    )
                    .size(8.5)
                    .color(theme::TEXT_FAINT),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button(RichText::new("Apply").strong().size(11.5))
                            .clicked()
                        {
                            self.apply_page_properties();
                            self.dialog = Dialog::None;
                        }
                        if ui.button(RichText::new("Cancel").size(11.5)).clicked() {
                            self.dialog = Dialog::None;
                        }
                    });
                });
            });
    }

    fn dlg_lint(&mut self, ctx: &Context) {
        let issues = self.d.lint.clone();
        egui::Window::new("Check the Markup")
            .collapsible(false)
            .resizable(true)
            .default_size(Vec2::new(480.0, 340.0))
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(
                theme::dialog_frame(ctx)
                    .fill(theme::CHROME)
                    .inner_margin(Margin::same(12)),
            )
            .show(ctx, |ui| {
                if issues.is_empty() {
                    ui.label(
                        RichText::new("No problems found. The markup is well formed.").size(11.5),
                    );
                } else {
                    ui.label(
                        RichText::new(format!("{} thing(s) to look at:", issues.len()))
                            .size(11.0)
                            .color(theme::TEXT),
                    );
                    ui.add_space(6.0);
                    ScrollArea::vertical().show(ui, |ui| {
                        for (severity, message, _offset, line) in &issues {
                            let (glyph, color) = match severity {
                                1 => ("*", ERR_RED),
                                2 => ("*", WARN_AMBER),
                                _ => ("*", INFO_BLUE),
                            };
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(glyph).size(10.0).color(color));
                                if ui
                                    .button(
                                        RichText::new(format!("Line {line}: {message}")).size(10.5),
                                    )
                                    .clicked()
                                {
                                    self.reveal_line(*line);
                                    self.mode = Mode::Split;
                                    self.dialog = Dialog::None;
                                }
                            });
                        }
                    });
                }
                ui.add_space(4.0);
                if ui.button("Close").clicked() {
                    self.dialog = Dialog::None;
                }
            });
    }

    fn dlg_check_links(&mut self, ctx: &Context) {
        let links = self.d.links.clone();
        let html = self.preview_html();
        let placeholders = links.iter().filter(|(_, _, p)| *p).count();
        egui::Window::new("Check Links Sitewide")
            .collapsible(false)
            .resizable(true)
            .default_size(Vec2::new(520.0, 360.0))
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(theme::dialog_frame(ctx).fill(theme::CHROME).inner_margin(Margin::same(12)))
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(format!(
                        "{} link(s) in this page. {placeholders} point(s) to a placeholder address.",
                        links.len()
                    ))
                    .size(11.0),
                );
                ui.add_space(6.0);
                ScrollArea::vertical().show(ui, |ui| {
                    for (href, offset, placeholder) in &links {
                        let line = crate::line_of(&html, *offset);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("->")
                                    .size(10.0)
                                    .color(if *placeholder { WARN_AMBER } else { OK_GREEN }),
                            );
                            ui.label(RichText::new(href).monospace().size(10.5).color(if *placeholder { WARN_AMBER } else { theme::TEXT }));
                            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(RichText::new(format!("line {line}")).size(9.0).color(theme::TEXT_FAINT));
                            });
                        });
                    }
                });
                ui.add_space(4.0);
                if ui.button("Close").clicked() {
                    self.dialog = Dialog::None;
                }
            });
    }

    fn dlg_put_site(&mut self, ctx: &Context) {
        egui::Window::new("Put Site to Server")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(420.0)
            .frame(theme::dialog_frame(ctx).fill(theme::CHROME).inner_margin(Margin::same(14)))
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(format!(
                        "Ready to put the {} site to the {} server.",
                        self.site_name,
                        self.ftp.active().name
                    ))
                    .size(11.5),
                );
                ui.add_space(8.0);
                ui.label(RichText::new("SERVER").size(9.0).color(theme::TEXT_DIM));
                ui.add(
                    egui::TextEdit::singleline(&mut self.d.put_server)
                        .desired_width(f32::INFINITY)
                        .font(FontId::proportional(10.5)),
                );
                ui.add_space(6.0);
                ui.label(RichText::new("REMOTE FOLDER").size(9.0).color(theme::TEXT_DIM));
                ui.add(
                    egui::TextEdit::singleline(&mut self.d.put_folder)
                        .desired_width(f32::INFINITY)
                        .font(FontId::monospace(10.5)),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new("The demo has no network connection, so the transfer is simulated and nothing leaves this computer.")
                        .size(8.5)
                        .color(theme::TEXT_FAINT),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(RichText::new("Put Files").strong().size(11.5)).clicked() {
                            self.toast("12 files put to the preview server (simulated)");
                            self.dialog = Dialog::None;
                        }
                        if ui.button(RichText::new("Cancel").size(11.5)).clicked() {
                            self.dialog = Dialog::None;
                        }
                    });
                });
            });
    }

    fn dlg_manage_sites(&mut self, ctx: &Context) {
        egui::Window::new("Manage Sites")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(440.0)
            .frame(theme::dialog_frame(ctx).fill(theme::CHROME).inner_margin(Margin::same(14)))
            .show(ctx, |ui| {
                ui.label(RichText::new(&self.site_name).size(14.0).strong());
                ui.add_space(4.0);
                ui.label(RichText::new(format!("Local folder: {}", self.root.display())).size(10.0).color(theme::TEXT_DIM));
                let srv = self.ftp.active();
                ui.label(
                    RichText::new(format!("Server: {} ({}) - not connected", srv.name, srv.protocol))
                        .size(10.0)
                        .color(theme::TEXT_DIM),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Sites are the folders opened in this workspace. Use File > Open Folder... or the welcome screen to switch.")
                        .size(8.5)
                        .color(theme::TEXT_FAINT),
                );
                ui.add_space(8.0);
                if ui.button("Close").clicked() {
                    self.dialog = Dialog::None;
                }
            });
    }

    fn dlg_git(&mut self, ctx: &Context) {
        egui::Window::new("Version Control (Git)")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(420.0)
            .frame(theme::dialog_frame(ctx).fill(theme::CHROME).inner_margin(Margin::same(14)))
            .show(ctx, |ui| {
                ui.label(RichText::new("BRANCH").size(9.0).color(theme::TEXT_DIM));
                ComboBox::from_id_salt("dw_git_branch")
                    .selected_text(["main", "spring-edit"][self.d.git_branch])
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.d.git_branch, 0, "main");
                        ui.selectable_value(&mut self.d.git_branch, 1, "spring-edit");
                    });
                ui.add_space(6.0);
                ui.label(RichText::new("COMMIT MESSAGE").size(9.0).color(theme::TEXT_DIM));
                ui.add(
                    egui::TextEdit::singleline(&mut self.d.git_message)
                        .desired_width(f32::INFINITY)
                        .font(FontId::proportional(11.5)),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new("2 changed file(s): index.html, styles.css.\nGit commands are simulated in this build.")
                        .size(9.0)
                        .color(theme::TEXT_FAINT),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(RichText::new("Commit").strong().size(11.5)).clicked() {
                            let branch = ["main", "spring-edit"][self.d.git_branch];
                            self.toast(format!("Committed 2 files to {branch} (simulated)"));
                            self.dialog = Dialog::None;
                        }
                        if ui.button(RichText::new("Cancel").size(11.5)).clicked() {
                            self.dialog = Dialog::None;
                        }
                    });
                });
            });
    }

    fn dlg_rollover(&mut self, ctx: &Context) {
        let mut browse = |ui: &mut Ui, label: &str, buf: &mut String| {
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(buf)
                        .hint_text(label)
                        .desired_width(280.0)
                        .font(FontId::monospace(10.0)),
                );
                if ui.button("Browse...").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("Images", &["png", "jpg", "jpeg", "webp", "gif", "svg"])
                        .pick_file()
                    {
                        *buf = path.display().to_string();
                    }
                }
            });
        };
        egui::Window::new("Insert Rollover Image")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(400.0)
            .frame(theme::dialog_frame(ctx).fill(theme::CHROME).inner_margin(Margin::same(14)))
            .show(ctx, |ui| {
                ui.label(RichText::new("NORMAL IMAGE").size(9.0).color(theme::TEXT_DIM));
                browse(ui, "Assets/image.png", &mut self.d.roll_normal);
                ui.add_space(6.0);
                ui.label(RichText::new("HIGHLIGHT IMAGE (ON HOVER)").size(9.0).color(theme::TEXT_DIM));
                browse(ui, "Assets/image-hover.png", &mut self.d.roll_highlight);
                ui.add_space(6.0);
                ui.label(RichText::new("LINK URL").size(9.0).color(theme::TEXT_DIM));
                ui.add(
                    egui::TextEdit::singleline(&mut self.d.roll_link)
                        .hint_text("https://example.com (optional)")
                        .desired_width(f32::INFINITY)
                        .font(FontId::monospace(10.0)),
                );
                ui.add_space(6.0);
                ui.label(RichText::new("ALT TEXT").size(9.0).color(theme::TEXT_DIM));
                ui.add(
                    egui::TextEdit::singleline(&mut self.d.roll_alt)
                        .hint_text("Describe the image")
                        .desired_width(f32::INFINITY)
                        .font(FontId::proportional(11.0)),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(RichText::new("Insert").strong().size(11.5)).clicked() {
                            let normal = if self.d.roll_normal.trim().is_empty() {
                                "Assets/image.png".to_string()
                            } else {
                                self.d.roll_normal.clone()
                            };
                            let highlight = if self.d.roll_highlight.trim().is_empty() {
                                normal.clone()
                            } else {
                                self.d.roll_highlight.clone()
                            };
                            let img = format!(
                                "<img src=\"{}\" alt=\"{}\" onmouseover=\"this.src='{}'\" onmouseout=\"this.src='{}'\">",
                                esc_attr(&normal),
                                esc_attr(&self.d.roll_alt),
                                esc_attr(&highlight),
                                esc_attr(&normal)
                            );
                            let snippet = if self.d.roll_link.trim().is_empty() {
                                img
                            } else {
                                format!("<a href=\"{}\">{}</a>", esc_attr(self.d.roll_link.trim()), img)
                            };
                            self.insert_html(&snippet);
                            self.dialog = Dialog::None;
                        }
                        if ui.button(RichText::new("Cancel").size(11.5)).clicked() {
                            self.dialog = Dialog::None;
                        }
                    });
                });
            });
    }

    // ---------------------------------------------------------- insert table

    fn dlg_insert_table(&mut self, ctx: &Context) {
        let mut close = false;
        let mut insert = false;
        egui::Window::new("Insert Table")
            .collapsible(false)
            .resizable(true)
            .default_size(Vec2::new(720.0, 500.0))
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(
                theme::dialog_frame(ctx)
                    .fill(theme::CHROME)
                    .inner_margin(Margin::same(14)),
            )
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("Build an accessible data table and drop it at the cursor.")
                        .size(10.0)
                        .color(theme::TEXT_DIM),
                );
                ui.add_space(8.0);
                ui.columns(2, |cols| {
                    let left = &mut cols[0];
                    left.label(RichText::new("SIZE").size(9.0).color(theme::TEXT_DIM));
                    left.horizontal(|ui| {
                        ui.label(RichText::new("Rows").size(9.5));
                        ui.add(
                            egui::DragValue::new(&mut self.d.table_rows)
                                .range(1..=50)
                                .speed(0.2),
                        );
                        ui.add_space(10.0);
                        ui.label(RichText::new("Columns").size(9.5));
                        ui.add(
                            egui::DragValue::new(&mut self.d.table_cols)
                                .range(1..=20)
                                .speed(0.2),
                        );
                    });
                    left.add_space(4.0);
                    left.checkbox(
                        &mut self.d.table_header_row,
                        RichText::new("Header row").size(9.5),
                    );
                    left.checkbox(
                        &mut self.d.table_header_col,
                        RichText::new("Header column").size(9.5),
                    );
                    left.add_space(6.0);
                    left.label(RichText::new("APPEARANCE").size(9.0).color(theme::TEXT_DIM));
                    egui::Grid::new("dlg_table_style")
                        .num_columns(2)
                        .spacing([8.0, 4.0])
                        .show(left, |ui| {
                            ui.label(RichText::new("Width").size(9.5));
                            ui.add(
                                egui::TextEdit::singleline(&mut self.d.table_width)
                                    .desired_width(110.0)
                                    .hint_text("100% or 640px"),
                            );
                            ui.end_row();
                            ui.label(RichText::new("Border").size(9.5));
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::DragValue::new(&mut self.d.table_border)
                                        .range(0..=20)
                                        .suffix(" px"),
                                );
                                ui.add_space(8.0);
                                ui.label(RichText::new("Cell pad").size(9.5));
                                ui.add(
                                    egui::DragValue::new(&mut self.d.table_pad)
                                        .range(0..=60)
                                        .suffix(" px"),
                                );
                            });
                            ui.end_row();
                            ui.label(RichText::new("Spacing").size(9.5));
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::DragValue::new(&mut self.d.table_spacing)
                                        .range(0..=40)
                                        .suffix(" px"),
                                );
                                ui.add_space(8.0);
                                ui.label(RichText::new("Align").size(9.5));
                                ComboBox::from_id_salt("dlg_table_align")
                                    .selected_text(
                                        ["Left", "Centre", "Right"]
                                            [self.d.table_align.min(2) as usize],
                                    )
                                    .width(80.0)
                                    .show_ui(ui, |ui| {
                                        for (i, label) in
                                            ["Left", "Centre", "Right"].iter().enumerate()
                                        {
                                            ui.selectable_value(
                                                &mut self.d.table_align,
                                                i as u8,
                                                *label,
                                            );
                                        }
                                    });
                            });
                            ui.end_row();
                        });
                    left.checkbox(
                        &mut self.d.table_striped,
                        RichText::new("Striped rows").size(9.5),
                    );
                    left.checkbox(
                        &mut self.d.table_hover,
                        RichText::new("Highlight row on hover").size(9.5),
                    );
                    left.checkbox(
                        &mut self.d.table_responsive,
                        RichText::new("Scroll sideways on small screens").size(9.5),
                    );
                    left.add_space(6.0);
                    left.label(
                        RichText::new("ACCESSIBILITY")
                            .size(9.0)
                            .color(theme::TEXT_DIM),
                    );
                    egui::Grid::new("dlg_table_a11y")
                        .num_columns(2)
                        .spacing([8.0, 4.0])
                        .show(left, |ui| {
                            ui.label(RichText::new("Caption").size(9.5));
                            ui.add(
                                egui::TextEdit::singleline(&mut self.d.table_caption)
                                    .desired_width(150.0)
                                    .hint_text("Quarterly results"),
                            );
                            ui.end_row();
                            ui.label(RichText::new("Summary").size(9.5));
                            ui.add(
                                egui::TextEdit::singleline(&mut self.d.table_summary)
                                    .desired_width(150.0)
                                    .hint_text("Read aloud by screen readers"),
                            );
                            ui.end_row();
                            ui.label(RichText::new("CSS class").size(9.5));
                            ui.add(
                                egui::TextEdit::singleline(&mut self.d.table_class)
                                    .desired_width(150.0),
                            );
                            ui.end_row();
                        });

                    let right = &mut cols[1];
                    right.label(RichText::new("PREVIEW").size(9.0).color(theme::TEXT_DIM));
                    let preview_rows = self.d.table_rows.min(8);
                    let preview_cols = self.d.table_cols.min(8);
                    egui::Frame::NONE
                        .fill(Color32::from_rgb(0xf4, 0xf5, 0xf7))
                        .inner_margin(Margin::same(6))
                        .show(right, |ui| {
                            egui::Grid::new("dlg_table_preview")
                                .num_columns(preview_cols + 1)
                                .spacing([1.0, 1.0])
                                .show(ui, |ui| {
                                    if self.d.table_header_row {
                                        if self.d.table_header_col {
                                            table_preview_cell(ui, " ", true);
                                        }
                                        for c in 0..preview_cols {
                                            table_preview_cell(
                                                ui,
                                                &format!("Column {}", c + 1),
                                                true,
                                            );
                                        }
                                        ui.end_row();
                                    }
                                    for r in 0..preview_rows {
                                        if self.d.table_header_col {
                                            table_preview_cell(ui, &format!("Row {}", r + 1), true);
                                        } else {
                                            // An empty leading cell keeps the grid aligned.
                                        }
                                        for _ in 0..preview_cols {
                                            table_preview_cell(ui, "Cell", false);
                                        }
                                        ui.end_row();
                                    }
                                });
                            if self.d.table_rows > preview_rows || self.d.table_cols > preview_cols
                            {
                                ui.small(format!(
                                    "Showing {} × {} of {} × {}",
                                    preview_rows,
                                    preview_cols,
                                    self.d.table_rows,
                                    self.d.table_cols
                                ));
                            }
                        });
                    right.add_space(6.0);
                    let html = self.table_draft_html();
                    egui::Frame::NONE
                        .fill(theme::CODE_BG)
                        .inner_margin(Margin::same(6))
                        .show(right, |ui| {
                            ScrollArea::both()
                                .id_salt("dlg_table_code")
                                .max_height(120.0)
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(html)
                                                .monospace()
                                                .size(8.5)
                                                .color(theme::SYN_TEXT),
                                        )
                                        .wrap_mode(egui::TextWrapMode::Extend),
                                    );
                                });
                        });
                });
                ui.add_space(10.0);
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(
                            "Uses real table markup, so it edits and saves like hand-written code.",
                        )
                        .size(8.5)
                        .color(theme::TEXT_FAINT),
                    );
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(egui::Button::new(
                                RichText::new("Insert Table").strong().size(11.5),
                            ))
                            .clicked()
                        {
                            insert = true;
                        }
                        if ui.button(RichText::new("Cancel").size(11.5)).clicked() {
                            close = true;
                        }
                    });
                });
            });
        if insert {
            self.insert_table_draft();
        } else if close {
            self.dialog = Dialog::None;
        }
    }

    // ---------------------------------------------------------- form builder

    fn dlg_form_builder(&mut self, ctx: &Context) {
        let mut close = false;
        let mut insert = false;
        egui::Window::new("Form Builder")
            .collapsible(false)
            .resizable(true)
            .default_size(Vec2::new(720.0, 540.0))
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(
                theme::dialog_frame(ctx)
                    .fill(theme::CHROME)
                    .inner_margin(Margin::same(14)),
            )
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(
                        "Compose a labelled, accessible contact form without writing markup.",
                    )
                    .size(10.0)
                    .color(theme::TEXT_DIM),
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Name").size(9.5));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.d.form_name)
                            .desired_width(150.0)
                            .hint_text("contact"),
                    );
                    ui.add_space(10.0);
                    ui.label(RichText::new("Action").size(9.5));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.d.form_action)
                            .desired_width(230.0)
                            .hint_text("Where the form posts"),
                    );
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Class").size(9.5));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.d.form_class)
                            .desired_width(150.0)
                            .hint_text("contact-form"),
                    );
                    ui.add_space(10.0);
                    ui.label(RichText::new("Method").size(9.5));
                    ComboBox::from_id_salt("dlg_form_method")
                        .selected_text(if self.d.form_method == 0 {
                            "GET"
                        } else {
                            "POST"
                        })
                        .width(90.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.d.form_method, 0, "GET");
                            ui.selectable_value(&mut self.d.form_method, 1, "POST");
                        });
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("FIELDS").size(9.0).color(theme::TEXT_DIM));
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        let mut add_kind: Option<u8> = None;
                        for (kind, label) in [
                            (8u8, "+ URL"),
                            (7, "+ Number"),
                            (6, "+ Phone"),
                            (4, "+ Checkbox"),
                            (3, "+ Select"),
                            (2, "+ Text area"),
                            (1, "+ Email"),
                            (0, "+ Text"),
                        ] {
                            if ui
                                .add(egui::Button::new(RichText::new(label).size(8.8)))
                                .clicked()
                            {
                                add_kind = Some(kind);
                            }
                        }
                        if let Some(kind) = add_kind {
                            let n = self.d.form_fields.len() + 1;
                            self.d.form_fields.push(crate::FormFieldDraft {
                                kind,
                                label: format!("Field {n}"),
                                name: format!("field-{n}"),
                                placeholder: String::new(),
                                options: "First choice, Second choice".into(),
                                required: false,
                            });
                        }
                    });
                });
                ui.add_space(3.0);
                let mut remove: Option<usize> = None;
                egui::Frame::NONE
                    .fill(theme::PANEL_ALT)
                    .inner_margin(Margin::same(6))
                    .show(ui, |ui| {
                        ScrollArea::vertical()
                            .id_salt("dlg_form_fields")
                            .max_height(250.0)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                for (i, field) in self.d.form_fields.iter_mut().enumerate() {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(format!("{:02}", i + 1))
                                                .monospace()
                                                .size(9.0)
                                                .color(theme::TEXT_FAINT),
                                        );
                                        ComboBox::from_id_salt(("dlg_form_kind", i))
                                            .selected_text(form_field_label(field.kind))
                                            .width(105.0)
                                            .show_ui(ui, |ui| {
                                                for (kind, label) in FORM_FIELD_KINDS {
                                                    ui.selectable_value(
                                                        &mut field.kind,
                                                        kind,
                                                        label,
                                                    );
                                                }
                                            });
                                        ui.label(
                                            RichText::new("Label").size(9.0).color(theme::TEXT_DIM),
                                        );
                                        ui.add(
                                            egui::TextEdit::singleline(&mut field.label)
                                                .desired_width(118.0)
                                                .font(FontId::proportional(10.5)),
                                        );
                                        ui.label(
                                            RichText::new("Name").size(9.0).color(theme::TEXT_DIM),
                                        );
                                        ui.add(
                                            egui::TextEdit::singleline(&mut field.name)
                                                .desired_width(95.0)
                                                .font(FontId::monospace(9.5)),
                                        );
                                        ui.checkbox(
                                            &mut field.required,
                                            RichText::new("Required").size(9.0),
                                        );
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("Remove").size(8.5),
                                                )
                                                .frame(false),
                                            )
                                            .clicked()
                                        {
                                            remove = Some(i);
                                        }
                                    });
                                    let hint = match field.kind {
                                        3 => "Choices, separated by commas",
                                        5 => "Choices, separated by commas",
                                        2 => "Placeholder text",
                                        _ => "Placeholder text",
                                    };
                                    ui.horizontal(|ui| {
                                        ui.add_space(26.0);
                                        if field.kind == 3 || field.kind == 5 {
                                            ui.add(
                                                egui::TextEdit::singleline(&mut field.options)
                                                    .hint_text(hint)
                                                    .desired_width(360.0)
                                                    .font(FontId::proportional(9.5)),
                                            );
                                        } else {
                                            ui.add(
                                                egui::TextEdit::singleline(&mut field.placeholder)
                                                    .hint_text(hint)
                                                    .desired_width(360.0)
                                                    .font(FontId::proportional(9.5)),
                                            );
                                        }
                                    });
                                    ui.add_space(3.0);
                                    ui.separator();
                                }
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Submit button").size(9.5));
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.d.form_submit)
                                            .desired_width(160.0),
                                    );
                                    if self.d.form_fields.is_empty() {
                                        ui.label(
                                            RichText::new("Add at least one field.")
                                                .size(8.5)
                                                .color(WARN_AMBER),
                                        );
                                    }
                                });
                            });
                    });
                if let Some(i) = remove {
                    self.d.form_fields.remove(i);
                }
                ui.add_space(6.0);
                let html = self.form_draft_html();
                ui.label(RichText::new("PREVIEW").size(9.0).color(theme::TEXT_DIM));
                egui::Frame::NONE
                    .fill(theme::CODE_BG)
                    .inner_margin(Margin::same(6))
                    .show(ui, |ui| {
                        ScrollArea::both()
                            .id_salt("dlg_form_code")
                            .max_height(85.0)
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(html)
                                            .monospace()
                                            .size(8.3)
                                            .color(theme::SYN_TEXT),
                                    )
                                    .wrap_mode(egui::TextWrapMode::Extend),
                                );
                            });
                    });
                ui.add_space(8.0);
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(
                            "Labels are tied to inputs, with required fields and a submit button.",
                        )
                        .size(8.5)
                        .color(theme::TEXT_FAINT),
                    );
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(egui::Button::new(
                                RichText::new("Insert Form").strong().size(11.5),
                            ))
                            .clicked()
                        {
                            insert = true;
                        }
                        if ui.button(RichText::new("Cancel").size(11.5)).clicked() {
                            close = true;
                        }
                    });
                });
            });
        if insert {
            if self.d.form_fields.is_empty() {
                self.toast("Add at least one field first");
            } else {
                self.insert_form_draft();
            }
        } else if close {
            self.dialog = Dialog::None;
        }
    }

    fn dlg_new_css_rule(&mut self, ctx: &Context) {
        egui::Window::new("New CSS Rule")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(380.0)
            .frame(
                theme::dialog_frame(ctx)
                    .fill(theme::CHROME)
                    .inner_margin(Margin::same(14)),
            )
            .show(ctx, |ui| {
                ui.label(RichText::new("SELECTOR").size(9.0).color(theme::TEXT_DIM));
                ui.add(
                    egui::TextEdit::singleline(&mut self.d.rule_sel)
                        .hint_text(".my-class, #id, tag")
                        .desired_width(f32::INFINITY)
                        .font(FontId::monospace(10.5)),
                );
                ui.add_space(6.0);
                ui.label(RichText::new("PROPERTY").size(9.0).color(theme::TEXT_DIM));
                ui.add(
                    egui::TextEdit::singleline(&mut self.d.rule_prop)
                        .desired_width(f32::INFINITY)
                        .font(FontId::monospace(10.5)),
                );
                ui.add_space(6.0);
                ui.label(RichText::new("VALUE").size(9.0).color(theme::TEXT_DIM));
                ui.add(
                    egui::TextEdit::singleline(&mut self.d.rule_value)
                        .desired_width(f32::INFINITY)
                        .font(FontId::monospace(10.5)),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button(RichText::new("Create Rule").strong().size(11.5))
                            .clicked()
                        {
                            let sel = self.d.rule_sel.trim().to_string();
                            let prop = self.d.rule_prop.trim().to_string();
                            let value = self.d.rule_value.trim().to_string();
                            if sel.is_empty() || prop.is_empty() {
                                self.toast("Selector and property are required");
                            } else if let Some(i) = self.tabs.iter().position(|t| t.kind == 1) {
                                self.tabs[i].text =
                                    dw_engine::api_css_set(&self.tabs[i].text, &sel, &prop, &value);
                                self.tabs[i].tokens_stale = true;
                                self.active = i;
                                self.reload();
                                self.toast(format!("{sel} {{ {prop}: {value} }}"));
                                self.dialog = Dialog::None;
                            } else {
                                self.toast("No stylesheet is open");
                            }
                        }
                        if ui.button(RichText::new("Cancel").size(11.5)).clicked() {
                            self.dialog = Dialog::None;
                        }
                    });
                });
            });
    }
    // ---------------------------------------------------------- snippets

    /// The Snippet dialog (reference picture 122): the name, a description, a
    /// trigger key, wrap-or-block and the code that goes before and after the
    /// selection. Saving keeps the snippet for every page and every run.
    fn dlg_snippet(&mut self, ctx: &Context) {
        let editing = self.d.snip_edit;
        let mut save = false;
        let mut remove = false;
        let mut cancel = false;
        egui::Window::new("Snippet")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(568.0)
            .frame(
                theme::dialog_frame(ctx)
                    .fill(theme::CHROME)
                    .inner_margin(Margin::same(14)),
            )
            .show(ctx, |ui| {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(408.0);
                        let label = |ui: &mut egui::Ui, text: &str| {
                            ui.allocate_ui_with_layout(
                                Vec2::new(70.0, 20.0),
                                Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new(text).size(9.8).color(theme::TEXT_DIM),
                                    );
                                },
                            );
                        };
                        ui.horizontal(|ui| {
                            label(ui, "Name:");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.d.snip_name)
                                    .desired_width(ui.available_width()),
                            );
                        });
                        ui.add_space(7.0);

                        ui.horizontal_top(|ui| {
                            label(ui, "Description:");
                            ui.add(
                                egui::TextEdit::multiline(&mut self.d.snip_description)
                                    .desired_rows(3)
                                    .desired_width(ui.available_width()),
                            );
                        });
                        ui.add_space(7.0);

                        ui.horizontal(|ui| {
                            label(ui, "Trigger Key:");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.d.snip_trigger)
                                    .hint_text("callout")
                                    .desired_width(ui.available_width())
                                    .font(FontId::monospace(10.5)),
                            );
                        });
                        ui.add_space(2.0);
                        ui.horizontal(|ui| {
                            ui.add_space(78.0);
                            ui.label(
                                RichText::new("Trigger + Tab to expand")
                                    .size(8.5)
                                    .color(theme::TEXT_FAINT),
                            );
                        });
                        ui.add_space(6.0);

                        ui.horizontal(|ui| {
                            label(ui, "Snippet type:");
                            ui.radio_value(
                                &mut self.d.snip_wrap,
                                true,
                                RichText::new("Wrap selection").size(10.0),
                            );
                            ui.add_space(12.0);
                            ui.radio_value(
                                &mut self.d.snip_wrap,
                                false,
                                RichText::new("Insert block").size(10.0),
                            );
                        });
                        ui.add_space(7.0);

                        ui.horizontal_top(|ui| {
                            label(ui, "Insert before:");
                            ui.add(
                                egui::TextEdit::multiline(&mut self.d.snip_before)
                                    .desired_rows(6)
                                    .desired_width(ui.available_width())
                                    .font(FontId::monospace(10.5)),
                            );
                        });
                        ui.add_space(7.0);

                        ui.horizontal_top(|ui| {
                            label(ui, "Insert after:");
                            ui.add(
                                egui::TextEdit::multiline(&mut self.d.snip_after)
                                    .desired_rows(6)
                                    .desired_width(ui.available_width())
                                    .font(FontId::monospace(10.5)),
                            );
                        });
                    });
                    ui.add_space(12.0);
                    ui.vertical(|ui| {
                        ui.add_space(1.0);
                        let size = Vec2::new(72.0, 22.0);
                        if ui
                            .add(
                                egui::Button::new(RichText::new("OK").strong().size(11.5))
                                    .min_size(size),
                            )
                            .clicked()
                        {
                            save = true;
                        }
                        if ui
                            .add(
                                egui::Button::new(RichText::new("Cancel").size(11.5))
                                    .min_size(size),
                            )
                            .clicked()
                        {
                            cancel = true;
                        }
                        if ui
                            .add(
                                egui::Button::new(RichText::new("Help").size(11.5))
                                    .min_size(size),
                            )
                            .on_hover_text("Open the keyboard shortcuts")
                            .clicked()
                        {
                            self.dialog = Dialog::Shortcuts;
                        }
                        if editing.is_some() {
                            ui.add_space(16.0);
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Delete")
                                            .size(11.0)
                                            .color(Color32::from_rgb(0xd8, 0x7a, 0x6a)),
                                    )
                                    .min_size(size),
                                )
                                .on_hover_text("Remove this snippet from the list")
                                .clicked()
                            {
                                remove = true;
                            }
                        }
                    });
                });
            });
        if save {
            self.save_snippet();
        } else if remove {
            if let Some(index) = editing {
                self.delete_snippet(index);
            }
        } else if cancel {
            self.dialog = Dialog::None;
        }
    }

    // ---------------------------------------------------------- workspace & tools

    fn dlg_templates(&mut self, ctx: &Context) {
        let title = self
            .tabs
            .get(self.active)
            .map(|t| t.path.clone())
            .unwrap_or_else(|| self.root.join("index.html"));
        let is_html = title
            .extension()
            .map(|e| e.eq_ignore_ascii_case("html"))
            .unwrap_or(false);
        let marked = self.is_template(&title);
        let templates = self.templates.clone();
        egui::Window::new("Master Templates")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(460.0)
            .frame(theme::dialog_frame(ctx).fill(theme::CHROME).inner_margin(Margin::same(14)))
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("Pages marked as templates keep their locked regions; new pages are created from them.")
                        .size(9.5)
                        .color(theme::TEXT_DIM),
                );
                ui.add_space(6.0);
                if is_html {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("Current page: {}", title.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default())).size(10.5));
                        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                            let t = if marked { "Unmark" } else { "Mark as template" };
                            if ui.button(t).clicked() {
                                self.toggle_template(&title);
                            }
                        });
                    });
                }
                ui.add_space(6.0);
                ui.label(RichText::new("TEMPLATES IN THIS SITE").size(9.0).color(theme::TEXT_DIM));
                ui.add_space(2.0);
                if templates.is_empty() {
                    ui.label(RichText::new("None yet - open an HTML page and mark it as a template.").size(9.5).color(theme::TEXT_FAINT));
                }
                for (i, path) in templates.iter().enumerate() {
                    let name = path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                    let selected = self.d.from_template_pick == i as i64;
                    ui.horizontal(|ui| {
                        if ui.selectable_label(selected, RichText::new(format!("T   {name}")).monospace().size(10.5)).clicked() {
                            self.d.from_template_pick = i as i64;
                        }
                    });
                }
                ui.add_space(6.0);
                ui.label(RichText::new("PAGE TITLE FOR THE NEW PAGE").size(9.0).color(theme::TEXT_DIM));
                ui.add(egui::TextEdit::singleline(&mut self.d.from_template_title).hint_text("New page").desired_width(f32::INFINITY));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(RichText::new("Create page").strong().size(11.5)).clicked() {
                            let picked = templates.get(self.d.from_template_pick.max(0) as usize).cloned();
                            if let Some(template) = picked {
                                let title = self.d.from_template_title.clone();
                                self.new_page_from_template(&template, &title);
                                self.dialog = Dialog::None;
                            } else {
                                self.toast("Pick a template first");
                            }
                        }
                        if ui.button(RichText::new("Close").size(11.5)).clicked() {
                            self.dialog = Dialog::None;
                        }
                    });
                });
            });
    }

    fn dlg_customize_toolbar(&mut self, ctx: &Context) {
        const TOOLS: [&str; 18] = [
            "Open Documents",
            "Switch View Mode",
            "Live Code",
            "Live View Options",
            "CSS Designer",
            "Inspect",
            "Insert",
            "AP Elements",
            "Assets",
            "Live / Built Compare",
            "Insert Comment",
            "Dom Tree",
            "File Management",
            "Find in Document",
            "Remote Server",
            "AI Assistant",
            "Version Control",
            "Insert Table",
        ];
        let mut hidden = self.prefs.rail_hidden.clone();
        let mut done = false;
        let mut cancel = false;
        let mut reset = false;
        egui::Window::new("Customize Toolbar")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(470.0)
            .frame(theme::dialog_frame(ctx).fill(theme::CHROME).inner_margin(Margin::same(14)))
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(
                        "Deselect options to hide them in the toolbar. Click Restore Defaults to show all options in the toolbar.",
                    )
                    .size(10.5)
                    .color(theme::TEXT_DIM),
                );
                ui.add_space(8.0);
                ui.horizontal_top(|ui| {
                    egui::Frame::new()
                        .fill(Color32::from_rgb(0x1d, 0x1f, 0x23))
                        .stroke(Stroke::new(1.0, theme::BORDER))
                        .inner_margin(Margin::same(7))
                        .show(ui, |ui| {
                            ScrollArea::vertical()
                                .max_height(330.0)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.set_width(300.0);
                                    for (i, label) in TOOLS.iter().enumerate() {
                                        let mut on = !hidden.contains(&i);
                                        egui::Frame::new()
                                            .fill(if on {
                                                Color32::from_rgb(0x2a, 0x2d, 0x33)
                                            } else {
                                                Color32::from_rgb(0x24, 0x26, 0x2a)
                                            })
                                            .inner_margin(Margin::symmetric(8, 5))
                                            .show(ui, |ui| {
                                                if ui
                                                    .checkbox(&mut on, RichText::new(*label).size(11.5))
                                                    .changed()
                                                {
                                                    if on {
                                                        hidden.retain(|x| *x != i);
                                                    } else if !hidden.contains(&i) {
                                                        hidden.push(i);
                                                    }
                                                }
                                            });
                                        ui.add_space(3.0);
                                    }
                                });
                        });
                    ui.add_space(12.0);
                    ui.vertical(|ui| {
                        ui.set_width(112.0);
                        if ui
                            .add_sized([112.0, 24.0], egui::Button::new(RichText::new("Done").size(11.5)))
                            .clicked()
                        {
                            done = true;
                        }
                        ui.add_space(4.0);
                        if ui
                            .add_sized([112.0, 24.0], egui::Button::new(RichText::new("Cancel").size(11.5)))
                            .clicked()
                        {
                            cancel = true;
                        }
                        ui.add_space(4.0);
                        if ui
                            .add_sized(
                                [112.0, 24.0],
                                egui::Button::new(RichText::new("Restore Defaults").size(11.5)),
                            )
                            .clicked()
                        {
                            reset = true;
                        }
                    });
                });
            });
        if reset {
            hidden.clear();
        }
        if done || reset {
            hidden.sort_unstable();
            hidden.dedup();
            self.prefs.rail_hidden = hidden;
            self.persist_chrome();
            self.dialog = Dialog::None;
        } else if cancel {
            self.dialog = Dialog::None;
        }
    }

    fn dlg_customize(&mut self, ctx: &Context) {
        egui::Window::new("Customize Workspace")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(430.0)
            .frame(
                theme::dialog_frame(ctx)
                    .fill(theme::CHROME)
                    .inner_margin(Margin::same(14)),
            )
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("ACCENT COLOUR")
                        .size(9.0)
                        .color(theme::TEXT_DIM),
                );
                ui.horizontal(|ui| {
                    for (i, (r, g, b)) in crate::ACCENTS.iter().enumerate() {
                        let color = Color32::from_rgb(*r, *g, *b);
                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::splat(22.0), egui::Sense::click());
                        ui.painter().circle_filled(rect.center(), 8.0, color);
                        if self.prefs.accent == i {
                            ui.painter().circle_stroke(
                                rect.center(),
                                10.0,
                                egui::Stroke::new(1.6, Color32::WHITE),
                            );
                        }
                        if resp.clicked() {
                            self.apply_accent_now(ctx, i);
                        }
                    }
                });
                ui.add_space(8.0);
                ui.label(
                    RichText::new("CODE TEXT SIZE")
                        .size(9.0)
                        .color(theme::TEXT_DIM),
                );
                ui.horizontal(|ui| {
                    for (i, label) in ["Small", "Medium", "Large"].iter().enumerate() {
                        if ui
                            .selectable_label(self.prefs.code_size == i, *label)
                            .clicked()
                        {
                            self.prefs.code_size = i;
                            theme::set_code_size(match i {
                                0 => 10.5,
                                2 => 15.0,
                                _ => 12.5,
                            });
                            self.persist_chrome();
                        }
                    }
                });
                ui.add_space(8.0);
                ui.label(
                    RichText::new("LINE NUMBER GUTTER")
                        .size(9.0)
                        .color(theme::TEXT_DIM),
                );
                ui.horizontal(|ui| {
                    for (i, (r, g, b)) in crate::GUTTER_SWATCHES.iter().enumerate() {
                        let color = Color32::from_rgb(*r, *g, *b);
                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::new(26.0, 20.0), egui::Sense::click());
                        ui.painter().rect_filled(rect, 2.0, color);
                        if self.prefs.gutter == i {
                            ui.painter().rect_stroke(
                                rect,
                                2.0,
                                egui::Stroke::new(1.6, Color32::WHITE),
                                egui::StrokeKind::Inside,
                            );
                        }
                        if resp.clicked() {
                            self.prefs.gutter = i;
                            theme::set_gutter_bg(color);
                            self.persist_chrome();
                        }
                    }
                    let mut custom = Color32::from_rgb(
                        self.prefs.gutter_custom[0],
                        self.prefs.gutter_custom[1],
                        self.prefs.gutter_custom[2],
                    );
                    if ui.color_edit_button_srgba(&mut custom).changed() {
                        self.prefs.gutter = crate::GUTTER_SWATCHES.len();
                        self.prefs.gutter_custom = [custom.r(), custom.g(), custom.b()];
                        theme::set_gutter_bg(custom);
                        self.persist_chrome();
                    }
                });
                ui.add_space(8.0);
                ui.label(RichText::new("CHROME").size(9.0).color(theme::TEXT_DIM));
                if ui.checkbox(&mut self.show_rail, "Left toolbar").changed() {
                    self.persist_chrome();
                }
                if ui.checkbox(&mut self.show_right, "Right panels").changed() {
                    self.persist_chrome();
                }
                if ui
                    .checkbox(&mut self.show_props, "Property inspector")
                    .changed()
                {
                    self.persist_chrome();
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button(RichText::new("Save as Workspace...").size(11.5))
                            .clicked()
                        {
                            self.dialog = Dialog::SaveWorkspace;
                        }
                        if ui
                            .button(RichText::new("Reset to Standard").size(11.5))
                            .clicked()
                        {
                            self.apply_workspace_by_name("Standard");
                        }
                        if ui
                            .button(RichText::new("Done").strong().size(11.5))
                            .clicked()
                        {
                            self.dialog = Dialog::None;
                        }
                    });
                });
            });
    }

    fn dlg_save_workspace(&mut self, ctx: &Context) {
        egui::Window::new("Save Workspace")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(340.0)
            .frame(
                theme::dialog_frame(ctx)
                    .fill(theme::CHROME)
                    .inner_margin(Margin::same(14)),
            )
            .show(ctx, |ui| {
                ui.label(RichText::new("NAME").size(9.0).color(theme::TEXT_DIM));
                ui.add(
                    egui::TextEdit::singleline(&mut self.d.ws_name)
                        .desired_width(f32::INFINITY)
                        .font(FontId::proportional(12.0)),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button(RichText::new("Save").strong().size(11.5))
                            .clicked()
                        {
                            let name = self.d.ws_name.clone();
                            self.save_current_workspace(&name);
                            self.dialog = Dialog::None;
                        }
                        if ui.button(RichText::new("Cancel").size(11.5)).clicked() {
                            self.dialog = Dialog::None;
                        }
                    });
                });
            });
    }

    fn dlg_manage_workspaces(&mut self, ctx: &Context) {
        egui::Window::new("Manage Workspaces")
            .collapsible(false)
            .resizable(true)
            .default_size(Vec2::new(420.0, 320.0))
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(theme::dialog_frame(ctx).fill(theme::CHROME).inner_margin(Margin::same(12)))
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("Switch, delete or reset workspace layouts. Built-ins are always available.")
                        .size(9.0)
                        .color(theme::TEXT_DIM),
                );
                ui.add_space(6.0);
                let builtin = ["Standard", "Developer", "Designer", "Coder"];
                let mut switch: Option<String> = None;
                let mut delete: Option<String> = None;
                for name in crate::workspace_names(&self.workspaces) {
                    let is_builtin = builtin.contains(&name.as_str());
                    let active = self.prefs.workspace == name;
                    ui.horizontal(|ui| {
                        ui.add_space(2.0);
                        let mark = if active { "*" } else { "o" };
                        ui.label(RichText::new(mark).size(11.0).color(if active { OK_GREEN } else { theme::TEXT_FAINT }));
                        ui.label(RichText::new(&name).size(11.5));
                        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                            if !is_builtin {
                                if ui.button(RichText::new("Delete").size(9.5).color(ERR_RED)).clicked() {
                                    delete = Some(name.clone());
                                }
                            }
                            if ui.button(RichText::new("Switch").size(9.5)).clicked() {
                                switch = Some(name.clone());
                            }
                        });
                    });
                }
                if let Some(name) = switch {
                    self.apply_workspace_by_name(&name);
                }
                if let Some(name) = delete {
                    self.delete_workspace(&name);
                }
                ui.add_space(6.0);
                if ui.button("Reset to Standard").clicked() {
                    self.apply_workspace_by_name("Standard");
                }
                ui.add_space(4.0);
                if ui.button("Close").clicked() {
                    self.dialog = Dialog::None;
                }
            });
    }

    fn dlg_define_servers(&mut self, ctx: &Context) {
        let mut save_close = false;
        let mut new_profile = false;
        let mut delete_profile = false;
        egui::Window::new("Define Servers")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(440.0)
            .frame(theme::dialog_frame(ctx).fill(theme::CHROME).inner_margin(Margin::same(14)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("PROFILE").size(9.0).color(theme::TEXT_DIM));
                    let current = self.ftp.active().name.clone();
                    ComboBox::from_id_salt("dw_srv_profile")
                        .selected_text(current)
                        .show_ui(ui, |ui| {
                            for i in 0..self.ftp.servers.len() {
                                let name = self.ftp.servers[i].name.clone();
                                ui.selectable_value(&mut self.ftp.active_server, i, name);
                            }
                        });
                    if ui.button(RichText::new("New").size(10.0)).clicked() {
                        new_profile = true;
                    }
                    if self.ftp.servers.len() > 1 && ui.button(RichText::new("Delete").size(10.0).color(ERR_RED)).clicked() {
                        delete_profile = true;
                    }
                });
                ui.add_space(8.0);
                egui::Grid::new("dw_srv_grid")
                    .num_columns(2)
                    .spacing([8.0, 6.0])
                    .show(ui, |ui| {
                        let s = self.ftp.active_mut();
                        let field = |ui: &mut Ui, label: &str, buf: &mut String, mono: bool| {
                            ui.label(RichText::new(label).size(9.0).color(theme::TEXT_DIM));
                            ui.add(
                                egui::TextEdit::singleline(buf)
                                    .desired_width(280.0)
                                    .font(if mono { FontId::monospace(10.5) } else { FontId::proportional(11.0) }),
                            );
                            ui.end_row();
                        };
                        field(ui, "SERVER NAME", &mut s.name, false);
                        ui.label(RichText::new("PROTOCOL").size(9.0).color(theme::TEXT_DIM));
                        ComboBox::from_id_salt("dw_srv_proto")
                            .selected_text(s.protocol.clone())
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut s.protocol, "SFTP".to_string(), "SFTP");
                                ui.selectable_value(&mut s.protocol, "FTP".to_string(), "FTP");
                                ui.selectable_value(&mut s.protocol, "FTPS".to_string(), "FTPS");
                            });
                        ui.end_row();
                        field(ui, "HOST", &mut s.host, true);
                        field(ui, "PORT", &mut s.port, true);
                        field(ui, "USERNAME", &mut s.username, true);
                        ui.label(RichText::new("PASSWORD").size(9.0).color(theme::TEXT_DIM));
                        ui.add(
                            egui::TextEdit::singleline(&mut s.password)
                                .password(true)
                                .desired_width(280.0)
                                .font(FontId::monospace(10.5)),
                        );
                        ui.end_row();
                        field(ui, "REMOTE FOLDER", &mut s.remote_path, true);
                        field(ui, "WEB URL", &mut s.web_url, true);
                    });
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Profiles are saved on this computer. Use Site > Connect to Server... to open the transfer window.")
                        .size(8.5)
                        .color(theme::TEXT_FAINT),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(RichText::new("Save").strong().size(11.5)).clicked() {
                            self.ftp.save_servers(&crate::config_dir());
                            self.toast("Server settings saved");
                            save_close = true;
                        }
                        if ui.button(RichText::new("Cancel").size(11.5)).clicked() {
                            save_close = true;
                        }
                    });
                });
            });
        if new_profile {
            let mut p = self.ftp.servers.last().cloned().unwrap_or_default();
            p.name = format!("Server {}", self.ftp.servers.len() + 1);
            p.host = String::new();
            self.ftp.servers.push(p);
            self.ftp.active_server = self.ftp.servers.len() - 1;
        }
        if delete_profile {
            self.ftp.servers.remove(self.ftp.active_server);
            self.ftp.active_server = self.ftp.active_server.min(self.ftp.servers.len() - 1);
        }
        if save_close {
            self.dialog = Dialog::None;
        }
    }
}

// ---------------------------------------------------------------- helpers

fn esc_attr(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
}

fn color32_from_hex(s: &str) -> Color32 {
    let t = s.trim().trim_start_matches('#');
    let v = u32::from_str_radix(t, 16).unwrap_or(0x333333);
    match t.len() {
        3 => {
            let r = ((v >> 8) & 0xf) as u8;
            let g = ((v >> 4) & 0xf) as u8;
            let b = (v & 0xf) as u8;
            Color32::from_rgb((r << 4) | r, (g << 4) | g, (b << 4) | b)
        }
        _ => Color32::from_rgb(
            ((v >> 16) & 0xff) as u8,
            ((v >> 8) & 0xff) as u8,
            (v & 0xff) as u8,
        ),
    }
}

fn hex_from_color32(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

impl App {
    // ---------------------------------------------------------- FTP client

    fn dlg_connect_server(&mut self, ctx: &Context) {
        let local: Vec<(String, u64)> = self
            .files
            .iter()
            .filter(|f| !f.dir && f.kind <= 2)
            .filter_map(|f| {
                std::fs::metadata(&f.path)
                    .ok()
                    .map(|m| (f.name.clone(), m.len()))
            })
            .collect();
        egui::Window::new("Connect to Server (FileZilla-style)")
            .collapsible(false)
            .resizable(true)
            .default_size(Vec2::new(940.0, 640.0))
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(
                theme::dialog_frame(ctx)
                    .fill(theme::CHROME)
                    .inner_margin(Margin::same(12)),
            )
            .show(ctx, |ui| {
                // ---- connection bar
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Profile").size(9.0).color(theme::TEXT_DIM));
                    let current = self.ftp.active().name.clone();
                    ComboBox::from_id_salt("dw_ftp_profile")
                        .selected_text(current)
                        .show_ui(ui, |ui| {
                            for i in 0..self.ftp.servers.len() {
                                let name = self.ftp.servers[i].name.clone();
                                ui.selectable_value(&mut self.ftp.active_server, i, name);
                            }
                        });
                    let srv = self.ftp.active_mut();
                    ui.label(RichText::new("Host").size(9.0).color(theme::TEXT_DIM));
                    ui.add(
                        egui::TextEdit::singleline(&mut srv.host)
                            .desired_width(120.0)
                            .font(FontId::monospace(10.0)),
                    );
                    ui.label(RichText::new("Port").size(9.0).color(theme::TEXT_DIM));
                    ui.add(
                        egui::TextEdit::singleline(&mut srv.port)
                            .desired_width(44.0)
                            .font(FontId::monospace(10.0)),
                    );
                    ui.label(RichText::new("User").size(9.0).color(theme::TEXT_DIM));
                    ui.add(
                        egui::TextEdit::singleline(&mut srv.username)
                            .desired_width(80.0)
                            .font(FontId::monospace(10.0)),
                    );
                    ui.label(RichText::new("Pass").size(9.0).color(theme::TEXT_DIM));
                    ui.add(
                        egui::TextEdit::singleline(&mut srv.password)
                            .password(true)
                            .desired_width(80.0)
                            .font(FontId::monospace(10.0)),
                    );
                    let label = if self.ftp.connected {
                        "Disconnect"
                    } else if self.ftp.connecting_until.is_some() {
                        "Connecting..."
                    } else {
                        "Quickconnect"
                    };
                    if ui.button(RichText::new(label).size(10.5)).clicked() {
                        if self.ftp.connected {
                            self.ftp.disconnect();
                        } else {
                            let now = ui.ctx().input(|i| i.time);
                            self.ftp.connect(now);
                        }
                    }
                });
                let ok = self.ftp.connected;
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("Status: {}", self.ftp.status))
                            .size(9.5)
                            .color(if ok { OK_GREEN } else { theme::TEXT_DIM }),
                    );
                });
                ui.add_space(6.0);
                ui.columns(3, |cols| {
                    // ---- local pane
                    cols[0].label(
                        RichText::new(format!("LOCAL SITE - {}", self.site_name))
                            .size(9.0)
                            .color(theme::TEXT_DIM),
                    );
                    cols[0].horizontal(|ui| {
                        if ui.small_button("Select all").clicked() {
                            self.ftp.selected_local =
                                local.iter().map(|(n, _)| n.clone()).collect();
                        }
                        if ui.small_button("Refresh").clicked() {
                            self.scan_files();
                        }
                    });
                    ScrollArea::vertical()
                        .id_salt("dw_ftp_local")
                        .max_height(300.0)
                        .show(&mut cols[0], |ui| {
                            for (name, size) in &local {
                                let selected = self.ftp.selected_local.contains(name);
                                let label = RichText::new(format!("{name}    {size} B"))
                                    .monospace()
                                    .size(9.5);
                                if ui.selectable_label(selected, label).clicked() {
                                    if selected {
                                        self.ftp.selected_local.remove(name);
                                    } else {
                                        self.ftp.selected_local.insert(name.clone());
                                    }
                                }
                            }
                        });

                    // ---- middle arrows
                    cols[1].vertical_centered(|ui| {
                        ui.add_space(40.0);
                        let mut arrow =
                            |ui: &mut Ui,
                             label: &str,
                             enabled: bool,
                             act: &mut dyn FnMut(&mut Self)| {
                                ui.add_enabled_ui(enabled, |ui| {
                                    if ui.button(RichText::new(label).size(13.0)).clicked() {
                                        act(self);
                                    }
                                });
                            };
                        arrow(ui, "Upload >", ok, &mut |s: &mut Self| {
                            s.ftp.upload_selected()
                        });
                        arrow(ui, "< Download", ok, &mut |s| s.ftp.download_selected());
                        arrow(ui, "x Delete", ok, &mut |s| s.ftp.delete_selected_remote());
                    });

                    // ---- remote pane
                    cols[2].label(
                        RichText::new(format!(
                            "REMOTE SITE - {}{}",
                            self.ftp.active().host,
                            if ok {
                                self.ftp.remote_path.as_str()
                            } else {
                                ""
                            }
                        ))
                        .size(9.0)
                        .color(theme::TEXT_DIM),
                    );
                    if ok {
                        cols[2].horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.d.mkdir_buf)
                                    .desired_width(110.0)
                                    .font(FontId::monospace(10.0)),
                            );
                            if ui.small_button("New folder").clicked() {
                                self.ftp.mkdir(&self.d.mkdir_buf.clone());
                            }
                            if ui.small_button("Refresh").clicked() {
                                self.ftp.remote_tree = None;
                                let now = ui.ctx().input(|i| i.time);
                                self.ftp.connecting_until = Some(now); // re-populate immediately
                                self.ftp.tick(now);
                                self.ftp.log("Remote list refreshed");
                            }
                        });
                        ScrollArea::vertical()
                            .id_salt("dw_ftp_remote")
                            .max_height(300.0)
                            .show(&mut cols[2], |ui| {
                                if let Some(tree) = &self.ftp.remote_tree {
                                    for (path, depth, node) in remote_rows(tree, "") {
                                        let selected = self.ftp.selected_remote.contains(&path);
                                        let icon = if node.dir { "/" } else { "-" };
                                        let size = if node.dir {
                                            String::new()
                                        } else {
                                            format!("{} B", node.size)
                                        };
                                        let row = RichText::new(format!(
                                            "{:indent$}{icon} {}    {}",
                                            "",
                                            node.name,
                                            size,
                                            indent = depth * 2 + 1
                                        ))
                                        .monospace()
                                        .size(9.5);
                                        if ui.selectable_label(selected, row).clicked() {
                                            if selected {
                                                self.ftp.selected_remote.remove(&path);
                                            } else {
                                                self.ftp.selected_remote.insert(path);
                                            }
                                        }
                                    }
                                } else {
                                    ui.label(
                                        RichText::new("Empty remote folder.")
                                            .size(9.5)
                                            .color(theme::TEXT_FAINT),
                                    );
                                }
                            });
                    } else {
                        cols[2].add_space(60.0);
                        cols[2].vertical_centered(|ui| {
                            ui.label(
                                RichText::new("Not connected.")
                                    .size(11.0)
                                    .color(theme::TEXT_FAINT),
                            );
                            ui.label(
                                RichText::new("Quickconnect to browse the remote site.")
                                    .size(8.5)
                                    .color(theme::TEXT_FAINT),
                            );
                        });
                    }
                });

                // ---- transfer queue
                ui.add_space(6.0);
                ui.label(
                    RichText::new("TRANSFER QUEUE")
                        .size(9.0)
                        .color(theme::TEXT_DIM),
                );
                if self.ftp.queue.is_empty() {
                    ui.label(
                        RichText::new("No transfers.")
                            .size(9.0)
                            .color(theme::TEXT_FAINT),
                    );
                } else {
                    ScrollArea::vertical()
                        .id_salt("dw_ftp_queue")
                        .max_height(90.0)
                        .show(ui, |ui| {
                            for q in &self.ftp.queue {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(if q.dir == "upload" { "^" } else { "v" })
                                            .size(10.0)
                                            .color(INFO_BLUE),
                                    );
                                    ui.label(RichText::new(&q.name).monospace().size(9.5));
                                    ui.add(
                                        egui::ProgressBar::new(q.pct as f32 / 100.0)
                                            .desired_width(140.0)
                                            .show_percentage()
                                            .animate(false),
                                    );
                                });
                            }
                        });
                }

                // ---- log
                ui.add_space(4.0);
                ui.label(RichText::new("LOG").size(9.0).color(theme::TEXT_DIM));
                ScrollArea::vertical()
                    .id_salt("dw_ftp_log")
                    .max_height(84.0)
                    .show(ui, |ui| {
                        for line in &self.ftp.log {
                            ui.label(
                                RichText::new(line)
                                    .monospace()
                                    .size(9.0)
                                    .color(theme::TEXT_DIM),
                            );
                        }
                    });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button(RichText::new("Close").strong().size(11.5))
                            .clicked()
                        {
                            self.ftp.save_servers(&crate::config_dir());
                            self.dialog = Dialog::None;
                        }
                    });
                });
            });
    }

    // ---------------------------------------------------------- AI assistant

    fn dlg_ai_assistant(&mut self, ctx: &Context) {
        egui::Window::new("AI Assistant")
            .collapsible(false)
            .resizable(true)
            .default_size(Vec2::new(560.0, 520.0))
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(theme::dialog_frame(ctx).fill(theme::CHROME).inner_margin(Margin::same(14)))
            .show(ctx, |ui| {
                self.ai.ensure_models();
                ui.label(RichText::new("PROVIDER").size(9.0).color(theme::TEXT_DIM));
                for (value, label) in [
                    (0u8, "Offline demo - no keys, works instantly"),
                    (1, "Ollama (local server)"),
                    (2, "Remote API (OpenAI-compatible)"),
                ] {
                    ui.radio_value(&mut self.ai.provider, value, RichText::new(label).size(11.0));
                }
                ui.add_space(6.0);
                match self.ai.provider {
                    1 => {
                        ui.label(
                            RichText::new("Point this at any Ollama-compatible server, on this computer or on your network. The answer streams in as it is written, so you can watch it think and type.")
                                .size(9.0)
                                .color(theme::TEXT_FAINT),
                        );
                        ui.add_space(2.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Server").size(9.5).color(theme::TEXT_DIM));
                            ui.add(
                                egui::TextEdit::singleline(&mut self.ai.ollama_host)
                                    .desired_width(240.0)
                                    .font(FontId::monospace(10.5)),
                            );
                            if ui
                                .button(RichText::new("Check server & model").size(10.0))
                                .on_hover_text("Says whether the server answers and whether the chosen model is pulled")
                                .clicked()
                            {
                                self.ai_test = self.ai.test_connection();
                                self.ai.save(&crate::config_dir());
                            }
                        });
                        if model_picker(ui, &mut self.ai, 1, "assistant") {
                            self.ai.save(&crate::config_dir());
                        }
                        ui.horizontal(|ui| {
                            if wait_picker(ui, &mut self.ai, "assistant") {
                                self.ai.save(&crate::config_dir());
                            }
                            if thinking_toggle(ui, &mut self.ai) {
                                self.ai.save(&crate::config_dir());
                            }
                        });
                    }
                    2 => {
                        ui.label(
                            RichText::new("Any OpenAI-compatible /chat/completions endpoint works.")
                                .size(9.0)
                                .color(theme::TEXT_FAINT),
                        );
                        ui.add_space(2.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("API base").size(9.5).color(theme::TEXT_DIM));
                            ui.add(
                                egui::TextEdit::singleline(&mut self.ai.remote_base)
                                    .desired_width(300.0)
                                    .font(FontId::monospace(10.5)),
                            );
                        });
                        if model_picker(ui, &mut self.ai, 2, "assistant") {
                            self.ai.save(&crate::config_dir());
                        }
                        ui.horizontal(|ui| {
                            if wait_picker(ui, &mut self.ai, "assistant-remote") {
                                self.ai.save(&crate::config_dir());
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Key    ").size(9.5).color(theme::TEXT_DIM));
                            ui.add(
                                egui::TextEdit::singleline(&mut self.ai.remote_key)
                                    .password(true)
                                    .hint_text("sk-... (optional for local servers)")
                                    .desired_width(220.0)
                                    .font(FontId::monospace(10.5)),
                            );
                            if ui
                                .button(RichText::new("Check server & model").size(10.0))
                                .on_hover_text("Says whether the API answers and whether the chosen model is listed")
                                .clicked()
                            {
                                self.ai_test = self.ai.test_connection();
                                self.ai.save(&crate::config_dir());
                            }
                        });
                    }
                    _ => {
                        ui.label(
                            RichText::new("WebCraft builds a complete four-page site from your description - instantly, no account, no network.")
                                .size(9.5)
                                .color(theme::TEXT_FAINT),
                        );
                    }
                }
                ui.add_space(8.0);
                ui.label(RichText::new("DESCRIBE THE WEBSITE").size(9.0).color(theme::TEXT_DIM));
                ui.add(
                    egui::TextEdit::multiline(&mut self.ai.prompt)
                        .hint_text("e.g. a two-person architecture studio in Porto, with a project portfolio")
                        .desired_rows(3)
                        .desired_width(f32::INFINITY)
                        .font(FontId::proportional(11.5)),
                );
                ui.horizontal_wrapped(|ui| {
                    let chips = [
                        "a waxed canvas goods shop",
                        "a neighbourhood coffee roastery",
                        "a two-principal architecture studio",
                        "a pottery workshop with classes",
                    ];
                    for chip in chips {
                        if ui.small_button(chip).clicked() {
                            self.ai.prompt = chip.to_string();
                        }
                    }
                });
                ui.add_space(10.0);
                ui.label(
                    RichText::new("WHERE THE WEBSITE WILL BE SAVED")
                        .size(9.0)
                        .color(theme::TEXT_DIM),
                );
                let dest = self.ai.resolve_dir(&self.root);
                let dest_text = dest.display().to_string();
                egui::Frame::NONE
                    .fill(theme::PANEL_ALT)
                    .stroke(Stroke::new(1.0, theme::WELCOME_LINE))
                    .inner_margin(Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(
                            egui::Label::new(
                                RichText::new(&dest_text)
                                    .monospace()
                                    .size(10.0)
                                    .color(theme::TEXT),
                            )
                            .wrap(),
                        );
                        ui.add_space(3.0);
                        ui.horizontal(|ui| {
                            if ui
                                .button(RichText::new("Choose folder…").size(10.0))
                                .on_hover_text("Pick the folder the finished website should go into")
                                .clicked()
                            {
                                self.dialog = Dialog::AiBuildLocation;
                            }
                            if ui
                                .button(RichText::new("Open folder").size(10.0))
                                .on_hover_text("Show this folder in the file browser")
                                .clicked()
                            {
                                self.show_folder(&dest);
                            }
                            if ui
                                .button(RichText::new("Use the open site").size(10.0))
                                .clicked()
                            {
                                self.ai.save_dir = self.root.display().to_string();
                                self.ai.save(&crate::config_dir());
                            }
                        });
                    });
                if let Some(last) = self.ai.last_saved.clone() {
                    ui.add_space(3.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new("Last website saved in")
                                .size(9.0)
                                .color(theme::TEXT_FAINT),
                        );
                        ui.label(
                            RichText::new(last.display().to_string())
                                .monospace()
                                .size(9.0)
                                .color(theme::TEXT_DIM),
                        );
                        if ui.button(RichText::new("Open").size(9.0)).clicked() {
                            self.show_folder(&last);
                        }
                    });
                } else {
                    ui.add_space(3.0);
                    if ui
                        .button(RichText::new("Find an earlier AI test site").size(9.0))
                        .on_hover_text("Look in the sites you opened recently for pages WebCraft built earlier")
                        .clicked()
                    {
                        self.find_earlier_ai_site();
                    }
                }
                ui.add_space(8.0);
                let status_color = match self.ai.status_kind {
                    1 => OK_GREEN,
                    2 => WARN_AMBER,
                    3 => ERR_RED,
                    _ => theme::TEXT_DIM,
                };
                ui.label(RichText::new(&self.ai.status).size(9.5).color(status_color));
                if !self.ai.log.is_empty() {
                    ui.add_space(2.0);
                    egui::Frame::NONE
                        .fill(theme::PANEL_ALT)
                        .inner_margin(Margin::symmetric(6, 4))
                        .show(ui, |ui| {
                            ScrollArea::vertical()
                                .id_salt("dw_ai_activity")
                                .max_height(62.0)
                                .stick_to_bottom(true)
                                .show(ui, |ui| {
                                    for line in &self.ai.log {
                                        ui.label(
                                            RichText::new(line)
                                                .monospace()
                                                .size(8.5)
                                                .color(theme::TEXT_DIM),
                                        );
                                    }
                                });
                        });
                }
                ai_live_stream(ui, &self.ai);
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui
                        .button(RichText::new("Build website").strong().size(12.0))
                        .on_hover_text("Choose the folder, then generate index.html, about.html, contact.html and styles.css there")
                        .clicked()
                    {
                        self.ai.save(&crate::config_dir());
                        self.open_ai_build_location();
                    }
                    ui.add_enabled_ui(!self.ai.snapshot.is_empty(), |ui| {
                        if ui.button(RichText::new("Restore pre-AI snapshot").size(10.5)).clicked() {
                            self.ai_restore_snapshot();
                        }
                    });
                });
                ui.add_space(4.0);
                ui.label(
                    RichText::new("WebCraft asks you to confirm the folder before every build. It writes the four files there, opens that folder in the editor, and keeps a snapshot of the files it replaced so you can roll back.")
                        .size(8.5)
                        .color(theme::TEXT_FAINT),
                );
                ui.add_space(6.0);
                if ui.button("Close").clicked() {
                    self.ai.save(&crate::config_dir());
                    self.dialog = Dialog::None;
                }
            });
    }

    /// Ask once, plainly, where the finished website should live. The person
    /// confirms the exact folder, and that same folder is revealed afterwards.
    fn dlg_ai_build_location(&mut self, ctx: &Context) {
        let mut browse = false;
        let mut build = false;
        let mut cancel = false;
        let mut use_open_site = false;
        egui::Window::new("Where should WebCraft save the website?")
            .collapsible(false)
            .resizable(false)
            .default_width(600.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(theme::dialog_frame(ctx).fill(theme::CHROME).inner_margin(Margin::same(14)))
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(
                        "WebCraft is about to make a complete website from your description. Choose the folder where you want to find it later — it opens there when it is ready.",
                    )
                    .size(10.0)
                    .color(theme::TEXT_DIM),
                );
                ui.add_space(10.0);
                ui.label(
                    RichText::new("SAVE THE WEBSITE IN")
                        .size(9.0)
                        .color(theme::TEXT_DIM),
                );
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.ai.save_dir)
                            .desired_width(430.0)
                            .hint_text("C:\\Users\\you\\Documents\\my-new-site")
                            .font(FontId::monospace(10.5)),
                    );
                    if ui
                        .button(RichText::new("Browse…").size(11.0))
                        .on_hover_text("Pick an existing folder or make a new one")
                        .clicked()
                    {
                        browse = true;
                    }
                });
                ui.add_space(4.0);
                if ui
                    .button(RichText::new("Use the site that is open").size(9.5))
                    .on_hover_text("This is the folder shown behind this window")
                    .clicked()
                {
                    use_open_site = true;
                }
                ui.add_space(8.0);

                let resolved = self.ai.resolve_dir(&self.root);
                let is_file = resolved.exists() && !resolved.is_dir();
                let existing: Vec<String> = ["index.html", "about.html", "contact.html", "styles.css"]
                    .iter()
                    .filter(|name| resolved.join(name).is_file())
                    .map(|name| name.to_string())
                    .collect();
                egui::Frame::NONE
                    .fill(theme::PANEL_ALT)
                    .stroke(Stroke::new(1.0, theme::WELCOME_LINE))
                    .inner_margin(Margin::same(9))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new(format!("FULL PATH  {}", resolved.display()))
                                .monospace()
                                .size(9.5)
                                .color(theme::TEXT_DIM),
                        );
                        ui.add_space(4.0);
                        if is_file {
                            ui.label(
                                RichText::new("That is a file, not a folder. Choose a folder instead.")
                                    .size(10.0)
                                    .color(ERR_RED),
                            );
                        } else if !resolved.exists() {
                            ui.label(
                                RichText::new("This folder does not exist yet. WebCraft will create it.")
                                    .size(10.0)
                                    .color(INFO_BLUE),
                            );
                        } else {
                            ui.label(
                                RichText::new("Files WebCraft will write here: index.html, about.html, contact.html and styles.css.")
                                    .size(10.0)
                                    .color(theme::TEXT),
                            );
                        }
                        if !existing.is_empty() {
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(format!(
                                    "These files already exist and will be replaced: {}. A pre-AI snapshot lets you undo.",
                                    existing.join(", ")
                                ))
                                .size(9.5)
                                .color(WARN_AMBER),
                            );
                        }
                    });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        let ready = !is_file && !self.ai.save_dir.trim().is_empty();
                        if ui
                            .add_enabled(
                                ready,
                                egui::Button::new(RichText::new("Build here").strong().size(11.5)),
                            )
                            .clicked()
                        {
                            build = true;
                        }
                        if ui.button(RichText::new("Cancel").size(11.5)).clicked() {
                            cancel = true;
                        }
                        ui.label(
                            RichText::new("Nothing is written until you press Build here.")
                                .size(9.0)
                                .color(theme::TEXT_FAINT),
                        );
                    });
                });
            });
        if browse {
            let start = self.ai.resolve_dir(&self.root);
            let start = if start.is_dir() {
                start
            } else {
                self.root.clone()
            };
            if let Some(dir) = rfd::FileDialog::new().set_directory(start).pick_folder() {
                self.ai.save_dir = dir.display().to_string();
                self.ai.save(&crate::config_dir());
            }
        }
        if use_open_site {
            self.ai.save_dir = self.root.display().to_string();
            self.ai.save(&crate::config_dir());
        }
        if build {
            self.ai_build_here();
        } else if cancel {
            self.dialog = Dialog::AiAssistant;
        }
    }

    fn dlg_ai_settings(&mut self, ctx: &Context) {
        egui::Window::new("AI Provider Settings")
            .collapsible(false)
            .resizable(false)
            .default_width(560.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(theme::dialog_frame(ctx).fill(theme::CHROME).inner_margin(Margin::same(14)))
            .show(ctx, |ui| {
                self.ai.ensure_models();
                ui.label(
                    RichText::new("Choose who answers when WebCraft asks for help. Everything here stays on this computer.")
                        .size(10.0)
                        .color(theme::TEXT_DIM),
                );
                ui.add_space(8.0);
                ui.label(RichText::new("PROVIDER").size(9.0).color(theme::TEXT_DIM));
                for (value, label) in [
                    (0u8, "Offline demo — no keys, works instantly"),
                    (1, "Ollama — a model running on this computer"),
                    (2, "Paid API — any OpenAI-compatible key"),
                ] {
                    ui.radio_value(&mut self.ai.provider, value, RichText::new(label).size(11.5));
                }
                ui.add_space(8.0);
                match self.ai.provider {
                    1 => {
                        ui.label(
                            RichText::new("Install Ollama or point at a server on your network, then pull the model you want to use. Check server & model says whether it can see that model.")
                                .size(9.5)
                                .color(theme::TEXT_FAINT),
                        );
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Server").size(10.0).color(theme::TEXT_DIM));
                            ui.add(
                                egui::TextEdit::singleline(&mut self.ai.ollama_host)
                                    .desired_width(300.0)
                                    .font(FontId::monospace(11.0)),
                            );
                        });
                        if model_picker(ui, &mut self.ai, 1, "settings") {
                            self.ai.save(&crate::config_dir());
                        }
                        ui.horizontal(|ui| {
                            if wait_picker(ui, &mut self.ai, "settings") {
                                self.ai.save(&crate::config_dir());
                            }
                            if thinking_toggle(ui, &mut self.ai) {
                                self.ai.save(&crate::config_dir());
                            }
                        });
                        ui.label(
                            RichText::new("A model name is enough — the list fills in when the server answers. The wait limit counts silence, not the whole reply, so a long answer is not cut off.")
                                .size(9.0)
                                .color(theme::TEXT_FAINT),
                        );
                    }
                    2 => {
                        ui.label(
                            RichText::new("Works with OpenAI, OpenRouter, Groq, Together, or a local OpenAI-compatible server.")
                                .size(9.5)
                                .color(theme::TEXT_FAINT),
                        );
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("API base").size(10.0).color(theme::TEXT_DIM));
                            ui.add(
                                egui::TextEdit::singleline(&mut self.ai.remote_base)
                                    .desired_width(340.0)
                                    .font(FontId::monospace(11.0)),
                            );
                        });
                        if model_picker(ui, &mut self.ai, 2, "settings") {
                            self.ai.save(&crate::config_dir());
                        }
                        ui.horizontal(|ui| {
                            if wait_picker(ui, &mut self.ai, "settings-remote") {
                                self.ai.save(&crate::config_dir());
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("API key").size(10.0).color(theme::TEXT_DIM));
                            ui.add(
                                egui::TextEdit::singleline(&mut self.ai.remote_key)
                                    .password(true)
                                    .hint_text("sk-… (stored locally)")
                                    .desired_width(300.0)
                                    .font(FontId::monospace(11.0)),
                            );
                        });
                    }
                    _ => {
                        ui.label(
                            RichText::new("The offline demo writes a complete four-page site with no network and no account. Switch to Ollama or a paid API whenever you like.")
                                .size(9.5)
                                .color(theme::TEXT_FAINT),
                        );
                    }
                }
                ui.add_space(8.0);
                let status_color = match self.ai.status_kind {
                    1 => OK_GREEN,
                    2 => WARN_AMBER,
                    3 => ERR_RED,
                    _ => theme::TEXT_DIM,
                };
                ui.label(RichText::new(&self.ai.status).size(9.5).color(status_color));
                if !self.ai.log.is_empty() {
                    ui.add_space(2.0);
                    egui::Frame::NONE
                        .fill(theme::PANEL_ALT)
                        .inner_margin(Margin::symmetric(6, 4))
                        .show(ui, |ui| {
                            ScrollArea::vertical()
                                .id_salt("dw_ai_activity")
                                .max_height(62.0)
                                .stick_to_bottom(true)
                                .show(ui, |ui| {
                                    for line in &self.ai.log {
                                        ui.label(
                                            RichText::new(line)
                                                .monospace()
                                                .size(8.5)
                                                .color(theme::TEXT_DIM),
                                        );
                                    }
                                });
                        });
                }
                ai_live_stream(ui, &self.ai);
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button(RichText::new("Save").strong().size(11.5)).clicked() {
                        self.ai.save(&crate::config_dir());
                        self.ai.status = format!("Saved — using {}.", self.ai.provider_name());
                        self.ai.status_kind = 1;
                        self.toast("AI provider saved");
                    }
                    if ui
                        .button(RichText::new("Check server & model").size(11.0))
                        .on_hover_text("Says whether the server answers and whether the chosen model is ready")
                        .clicked()
                    {
                        self.ai.save(&crate::config_dir());
                        self.ai_test = self.ai.test_connection();
                    }
                    if ui.button(RichText::new("Open AI Assistant…").size(11.0)).clicked() {
                        self.ai.save(&crate::config_dir());
                        self.dialog = Dialog::AiAssistant;
                    }
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(RichText::new("Close").size(11.0)).clicked() {
                            self.ai.save(&crate::config_dir());
                            self.dialog = Dialog::None;
                        }
                    });
                });
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!(
                        "Saved in {} — keys never leave this machine except to the provider you picked.",
                        crate::config_dir().join("webcraft-ai.json").display()
                    ))
                    .size(8.5)
                    .color(theme::TEXT_FAINT),
                );
            });
    }

    fn dlg_shortcuts(&mut self, ctx: &Context) {
        const ROWS: &[(&str, &str)] = &[
            ("Save", "Ctrl+S"),
            ("Save all", "Ctrl+Shift+S"),
            ("Undo / redo", "Ctrl+Z / Ctrl+Y"),
            ("Find", "Ctrl+F"),
            ("Find in files", "Ctrl+Shift+F"),
            ("Find next / previous", "F3 / Shift+F3"),
            ("New document", "Ctrl+N"),
            ("Open folder / file", "Ctrl+O / Ctrl+Shift+O"),
            ("Close tab", "Ctrl+W"),
            ("Code / Split / Design", "Ctrl+1 / 2 / 3  (or Alt)"),
            ("Zoom in / out / 100%", "Ctrl+= / Ctrl+- / Ctrl+0"),
            ("Refresh design view", "F5"),
            ("Preview in browser", "F12"),
            ("Fullscreen design view", "F11"),
            ("Live view (hide outlines)", "Alt+F12"),
            ("Rulers", "Ctrl+Alt+R"),
            ("New AP Div", "Ctrl+Alt+D"),
            ("Page properties", "Ctrl+J"),
            ("Quick Tag Editor", "Ctrl+T"),
            ("Select parent / child tag", "Ctrl+[ / Ctrl+]"),
            ("Start typing in the page", "Enter"),
            (
                "Finish typing in the page",
                "Enter / Shift+Enter for a line break",
            ),
            ("Bold / Italic", "Ctrl+B / Ctrl+I"),
            (
                "Increase / decrease font size",
                "Ctrl+Shift+> / Ctrl+Shift+<",
            ),
            ("Heading 1–6 / Paragraph", "Ctrl+Alt+1…6 / Ctrl+Alt+0"),
            ("Align left / center", "Ctrl+Shift+L / Ctrl+Shift+C"),
            ("Align right / justify", "Ctrl+Shift+R / Ctrl+Shift+J"),
            ("Indent / outdent", "Ctrl+Alt+] / Ctrl+Alt+["),
            ("Duplicate element", "Ctrl+D"),
            ("Delete selected element", "Delete"),
            ("Connect to server", "Ctrl+Alt+S"),
            ("Put site to server", "Ctrl+Shift+U"),
            ("AI Assistant", "Ctrl+Alt+A"),
            ("Nudge selection", "Arrow keys (Shift = 10px)"),
        ];
        egui::Window::new("Keyboard Shortcuts")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(560.0)
            .frame(
                theme::dialog_frame(ctx)
                    .fill(theme::CHROME)
                    .inner_margin(Margin::same(14)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(520.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        egui::Grid::new("dw_shortcuts")
                            .num_columns(2)
                            .spacing([18.0, 6.0])
                            .show(ui, |ui| {
                                for (action, keys) in ROWS {
                                    ui.label(RichText::new(*action).size(10.5).color(theme::TEXT));
                                    ui.with_layout(
                                        Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(
                                                RichText::new(*keys)
                                                    .monospace()
                                                    .size(10.0)
                                                    .color(theme::TEXT_DIM),
                                            );
                                        },
                                    );
                                    ui.end_row();
                                }
                            });
                    });
                ui.add_space(6.0);
                if ui.button("Close").clicked() {
                    self.dialog = Dialog::None;
                }
            });
    }

    fn dlg_quick_tag(&mut self, ctx: &Context) {
        let mut apply = false;
        egui::Window::new("Quick Tag Editor")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(460.0)
            .frame(theme::dialog_frame(ctx).fill(theme::CHROME).inner_margin(Margin::same(14)))
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("EDIT THE SELECTED TAG")
                        .size(9.0)
                        .color(theme::TEXT_DIM),
                );
                ui.add_space(3.0);
                let resp = ui.add(
                    egui::TextEdit::multiline(&mut self.d.quick_tag)
                        .desired_width(f32::INFINITY)
                        .desired_rows(2)
                        .font(FontId::monospace(11.5))
                        .margin(Margin::symmetric(6, 5)),
                );
                resp.request_focus();
                // Enter (or Ctrl+Enter) applies; Shift+Enter keeps a line
                // break for a long tag, and Escape closes without changes.
                let enter = ctx.input(|i| i.key_pressed(egui::Key::Enter));
                let shift = ctx.input(|i| i.modifiers.shift);
                if enter && !shift {
                    apply = true;
                }
                if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                    self.dialog = Dialog::None;
                }
                if !self.d.quick_tag_note.is_empty() {
                    ui.add_space(3.0);
                    ui.label(
                        RichText::new(&self.d.quick_tag_note)
                            .size(9.5)
                            .color(Color32::from_rgb(0xe0, 0x8a, 0x6a)),
                    );
                }
                ui.label(
                    RichText::new(
                        "Change the tag name, class, id or any attribute. The page text and the closing tag are kept in step.",
                    )
                    .size(9.0)
                    .color(theme::TEXT_FAINT),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button(RichText::new("Apply").strong().size(11.5))
                            .clicked()
                        {
                            apply = true;
                        }
                        if ui.button(RichText::new("Cancel").size(11.5)).clicked() {
                            self.dialog = Dialog::None;
                        }
                    });
                });
            });
        if apply {
            self.apply_quick_tag();
        }
    }

    fn dlg_rename_file(&mut self, ctx: &Context) {
        egui::Window::new("Rename File")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(360.0)
            .frame(
                theme::dialog_frame(ctx)
                    .fill(theme::CHROME)
                    .inner_margin(Margin::same(14)),
            )
            .show(ctx, |ui| {
                ui.label(RichText::new("NEW NAME").size(9.0).color(theme::TEXT_DIM));
                ui.add(
                    egui::TextEdit::singleline(&mut self.d.rename_buf)
                        .desired_width(f32::INFINITY)
                        .font(FontId::monospace(11.0)),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button(RichText::new("Rename").strong().size(11.5))
                            .clicked()
                        {
                            if let Some(target) = self.d.rename_target.take() {
                                let new_name = self.d.rename_buf.clone();
                                self.rename_path(&target, &new_name);
                            }
                            self.dialog = Dialog::None;
                        }
                        if ui.button(RichText::new("Cancel").size(11.5)).clicked() {
                            self.dialog = Dialog::None;
                        }
                    });
                });
            });
    }

    fn dlg_new_file(&mut self, ctx: &Context) {
        egui::Window::new("New File")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(360.0)
            .frame(
                theme::dialog_frame(ctx)
                    .fill(theme::CHROME)
                    .inner_margin(Margin::same(14)),
            )
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("NAME (INCLUDE THE EXTENSION)")
                        .size(9.0)
                        .color(theme::TEXT_DIM),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut self.d.new_file_name)
                        .hint_text("page.html / styles.css / app.js")
                        .desired_width(f32::INFINITY)
                        .font(FontId::monospace(11.0)),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button(RichText::new("Create").strong().size(11.5))
                            .clicked()
                        {
                            let name = self.d.new_file_name.clone();
                            self.new_file_in_panel(&name);
                            self.dialog = Dialog::None;
                        }
                        if ui.button(RichText::new("Cancel").size(11.5)).clicked() {
                            self.dialog = Dialog::None;
                        }
                    });
                });
            });
    }

    // ---------------------------------------------------------- element context menu

    fn dlg_import_site(&mut self, ctx: &Context) {
        // The dialog answers the person's main question: "where is my project
        // folder?" They can type or paste the path, browse to it, or drop the
        // folder on the window; the summary below the box says what was found
        // before anything is opened.
        let mut do_scan = false;
        let mut do_import = false;
        egui::Window::new("Import Site Folder")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(560.0)
            .frame(
                theme::dialog_frame(ctx)
                    .fill(theme::CHROME)
                    .inner_margin(Margin::same(14)),
            )
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(
                        "Point WebCraft at the folder that holds your website — the HTML pages, stylesheets, scripts and images. The site is opened where it lives, so every edit is saved straight back into those files.",
                    )
                    .size(10.0)
                    .color(theme::TEXT_DIM),
                );
                ui.add_space(10.0);
                ui.label(RichText::new("PROJECT FOLDER").size(9.0).color(theme::TEXT_DIM));
                ui.horizontal(|ui| {
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.d.import_path)
                            .desired_width(368.0)
                            .hint_text("C:\\Users\\you\\Documents\\my-website")
                            .font(FontId::monospace(10.5)),
                    );
                    if resp.changed() {
                        do_scan = true;
                    }
                    if ui.button(RichText::new("Browse…").size(11.0)).clicked() {
                        let start = PathBuf::from(self.d.import_path.trim());
                        let start = if start.is_dir() { start } else { self.root.clone() };
                        if let Some(dir) = rfd::FileDialog::new().set_directory(start).pick_folder() {
                            self.d.import_path = dir.display().to_string();
                            do_scan = true;
                        }
                    }
                    if ui
                        .button(RichText::new("Check").size(11.0))
                        .on_hover_text("Look inside the folder again")
                        .clicked()
                    {
                        do_scan = true;
                    }
                });
                ui.add_space(10.0);

                let frame = egui::Frame::NONE
                    .fill(theme::PANEL)
                    .stroke(egui::Stroke::new(1.0, theme::WELCOME_LINE))
                    .inner_margin(Margin::same(10));
                frame.show(ui, |ui| {
                    ui.set_width(528.0);
                    match self.d.import_stats {
                        Some((pages, styles, scripts, images, other, bytes)) => {
                            let total = pages + styles + scripts + images + other;
                            ui.label(
                                RichText::new("WHAT IS IN THIS FOLDER")
                                    .size(9.0)
                                    .color(theme::TEXT_DIM),
                            );
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                let parts = [
                                    (format!("{pages} page{}", if pages == 1 { "" } else { "s" }), INFO_BLUE),
                                    (format!("{styles} style{}", if styles == 1 { "" } else { "s" }), Color32::from_rgb(0x6f, 0xb4, 0xe8)),
                                    (format!("{scripts} script{}", if scripts == 1 { "" } else { "s" }), Color32::from_rgb(0xd6, 0xa5, 0x6d)),
                                    (format!("{images} image{}", if images == 1 { "" } else { "s" }), OK_GREEN),
                                    (format!("{other} other"), theme::TEXT_FAINT),
                                ];
                                for (i, (text, color)) in parts.iter().enumerate() {
                                    if i > 0 {
                                        ui.label(RichText::new("·").size(11.0).color(theme::TEXT_FAINT));
                                    }
                                    ui.label(RichText::new(text).size(11.0).color(*color));
                                }
                            });
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(format!(
                                    "{total} file{} · {} in total · subfolders are kept as they are",
                                    if total == 1 { "" } else { "s" },
                                    crate::human_size(bytes)
                                ))
                                .size(10.0)
                                .color(theme::TEXT_FAINT),
                            );
                        }
                        None => {
                            ui.label(
                                RichText::new("Type or paste a folder path, or press Browse…")
                                    .size(11.0)
                                    .color(theme::TEXT_FAINT),
                            );
                        }
                    }
                    if let Some(note) = &self.d.import_note {
                        ui.add_space(6.0);
                        ui.label(RichText::new(note).size(10.0).color(WARN_AMBER));
                    }
                });
                ui.add_space(8.0);
                ui.label(
                    RichText::new(
                        "Tip: you can also drag a folder from Explorer and drop it on this window.",
                    )
                    .size(9.5)
                    .color(theme::TEXT_FAINT),
                );
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        let ready = self.d.import_stats.is_some();
                        if ui
                            .add_enabled(
                                ready,
                                egui::Button::new(
                                    RichText::new("Import site").strong().size(11.5),
                                ),
                            )
                            .clicked()
                        {
                            do_import = true;
                        }
                        if ui.button(RichText::new("Cancel").size(11.5)).clicked() {
                            self.dialog = Dialog::None;
                        }
                        ui.label(
                            RichText::new("Nothing is copied or deleted.")
                                .size(9.5)
                                .color(theme::TEXT_FAINT),
                        );
                    });
                });
            });
        if do_scan {
            self.import_scan();
        }
        if do_import {
            self.import_site();
        }
    }

    fn dlg_photoshop_import(&mut self, ctx: &Context) {
        egui::Window::new("Import PhotoCraft Slices")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(540.0)
            .frame(theme::dialog_frame(ctx).fill(theme::CHROME).inner_margin(Margin::same(14)))
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(
                        "Point at the folder PhotoCraft wrote with Save for Web. The HTML, images and rollover scripts are copied into the site unchanged.",
                    )
                    .size(10.0)
                    .color(theme::TEXT_DIM),
                );
                ui.add_space(8.0);
                ui.label(RichText::new("EXPORT FOLDER").size(9.0).color(theme::TEXT_DIM));
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.d.ps_src)
                            .desired_width(352.0)
                            .hint_text("C:\\Users\\…\\slices")
                            .font(FontId::monospace(10.5)),
                    );
                    if ui.button(RichText::new("Browse…").size(11.0)).clicked() {
                        let start = if self.d.ps_src.trim().is_empty() {
                            self.root.clone()
                        } else {
                            PathBuf::from(self.d.ps_src.trim())
                        };
                        if let Some(dir) = rfd::FileDialog::new().set_directory(start).pick_folder() {
                            self.photoshop_scan(dir);
                        }
                    }
                    if ui.button(RichText::new("Rescan").size(11.0)).clicked() {
                        let dir = PathBuf::from(self.d.ps_src.trim());
                        if dir.is_dir() {
                            self.photoshop_scan(dir);
                        } else {
                            self.toast("That folder does not exist.");
                        }
                    }
                });
                ui.add_space(8.0);
                if self.d.ps_scanned {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("FOUND").size(9.0).color(theme::TEXT_DIM));
                        ui.label(
                            RichText::new(format!("{} image slice(s)", self.d.ps_files.len()))
                                .size(10.0)
                                .color(theme::TEXT),
                        );
                    });
                    if !self.d.ps_files.is_empty() {
                        ScrollArea::vertical()
                            .id_salt("ps_slices")
                            .max_height(132.0)
                            .show(ui, |ui| {
                                for (name, w, h) in &self.d.ps_files {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(name)
                                                .size(10.0)
                                                .font(FontId::monospace(10.0))
                                                .color(theme::TEXT),
                                        );
                                        ui.label(
                                            RichText::new(format!("{w} × {h}"))
                                                .size(9.5)
                                                .color(theme::TEXT_FAINT),
                                        );
                                    });
                                }
                            });
                    }
                    match &self.d.ps_html {
                        Some(name) => {
                            ui.label(
                                RichText::new(format!(
                                    "{name} was exported with the slices — it is copied and opened as-is."
                                ))
                                .size(9.5)
                                .color(INFO_BLUE),
                            );
                        }
                        None => {
                            ui.label(
                                RichText::new(
                                    "No HTML in this export, so WebCraft writes the page below from the slices.",
                                )
                                .size(9.5)
                                .color(theme::TEXT_FAINT),
                            );
                            ui.add_space(6.0);
                            ui.label(RichText::new("SLICE LAYOUT").size(9.0).color(theme::TEXT_DIM));
                            for (value, label) in [
                                (0u8, "Sliced table — the classic export look"),
                                (1, "Absolute layers — each slice can be nudged"),
                                (2, "CSS background slices — text stays selectable"),
                            ] {
                                ui.radio_value(
                                    &mut self.d.ps_layout,
                                    value,
                                    RichText::new(label).size(11.0),
                                );
                            }
                        }
                    }
                } else {
                    ui.label(
                        RichText::new("Choose a folder to see its slices before importing.")
                            .size(9.5)
                            .color(theme::TEXT_FAINT),
                    );
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("PACKAGE NAME").size(9.0).color(theme::TEXT_DIM));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.d.ps_name)
                            .desired_width(180.0)
                            .font(FontId::monospace(10.5)),
                    );
                    ui.label(
                        RichText::new("a folder inside this site")
                            .size(9.0)
                            .color(theme::TEXT_FAINT),
                    );
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        let ready = self.d.ps_scanned
                            && (!self.d.ps_files.is_empty() || self.d.ps_html.is_some());
                        if ui
                            .add_enabled(
                                ready,
                                egui::Button::new(RichText::new("Import").strong().size(11.5)),
                            )
                            .clicked()
                        {
                            self.photoshop_import();
                        }
                        if ui.button(RichText::new("Cancel").size(11.5)).clicked() {
                            self.dialog = Dialog::None;
                        }
                        if !ready {
                            ui.label(
                                RichText::new("nothing to import yet")
                                    .size(9.0)
                                    .color(theme::TEXT_FAINT),
                            );
                        }
                    });
                });
            });
    }

    pub fn element_context_menu(&mut self, ctx: &Context) {
        let Some(node) = self.context_node else {
            return;
        };
        let Some(pos) = self.context_pos else { return };
        if node >= self.dom.len() {
            self.context_node = None;
            return;
        }
        let mut close = false;
        egui::Window::new("dw_element_ctx")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .fixed_pos(pos)
            .frame(
                egui::Frame::NONE
                    .fill(theme::CHROME)
                    .stroke(egui::Stroke::new(1.0, theme::BORDER_SOFT))
                    .inner_margin(Margin::symmetric(6, 5))
                    .corner_radius(egui::CornerRadius::same(4)),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().button_padding = egui::vec2(8.0, 3.0);
                let item = |ui: &mut Ui, label: &str| -> bool {
                    ui.add(egui::Button::new(RichText::new(label).size(11.0)).frame(false))
                        .clicked()
                };
                if item(ui, "Edit text") {
                    let rect = self
                        .preview_boxes
                        .iter()
                        .rev()
                        .find(|b| b.node == node)
                        .map(|b| b.rect)
                        .unwrap_or(egui::Rect::from_min_size(pos, egui::vec2(200.0, 40.0)));
                    self.select_node(node, false);
                    if self.is_text_editable(node) {
                        self.begin_inline_edit(node, rect);
                    } else {
                        self.toast("Nested markup: edit its text in the Properties panel");
                    }
                    close = true;
                }
                let parent = self.dom.get(node).map(|n| n.parent).unwrap_or(-1);
                let parent_label = if parent >= 0 {
                    self.dom
                        .get(parent as usize)
                        .map(|n| n.tag.clone())
                        .unwrap_or_else(|| "parent".into())
                } else {
                    "nothing".into()
                };
                if item(ui, &format!("Select <{parent_label}>")) {
                    if parent >= 0 {
                        self.select_node(parent as usize, true);
                    }
                    close = true;
                }
                if item(ui, "Quick Tag Editor…") {
                    self.select_node(node, false);
                    self.open_quick_tag_editor();
                    close = true;
                }
                ui.separator();
                let inline_style = dw_engine::api_inline_style(&self.dom[node]);
                let style_get = |prop: &str| {
                    inline_style
                        .iter()
                        .find(|(p, _)| p.eq_ignore_ascii_case(prop))
                        .map(|(_, v)| v.to_ascii_lowercase())
                        .unwrap_or_default()
                };
                let checked = |state: bool| if state { "✓  " } else { "    " };
                let is_bold = style_get("font-weight").contains("700")
                    || style_get("font-weight").contains("bold");
                let is_italic = style_get("font-style").contains("italic");
                let deco = style_get("text-decoration-line");
                let is_underline = deco.contains("underline");
                let is_strike = deco.contains("line-through");
                if item(ui, &format!("{}Bold", checked(is_bold))) {
                    self.select_node(node, false);
                    self.toggle_text_style("bold");
                    close = true;
                }
                if item(ui, &format!("{}Italic", checked(is_italic))) {
                    self.select_node(node, false);
                    self.toggle_text_style("italic");
                    close = true;
                }
                if item(ui, &format!("{}Underline", checked(is_underline))) {
                    self.select_node(node, false);
                    self.toggle_text_style("underline");
                    close = true;
                }
                if item(ui, &format!("{}Strikethrough", checked(is_strike))) {
                    self.select_node(node, false);
                    self.toggle_text_style("strike");
                    close = true;
                }
                let bump_font = |app: &mut Self, delta: i32| {
                    let html = app.html_text();
                    let inline = app
                        .dom
                        .get(node)
                        .map(dw_engine::api_inline_style)
                        .unwrap_or_default();
                    let current = inline
                        .iter()
                        .find(|(p, _)| p.eq_ignore_ascii_case("font-size"))
                        .and_then(|(_, v)| v.trim_end_matches("px").trim().parse::<f32>().ok())
                        .unwrap_or(16.0);
                    let next = (current + delta as f32).clamp(6.0, 96.0);
                    let html =
                        dw_engine::api_style_set(&html, node, "font-size", &format!("{next:.0}px"));
                    app.set_html(html);
                };
                if item(ui, "    Increase font size") {
                    bump_font(self, 2);
                    close = true;
                }
                if item(ui, "    Decrease font size") {
                    bump_font(self, -2);
                    close = true;
                }
                if self.dom[node].tag.eq_ignore_ascii_case("img") {
                    ui.separator();
                    if item(ui, "Replace image…") {
                        self.select_node(node, false);
                        self.replace_selected_image();
                        close = true;
                    }
                    if item(ui, "Rollover image…") {
                        self.d.roll_normal.clear();
                        self.d.roll_highlight.clear();
                        self.d.roll_link.clear();
                        self.d.roll_alt.clear();
                        self.dialog = crate::Dialog::RolloverImage;
                        close = true;
                    }
                    if item(ui, "Convert to CSS background slice") {
                        self.select_node(node, false);
                        self.convert_image_to_slice();
                        close = true;
                    }
                }
                ui.separator();
                if item(ui, "Copy outerHTML") {
                    let html = self.html_text();
                    if let Some(n) = self.dom.get(node) {
                        if n.end > n.start && n.end <= html.len() {
                            ui.ctx().copy_text(html[n.start..n.end].to_string());
                        }
                    }
                    self.toast("Element markup copied");
                    close = true;
                }
                if item(ui, "Copy selector") {
                    let selector = attr(&self.dom[node], "class")
                        .and_then(|c| c.split_whitespace().next().map(|v| format!(".{v}")))
                        .or_else(|| attr(&self.dom[node], "id").map(|v| format!("#{v}")))
                        .unwrap_or_else(|| self.dom[node].tag.clone());
                    ui.ctx().copy_text(selector);
                    self.toast("Selector copied");
                    close = true;
                }
                if item(ui, "Duplicate element") {
                    self.select_node(node, false);
                    self.duplicate_selected();
                    close = true;
                }
                if item(ui, "Remove tag") {
                    self.select_node(node, false);
                    self.delete_selected();
                    close = true;
                }
                // Table commands: offered only when the click landed inside a
                // cell or row, the way Dreamweaver's table menu appears.
                let mut inside_table = false;
                let mut walk = node;
                loop {
                    let n = &self.dom[walk];
                    if n.kind == 0
                        && (n.tag.eq_ignore_ascii_case("td")
                            || n.tag.eq_ignore_ascii_case("th")
                            || n.tag.eq_ignore_ascii_case("tr"))
                    {
                        inside_table = true;
                        break;
                    }
                    if n.parent < 0 {
                        break;
                    }
                    walk = n.parent as usize;
                }
                if inside_table {
                    ui.separator();
                    if item(ui, "Insert row above") {
                        self.select_node(node, false);
                        self.table_insert_row(true);
                        close = true;
                    }
                    if item(ui, "Insert row below") {
                        self.select_node(node, false);
                        self.table_insert_row(false);
                        close = true;
                    }
                    if item(ui, "Delete row") {
                        self.select_node(node, false);
                        self.table_delete_row();
                        close = true;
                    }
                    if item(ui, "Insert column") {
                        self.select_node(node, false);
                        self.table_insert_col();
                        close = true;
                    }
                    if item(ui, "Delete column") {
                        self.select_node(node, false);
                        self.table_delete_col();
                        close = true;
                    }
                }
            });
        if close {
            self.context_node = None;
        }
    }
}

/// Flatten the remote tree into (path, depth, node) rows with paths.
pub(crate) fn remote_rows(nodes: &[RemoteNode], prefix: &str) -> Vec<(String, usize, RemoteNode)> {
    let mut out = Vec::new();
    for n in nodes {
        let path = format!("{prefix}/{}", n.name);
        out.push((path.clone(), 0, n.clone()));
        if n.dir {
            for (p, d, child) in remote_rows(&n.children, &path) {
                out.push((p, d + 1, child));
            }
        }
    }
    out
}

// ---------------------------------------------------------------- starters

/// One line of sample copy under the Responsive Starters previews.
fn responsive_caption(page: u8) -> &'static str {
    match page {
        1 => "A simple blog post page built using media queries.",
        2 => "An ecommerce landing page built using media queries.",
        _ => "A modern About page built using media queries.",
    }
}

/// A small wireframe of the chosen starter, drawn with flat shapes so the
/// preview stays crisp at any size and needs no bundled artwork.
fn template_preview(p: &egui::Painter, r: egui::Rect, folder: usize, page: usize) {
    let (accent, hero, paper) = match folder {
        1 => (
            Color32::from_rgb(0x35, 0x6b, 0x9e),
            Color32::from_rgb(0xdd, 0xe8, 0xf1),
            Color32::from_rgb(0xff, 0xff, 0xff),
        ),
        2 => (
            Color32::from_rgb(0xb2, 0x68, 0x45),
            Color32::from_rgb(0xe4, 0xdd, 0xd2),
            Color32::from_rgb(0xfa, 0xf8, 0xf4),
        ),
        3 => (
            Color32::from_rgb(0x53, 0x80, 0x58),
            Color32::from_rgb(0xdd, 0xe5, 0xd7),
            Color32::from_rgb(0xf7, 0xf6, 0xf0),
        ),
        _ => (
            Color32::from_rgb(0x2f, 0x7f, 0x7a),
            Color32::from_rgb(0xe7, 0xe3, 0xd8),
            Color32::from_rgb(0xf7, 0xf5, 0xf0),
        ),
    };
    let ink = Color32::from_rgb(0x2c, 0x2e, 0x31);
    let soft = Color32::from_rgb(0xc8, 0xc5, 0xbe);
    let mid = Color32::from_rgb(0x8d, 0x8b, 0x85);
    let bar = |top: f32, h: f32, w: f32, x: f32| {
        egui::Rect::from_min_size(
            egui::Pos2::new(r.left() + x, r.top() + top),
            Vec2::new(w, h),
        )
    };
    // Paper and a quiet page header: wordmark plus three nav marks.
    p.rect_filled(r, 0.0, paper);
    p.rect_filled(bar(0.0, 13.0, r.width(), 0.0), 0.0, ink);
    p.rect_filled(bar(4.5, 4.0, r.width() * 0.24, 6.0), 0.0, Color32::WHITE);
    for i in 0..3 {
        p.rect_filled(
            bar(
                5.0,
                2.6,
                r.width() * 0.085,
                r.width() * 0.60 + i as f32 * r.width() * 0.10,
            ),
            0.0,
            soft,
        );
    }
    let body_top = 17.0;
    let body_h = r.height() - body_top;
    match folder {
        // Email templates: one narrow centred card on a tinted page.
        2 => {
            p.rect_filled(
                bar(body_top, body_h, r.width(), 0.0),
                0.0,
                Color32::from_rgb(0xe9, 0xe5, 0xdd),
            );
            let card = egui::Rect::from_min_size(
                egui::Pos2::new(r.left() + r.width() * 0.16, r.top() + body_top + 5.0),
                Vec2::new(r.width() * 0.68, body_h - 10.0),
            );
            p.rect_filled(card, 0.0, Color32::WHITE);
            p.rect_filled(
                egui::Rect::from_min_size(card.min, Vec2::new(card.width(), card.height() * 0.32)),
                0.0,
                if page == 2 { accent } else { hero },
            );
            p.rect_filled(
                egui::Rect::from_min_size(
                    egui::Pos2::new(card.left() + 7.0, card.top() + card.height() * 0.38),
                    Vec2::new(card.width() * 0.62, 4.0),
                ),
                0.0,
                ink,
            );
            for i in 0..3 {
                p.rect_filled(
                    egui::Rect::from_min_size(
                        egui::Pos2::new(
                            card.left() + 7.0,
                            card.top() + card.height() * 0.48 + i as f32 * 8.0,
                        ),
                        Vec2::new(card.width() - 14.0, 2.3),
                    ),
                    0.0,
                    soft,
                );
            }
            p.rect_filled(
                egui::Rect::from_min_size(
                    egui::Pos2::new(card.left() + 7.0, card.bottom() - 13.0),
                    Vec2::new(card.width() * 0.38, 7.0),
                ),
                0.0,
                accent,
            );
        }
        // Responsive starters: a wide hero, an intro and stacked sections.
        3 => {
            p.rect_filled(bar(body_top, body_h * 0.30, r.width(), 0.0), 0.0, hero);
            p.rect_filled(
                bar(body_top + body_h * 0.36, 4.5, r.width() * 0.52, 7.0),
                0.0,
                ink,
            );
            for i in 0..2 {
                p.rect_filled(
                    bar(
                        body_top + body_h * 0.47 + i as f32 * 7.0,
                        2.4,
                        r.width() * (0.72 - i as f32 * 0.10),
                        7.0,
                    ),
                    0.0,
                    soft,
                );
            }
            p.rect_filled(
                bar(body_top + body_h * 0.60, 5.0, r.width() * 0.28, 7.0),
                0.0,
                accent,
            );
            if page != 1 {
                p.rect_filled(
                    bar(
                        body_top + body_h * 0.72,
                        body_h * 0.20,
                        r.width() - 14.0,
                        7.0,
                    ),
                    0.0,
                    mid.gamma_multiply(0.45),
                );
            }
        }
        // Basic layouts / Bootstrap templates: hero plus a card row.
        _ => {
            let cols = if page == 1 { 2 } else { 3 };
            let gap = 5.0;
            let cw = (r.width() - 16.0 - gap * (cols as f32 - 1.0)) / cols as f32;
            p.rect_filled(bar(body_top, body_h * 0.25, r.width(), 0.0), 0.0, hero);
            p.rect_filled(
                bar(body_top + body_h * 0.09, 5.0, r.width() * 0.46, 8.0),
                0.0,
                ink,
            );
            p.rect_filled(
                bar(body_top + body_h * 0.19, 3.0, r.width() * 0.30, 6.0),
                0.0,
                accent,
            );
            for c in 0..cols {
                let x = c as f32 * (cw + gap) + 8.0;
                p.rect_filled(
                    bar(body_top + body_h * 0.32, body_h * 0.32, cw, x),
                    0.0,
                    Color32::from_rgb(0xd9, 0xd6, 0xcf),
                );
                p.rect_filled(bar(body_top + body_h * 0.69, 3.0, cw * 0.62, x), 0.0, ink);
                p.rect_filled(bar(body_top + body_h * 0.76, 2.4, cw * 0.92, x), 0.0, soft);
                p.rect_filled(
                    bar(body_top + body_h * 0.82, 5.0, cw * 0.40, x),
                    0.0,
                    accent,
                );
            }
        }
    }
    // Quiet footer rule.
    p.rect_filled(bar(r.height() - 4.0, 1.5, r.width(), 0.0), 0.0, soft);
}

/// A miniature of a page made from a site template: the same quiet wireframe
/// language as the starter preview, so the two pickers feel like one dialog.
fn template_page_preview(p: &egui::Painter, r: egui::Rect) {
    let ink = Color32::from_rgb(0x2e, 0x30, 0x33);
    let soft = Color32::from_rgb(0xc9, 0xc7, 0xc1);
    let accent = Color32::from_rgb(0x3f, 0x8f, 0x8a);
    let bar = |top: f32, h: f32, w: f32, x: f32| {
        egui::Rect::from_min_size(
            egui::Pos2::new(r.left() + x, r.top() + top),
            Vec2::new(w, h),
        )
    };
    p.rect_filled(bar(0.0, 10.0, r.width(), 0.0), 0.0, ink);
    p.rect_filled(bar(3.5, 3.0, r.width() * 0.26, 5.0), 0.0, Color32::WHITE);
    for i in 0..3 {
        p.rect_filled(
            bar(
                4.0,
                2.2,
                r.width() * 0.10,
                r.width() * 0.56 + i as f32 * r.width() * 0.11,
            ),
            0.0,
            soft,
        );
    }
    p.rect_filled(bar(10.0, r.height() * 0.26, r.width(), 0.0), 0.0, soft);
    p.rect_filled(
        bar(10.0 + r.height() * 0.30, 3.4, r.width() * 0.58, 6.0),
        0.0,
        ink,
    );
    p.rect_filled(
        bar(10.0 + r.height() * 0.36, 2.2, r.width() * 0.78, 6.0),
        0.0,
        soft,
    );
    p.rect_filled(
        bar(10.0 + r.height() * 0.41, 5.0, r.width() * 0.30, 6.0),
        0.0,
        accent,
    );
    let cols = 3.0;
    let gap = 4.0;
    let cw = (r.width() - 12.0 - gap * (cols - 1.0)) / cols;
    for c in 0..3 {
        let x = 6.0 + c as f32 * (cw + gap);
        p.rect_filled(
            bar(r.height() * 0.54, r.height() * 0.20, cw, x),
            0.0,
            Color32::from_rgb(0xd8, 0xd5, 0xce),
        );
        p.rect_filled(bar(r.height() * 0.78, 2.2, cw * 0.8, x), 0.0, ink);
        p.rect_filled(bar(r.height() * 0.84, 1.8, cw, x), 0.0, soft);
    }
    p.rect_filled(bar(r.height() - 3.0, 1.5, r.width(), 0.0), 0.0, soft);
}

/// File name and page title for each starter, kept in one place so the
/// preview, the folder lists and the generated document agree.
fn template_meta(folder: u8, page: u8) -> (&'static str, &'static str) {
    match (folder, page) {
        (0, 1) => ("simple-grid", "Simple grid"),
        (0, 2) => ("single-page", "Single page"),
        (0, _) => ("multi-column", "Multi column"),
        (1, 0) => ("bootstrap-agency", "Agency"),
        (1, 1) => ("bootstrap-ecommerce", "eCommerce"),
        (1, 2) => ("bootstrap-portfolio", "Portfolio"),
        (1, 3) => ("bootstrap-product", "Product"),
        (1, 4) => ("bootstrap-real-estate", "Real Estate"),
        (1, 5) => ("bootstrap-resume", "Resume"),
        (2, 1) => ("email-fluid", "Email — Fluid"),
        (2, 2) => ("email-hybrid", "Email — Hybrid"),
        (2, 3) => ("email-responsive", "Email — Responsive"),
        (2, _) => ("email-basic", "Email — Basic"),
        (3, 1) => ("responsive-blog", "Blog post"),
        (3, 2) => ("responsive-shop", "Shop"),
        (3, _) => ("responsive-about", "About page"),
        _ => ("starter-page", "Starter page"),
    }
}

/// Sample pages for the starter templates. Neutral copy only: headings,
/// stand-in paragraphs and placeholder picture blocks.
fn template_html(folder: u8, page: u8, title: &str) -> (String, String) {
    let (slug, _) = template_meta(folder, page);
    let css = "  :root { --ink: #1e2124; --muted: #6b6862; --line: #d8d4cb; --paper: #f7f5f0; --accent: #2f7f7a; }\n  * { box-sizing: border-box; }\n  body { margin: 0; background: var(--paper); color: var(--ink); font-family: Georgia, 'Times New Roman', serif; line-height: 1.6; }\n  header { display: flex; align-items: center; justify-content: space-between; padding: 22px 6vw; border-bottom: 1px solid var(--line); }\n  .brand { margin: 0; font-size: 17px; letter-spacing: 2px; text-transform: uppercase; }\n  nav a { margin-left: 18px; color: var(--muted); text-decoration: none; font-size: 12px; }\n  .wrap { max-width: 980px; margin: 0 auto; padding: 48px 6vw; }\n  h1 { font-size: 40px; line-height: 1.15; margin: 0 0 16px; font-weight: normal; }\n  h2 { font-size: 22px; font-weight: normal; margin: 0 0 10px; }\n  p { color: var(--muted); margin: 0 0 14px; max-width: 62ch; }\n  .hero { padding: 64px 6vw; background: #eceae3; }\n  .cols { display: flex; gap: 22px; flex-wrap: wrap; }\n  .card { flex: 1 1 220px; background: #fff; border: 1px solid var(--line); padding: 18px; }\n  .thumb { height: 110px; background: #dedad0; margin-bottom: 12px; }\n  .button { display: inline-block; margin-top: 6px; padding: 9px 16px; background: var(--accent); color: #fff; text-decoration: none; font-size: 11px; letter-spacing: 1px; text-transform: uppercase; }\n  footer { padding: 24px 6vw; border-top: 1px solid var(--line); color: var(--muted); font-size: 11px; }\n";
    let body = match folder {
        1 => format!(
            "<header><p class=\"brand\">Studio</p><nav><a href=\"#work\">Work</a><a href=\"#about\">About</a><a href=\"#contact\">Contact</a></nav></header>\n<section class=\"hero\"><h1>{title}</h1><p>Sample hero copy for the {title} starter. Replace it with your own words.</p><a class=\"button\" href=\"#work\">Learn more</a></section>\n<main class=\"wrap\"><h2>What we do</h2><div class=\"cols\"><article class=\"card\"><div class=\"thumb\"></div><h2>First service</h2><p>A short description of this service.</p></article><article class=\"card\"><div class=\"thumb\"></div><h2>Second service</h2><p>A short description of this service.</p></article><article class=\"card\"><div class=\"thumb\"></div><h2>Third service</h2><p>A short description of this service.</p></article></div></main>\n<footer>Sample footer. Copyright your studio.</footer>"
        ),
        2 => format!(
            "<main class=\"wrap\" style=\"max-width:620px\"><div class=\"thumb\" style=\"height:200px\"></div><h1>{title}</h1><p>An email-ready page: one column, generous spacing, and a single clear button. Most email clients show this layout exactly as written.</p><p><a class=\"button\" href=\"#\">Read more</a></p><p>You are receiving this note because you signed up. Unsubscribe at any time.</p></main>"
        ),
        3 => format!(
            "<header><p class=\"brand\">Field Notes</p><nav><a href=\"#work\">Work</a><a href=\"#about\">About</a></nav></header>\n<section class=\"hero\"><h1>{title}</h1><p>A short introduction that works at every width, from a phone to a wide desktop.</p></section>\n<main class=\"wrap\"><div class=\"cols\"><article class=\"card\"><div class=\"thumb\"></div><h2>First item</h2><p>Sample text that wraps nicely on a narrow screen.</p></article><article class=\"card\"><div class=\"thumb\"></div><h2>Second item</h2><p>Sample text that wraps nicely on a narrow screen.</p></article></div></main>\n<footer>Sample footer.</footer>"
        ),
        _ => {
            let cols = if page == 1 { 2 } else { 3 };
            let mut cards = String::new();
            for i in 1..=cols {
                cards.push_str(&format!("<article class=\"card\"><div class=\"thumb\"></div><h2>Column {i}</h2><p>Sample copy for this column. Keep it short and useful.</p></article>"));
            }
            format!(
                "<header><p class=\"brand\">Site name</p><nav><a href=\"#\">Work</a><a href=\"#\">About</a><a href=\"#\">Contact</a></nav></header>\n<section class=\"hero\"><h1>{title}</h1><p>A clean starting point with a header, a hero area, {cols} columns and a footer.</p><a class=\"button\" href=\"#\">Get started</a></section>\n<main class=\"wrap\"><h2>A section heading</h2><p>Replace this paragraph with your own introduction.</p><div class=\"cols\">{cards}</div></main>\n<footer>Sample footer.</footer>"
            )
        }
    };
    let html = format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n  <meta charset=\"utf-8\">\n  <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n  <title>{title}</title>\n<style>\n{css}</style>\n</head>\n<body>\n{body}\n</body>\n</html>\n"
    );
    (slug.to_string(), html)
}

impl App {
    /// Write a starter page into the workspace and open it. The page lands on
    /// the source-sync path like any other document, so the live canvas shows
    /// it at once and edits flow both ways.
    fn create_from_template(&mut self, folder: u8, page: u8) {
        let (slug, title) = template_meta(folder, page);
        let (_, html) = template_html(folder, page, title);
        let path = Self::unique_path(&self.root, &format!("{slug}.html"));
        if std::fs::write(&path, html).is_err() {
            self.toast("Could not create the page");
            return;
        }
        self.scan_files();
        self.open_path(path.clone());
        self.push_recent(&path);
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        self.toast(format!("Created {name} from the starter template"));
    }
}

const FORM_FIELD_KINDS: [(u8, &str); 9] = [
    (0, "Text"),
    (1, "Email"),
    (2, "Text area"),
    (3, "Select"),
    (4, "Checkbox"),
    (5, "Radio group"),
    (6, "Phone"),
    (7, "Number"),
    (8, "URL"),
];

fn form_field_label(kind: u8) -> &'static str {
    FORM_FIELD_KINDS
        .iter()
        .find(|(k, _)| *k == kind)
        .map(|(_, label)| *label)
        .unwrap_or("Text")
}

/// One cell of the little visual table preview: light paper, grey grid and a
/// slightly darker header, so the settings can be judged at a glance.
fn table_preview_cell(ui: &mut Ui, text: &str, header: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(74.0, 22.0), Sense::hover());
    let fill = if header {
        Color32::from_rgb(0xdf, 0xe4, 0xea)
    } else {
        Color32::from_rgb(0xfa, 0xfb, 0xfc)
    };
    ui.painter().rect_filled(rect, 0.0, fill);
    ui.painter().rect_stroke(
        rect,
        0.0,
        Stroke::new(1.0, Color32::from_rgb(0xc7, 0xcd, 0xd5)),
        StrokeKind::Inside,
    );
    ui.painter().text(
        rect.left_center() + Vec2::new(5.0, 0.0),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(9.0),
        if header {
            Color32::from_rgb(0x33, 0x38, 0x3e)
        } else {
            Color32::from_rgb(0x55, 0x5b, 0x63)
        },
    );
}
