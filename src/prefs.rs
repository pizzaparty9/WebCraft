//! The Preferences window: a category list on the left and one settings page
//! per category on the right, with Help / Close / Apply in the footer.
//!
//! Values live in [`PrefOptions`], which is saved next to the rest of the
//! workspace preferences. A handful of them drive the editor for real
//! (start screen, code hints, history steps); the rest are kept so the
//! window behaves like the reference and can be wired up as features land.

use eframe::egui::{
    self, Align2, Color32, ComboBox, Context, FontId, Margin, Pos2, Rect, RichText, ScrollArea,
    Sense, Stroke, Ui, Vec2,
};

use crate::{App, theme};

pub const CATEGORIES: [&str; 25] = [
    "General",
    "Accessibility",
    "Code Format",
    "Code Hints",
    "Code Rewriting",
    "Copy/Paste",
    "CSS Styles",
    "Extract",
    "File Compare",
    "File Types / Editors",
    "Fonts",
    "Git",
    "Highlighting",
    "In-App Updates",
    "Interface",
    "Invisible Elements",
    "Linting",
    "New Document",
    "New Feature Guides",
    "PHP",
    "Real-time Preview",
    "Site",
    "Sync Settings",
    "W3C Validator",
    "Window Sizes",
];

/// The category list is grouped the way the person described the app:
/// general workspace, the code editor, the live canvas, and files/encoding.
/// Every category keeps its own settings page.
pub const PREF_GROUPS: [(&str, &[usize]); 4] = [
    ("GENERAL / WORKSPACE", &[0, 1, 9, 10, 14, 18, 24]),
    ("CODE EDITOR", &[2, 3, 4, 5, 12, 16]),
    ("LIVE CANVAS / VIEWPORT", &[6, 7, 15, 20]),
    ("FILES & ENCODING", &[8, 11, 13, 17, 19, 21, 22, 23]),
];

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct PrefOptions {
    // General
    pub show_start_screen: bool,
    pub reopen_documents: bool,
    pub warn_read_only: bool,
    pub enable_related_files: bool,
    pub related_discovery: usize, // 0 manually, 1 automatically
    pub update_links: usize,      // 0 prompt, 1 always, 2 never
    pub show_insert_dialog: bool,
    pub dbl_byte_input: bool,
    pub plain_after_heading: bool,
    pub multiple_spaces: bool,
    pub strong_em: bool,
    pub warn_editable_nested: bool,
    pub limit_undo_document: bool,
    pub history_steps: u32,
    pub spelling_dict: usize,

    // Accessibility
    pub a11y_media: bool,
    pub a11y_keep_focus: bool,
    pub a11y_offscreen: bool,

    // Code Format
    pub indent_use: bool,
    pub indent_size: u32,
    pub indent_unit: usize, // 0 spaces, 1 tabs
    pub tab_size: u32,
    pub insert_spaces: bool,
    pub emmet_tab: bool,
    pub line_break: usize, // 0 CR LF, 1 LF, 2 CR
    pub td_no_break: bool,
    pub fold_min: u32,

    // Code Hints
    pub close_tags: usize, // 0 after "</", 1 after open ">", 2 never
    pub auto_indent_close: bool,
    pub code_hints: bool,
    pub hint_tooltips: bool,
    pub auto_braces: bool,
    pub auto_quotes: bool,

    // Code Rewriting
    pub rewrite_invalid: bool,
    pub rename_form_items: bool,
    pub remove_extra_close: bool,
    pub warn_fixing: bool,
    pub never_rewrite_exts: String,
    pub encode_attr: bool,
    pub url_encoding: usize, // 0 none, 1 &#, 2 %

    // Copy/Paste
    pub paste_mode: usize, // 0 text only .. 3 full formatting
    pub retain_line_breaks: bool,
    pub clean_word_spacing: bool,
    pub smart_quotes: bool,

    // CSS Styles
    pub shorthand_font: bool,
    pub shorthand_margin: bool,
    pub shorthand_radius: bool,
    pub shorthand_border: bool,
    pub shorthand_list: bool,
    pub shorthand_transition: bool,
    pub css_edit_shorthand: usize, // 0 original, 1 settings above
    pub open_css_modified: bool,
    pub prefix_webkit: bool,
    pub prefix_firefox: bool,
    pub prefix_opera: bool,

    // Extract
    pub extract_format: usize, // 0 PNG-8, 1 PNG-32, 2 JPEG
    pub extract_devices: [bool; 7],
    pub font_unit: usize, // 0 px, 1 em, 2 rem

    // Other pages (kept simple, still saved)
    pub compare_by_content: bool,
    pub compare_ignore_whitespace: bool,
    pub compare_layout: usize,
    pub editor_extensions: String,
    pub font_family: usize,
    pub font_size: u32,
    pub git_enabled: bool,
    pub git_auto_stage: bool,
    pub git_branch: String,
    pub hl_colours: bool,
    pub hl_bold_tags: bool,
    pub hl_theme: usize,
    pub update_mode: usize,
    pub ui_tooltips: bool,
    pub ui_remember_panels: bool,
    pub ui_scale: usize,
    pub inv_anchors: bool,
    pub inv_scripts: bool,
    pub inv_comments: bool,
    pub inv_breaks: bool,
    pub inv_tables: bool,
    pub lint_on_save: bool,
    pub lint_warnings_only: bool,
    pub lint_profile: usize,
    pub newdoc_kind: usize,
    pub newdoc_starter: bool,
    pub guides_at_startup: bool,
    pub php_syntax: bool,
    pub php_local_preview: bool,
    pub rtp_mode: usize,
    pub rtp_url: String,
    pub site_check_links: bool,
    pub site_confirm_delete: bool,
    pub site_default_folder: String,
    pub sync_on_save: bool,
    pub sync_compare: bool,
    pub w3c_mode: usize,
    pub w3c_url: String,
    pub panel_sizes: [f32; 4],
    pub source_wrap: bool,
    pub source_encoding: usize,
}

impl Default for PrefOptions {
    fn default() -> Self {
        Self {
            show_start_screen: true,
            reopen_documents: true,
            warn_read_only: true,
            enable_related_files: true,
            related_discovery: 0,
            update_links: 0,
            show_insert_dialog: true,
            dbl_byte_input: true,
            plain_after_heading: true,
            multiple_spaces: false,
            strong_em: true,
            warn_editable_nested: true,
            limit_undo_document: false,
            history_steps: 50,
            spelling_dict: 0,

            a11y_media: true,
            a11y_keep_focus: false,
            a11y_offscreen: true,

            indent_use: true,
            indent_size: 2,
            indent_unit: 0,
            tab_size: 4,
            insert_spaces: true,
            emmet_tab: true,
            line_break: 0,
            td_no_break: true,
            fold_min: 2,

            close_tags: 1,
            auto_indent_close: false,
            code_hints: true,
            hint_tooltips: true,
            auto_braces: true,
            auto_quotes: true,

            rewrite_invalid: false,
            rename_form_items: true,
            remove_extra_close: false,
            warn_fixing: false,
            never_rewrite_exts: ".as .asr .asc .asp .aspx .ascx .asmx .axd .cfm .cfml .cfc .cshtml .vbhtml .ejs .haml .jsp .jspx .jhtm .jhtml .mxml .php .php3 .php4 .php5 .phtml .shtml .shtm .stm .cfml".into(),
            encode_attr: true,
            url_encoding: 0,

            paste_mode: 2,
            retain_line_breaks: true,
            clean_word_spacing: true,
            smart_quotes: false,

            shorthand_font: false,
            shorthand_margin: false,
            shorthand_radius: true,
            shorthand_border: true,
            shorthand_list: false,
            shorthand_transition: true,
            css_edit_shorthand: 1,
            open_css_modified: true,
            prefix_webkit: true,
            prefix_firefox: false,
            prefix_opera: true,

            extract_format: 1,
            extract_devices: [false, true, false, false, true, true, false],
            font_unit: 0,

            compare_by_content: true,
            compare_ignore_whitespace: false,
            compare_layout: 0,
            editor_extensions: ".html .htm .css .js .php .json .xml .svg".into(),
            font_family: 0,
            font_size: 12,
            git_enabled: true,
            git_auto_stage: true,
            git_branch: "main".into(),
            hl_colours: true,
            hl_bold_tags: true,
            hl_theme: 0,
            update_mode: 0,
            ui_tooltips: true,
            ui_remember_panels: true,
            ui_scale: 1,
            inv_anchors: true,
            inv_scripts: true,
            inv_comments: true,
            inv_breaks: true,
            inv_tables: true,
            lint_on_save: true,
            lint_warnings_only: false,
            lint_profile: 0,
            newdoc_kind: 0,
            newdoc_starter: true,
            guides_at_startup: false,
            php_syntax: true,
            php_local_preview: true,
            rtp_mode: 0,
            rtp_url: "http://localhost:8000".into(),
            site_check_links: true,
            site_confirm_delete: true,
            site_default_folder: "Northlight".into(),
            sync_on_save: false,
            sync_compare: true,
            w3c_mode: 1,
            w3c_url: "https://validator.w3.org/nu/".into(),
            panel_sizes: [262.0, 190.0, 330.0, 140.0],
            source_wrap: false,
            source_encoding: 0,
        }
    }
}

// ------------------------------------------------------------------ drawing

fn body_text() -> FontId {
    FontId::proportional(11.5)
}

fn hint(ui: &mut Ui, text: &str) {
    ui.add_space(2.0);
    let f = FontId::proportional(10.0);
    ui.painter().text(
        Pos2::new(ui.cursor().left(), ui.cursor().top()),
        Align2::LEFT_TOP,
        text,
        f,
        theme::TEXT_FAINT,
    );
    ui.add_space(15.0);
}

fn check(ui: &mut Ui, value: &mut bool, label: &str) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if ui
            .add(egui::Checkbox::new(value, RichText::new(label).size(11.5)))
            .changed()
        {
            changed = true;
        }
    });
    changed
}

fn radio(ui: &mut Ui, value: &mut usize, index: usize, label: &str) -> bool {
    ui.add(egui::RadioButton::new(
        *value == index,
        RichText::new(label).size(11.5),
    ))
    .clicked()
        && {
            *value = index;
            true
        }
}

fn combo(ui: &mut Ui, id: &str, value: &mut usize, items: &[&str], width: f32) -> bool {
    let mut changed = false;
    let mut picked = *value;
    ComboBox::from_id_salt(id)
        .selected_text(RichText::new(items.get(picked).copied().unwrap_or("")).size(11.0))
        .width(width)
        .show_ui(ui, |ui| {
            for (i, item) in items.iter().enumerate() {
                if ui
                    .selectable_label(picked == i, RichText::new(*item).size(11.0))
                    .clicked()
                {
                    picked = i;
                }
            }
        });
    if picked != *value {
        *value = picked;
        changed = true;
    }
    changed
}

/// One settings group: a right-aligned label column and a stack of controls.
fn section(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) -> bool {
    let mut changed = false;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (rect, _) = ui.allocate_exact_size(Vec2::new(160.0, 18.0), Sense::hover());
        if !label.is_empty() {
            ui.painter().text(
                Pos2::new(rect.right() - 4.0, rect.top() + 3.0),
                Align2::RIGHT_TOP,
                label,
                body_text(),
                theme::TEXT,
            );
        }
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            add(ui);
        });
    });
    changed
}

fn page_title(_ui: &mut Ui, _text: &str) {
    // The category name already appears in the header line; pages start with
    // their first group, as in the reference window.
}

impl App {
    pub fn dlg_preferences(&mut self, ctx: &Context) {
        let mut opts = self.prefs.opts.clone();
        let mut active = self.d.pref_cat.min(CATEGORIES.len() - 1);
        let mut close = false;
        let mut apply = false;
        let mut open = true;

        let win = egui::Window::new("Preferences")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(778.0, 566.0))
            .frame(
                egui::Frame::window(&ctx.global_style())
                    .fill(theme::CHROME)
                    .inner_margin(Margin::ZERO),
            );
        let response = win.show(ctx, |ui| {
            let body = ui.max_rect();
            let header_h = 34.0;
            let footer_h = 44.0;
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);

            // Header line: "Category" over the list, the page name over the body.
            ui.painter().text(
                Pos2::new(body.left() + 14.0, body.top() + 15.0),
                Align2::LEFT_CENTER,
                "Category",
                FontId::proportional(11.0),
                theme::TEXT,
            );
            ui.painter().line_segment(
                [
                    Pos2::new(body.left(), body.top() + header_h - 1.0),
                    Pos2::new(body.right(), body.top() + header_h - 1.0),
                ],
                Stroke::new(1.0, theme::BORDER),
            );

            // ------------------------------------------------ category list
            let list = Rect::from_min_max(
                Pos2::new(body.left(), body.top() + header_h),
                Pos2::new(body.left() + 198.0, body.bottom() - footer_h),
            );
            ui.painter().rect_filled(list, 0, theme::PANEL_ALT);
            let mut click: Option<usize> = None;
            let strip = list.shrink2(Vec2::new(0.0, 4.0));
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(strip)
                    .layout(egui::Layout::top_down(egui::Align::LEFT)),
                |ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(0.0, 0.0);
                    ScrollArea::vertical()
                        .id_salt("dw_pref_cats")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for (gi, (group, cats)) in PREF_GROUPS.iter().enumerate() {
                                if gi > 0 {
                                    ui.add_space(5.0);
                                }
                                let (gr, _) = ui.allocate_exact_size(
                                    Vec2::new(ui.available_width(), 14.0),
                                    Sense::hover(),
                                );
                                ui.painter().text(
                                    Pos2::new(gr.left() + 10.0, gr.center().y),
                                    Align2::LEFT_CENTER,
                                    *group,
                                    FontId::proportional(7.6),
                                    theme::TEXT_FAINT,
                                );
                                for &i in *cats {
                                    let (r, resp) = ui.allocate_exact_size(
                                        Vec2::new(ui.available_width(), 18.2),
                                        Sense::click(),
                                    );
                                    if i == active {
                                        ui.painter().rect_filled(
                                            r,
                                            0,
                                            Color32::from_rgb(0x33, 0x63, 0x9e),
                                        );
                                    } else if resp.hovered() {
                                        ui.painter().rect_filled(r, 0, theme::HOVER_ROW);
                                    }
                                    ui.painter().text(
                                        Pos2::new(r.left() + 12.0, r.center().y),
                                        Align2::LEFT_CENTER,
                                        CATEGORIES[i],
                                        body_text(),
                                        if i == active {
                                            Color32::WHITE
                                        } else {
                                            theme::TEXT
                                        },
                                    );
                                    if resp.clicked() {
                                        click = Some(i);
                                    }
                                }
                            }
                        });
                },
            );
            if let Some(i) = click {
                active = i;
            }
            ui.painter().line_segment(
                [
                    Pos2::new(list.right(), list.top()),
                    Pos2::new(list.right(), list.bottom()),
                ],
                Stroke::new(1.0, theme::BORDER),
            );

            // ------------------------------------------------------ page body
            ui.painter().text(
                Pos2::new(body.left() + 206.0, body.top() + 15.0),
                Align2::LEFT_CENTER,
                CATEGORIES[active],
                FontId::proportional(11.0),
                theme::TEXT,
            );
            let body_rect = Rect::from_min_max(
                Pos2::new(list.right() + 8.0, list.top() + 8.0),
                Pos2::new(body.right() - 10.0, body.bottom() - footer_h - 4.0),
            );
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(body_rect)
                    .layout(egui::Layout::top_down(egui::Align::LEFT)),
                |ui| {
                    ui.set_max_width(body_rect.width());
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.spacing_mut().interact_size.y = 18.0;
                    ui.spacing_mut().button_padding = Vec2::new(6.0, 2.0);
                    ScrollArea::vertical()
                        .id_salt("dw_pref_body")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            match active {
                                0 => Self::pref_general(ui, &mut opts),
                                1 => Self::pref_accessibility(ui, &mut opts),
                                2 => Self::pref_code_format(ui, &mut opts),
                                3 => Self::pref_code_hints(ui, &mut opts),
                                4 => Self::pref_code_rewriting(ui, &mut opts),
                                5 => Self::pref_copy_paste(ui, &mut opts),
                                6 => Self::pref_css_styles(ui, &mut opts),
                                7 => Self::pref_extract(ui, &mut opts),
                                8 => Self::pref_file_compare(ui, &mut opts),
                                9 => Self::pref_editors(ui, &mut opts),
                                10 => Self::pref_fonts(ui, &mut opts),
                                11 => Self::pref_git(ui, &mut opts),
                                12 => Self::pref_highlighting(ui, &mut opts),
                                13 => Self::pref_updates(ui, &mut opts),
                                14 => Self::pref_interface(ui, &mut opts),
                                15 => Self::pref_invisible(ui, &mut opts),
                                16 => Self::pref_linting(ui, &mut opts),
                                17 => Self::pref_new_document(ui, &mut opts),
                                18 => Self::pref_guides(ui, &mut opts),
                                19 => Self::pref_php(ui, &mut opts),
                                20 => Self::pref_rtp(ui, &mut opts),
                                21 => Self::pref_site(ui, &mut opts),
                                22 => Self::pref_sync(ui, &mut opts),
                                23 => Self::pref_w3c(ui, &mut opts),
                                24 => Self::pref_window_sizes(ui, &mut opts),
                                _ => {}
                            }
                            ui.add_space(24.0);
                        });
                },
            );

            // ------------------------------------------------------------ footer
            let bar = Rect::from_min_size(
                Pos2::new(body.left(), body.bottom() - footer_h),
                Vec2::new(body.width(), footer_h),
            );
            ui.painter().rect_filled(bar, 0, theme::CHROME);
            ui.painter().line_segment(
                [bar.left_top(), bar.right_top()],
                Stroke::new(1.0, theme::BORDER),
            );
            let help_rect = Rect::from_min_size(
                Pos2::new(bar.left() + 20.0, bar.top() + 12.0),
                Vec2::new(66.0, 21.0),
            );
            let help = ui.interact(help_rect, egui::Id::new("dw_pref_help"), Sense::click());
            ui.painter().rect_stroke(
                help_rect,
                10.5,
                Stroke::new(1.0, theme::BORDER_SOFT),
                egui::StrokeKind::Inside,
            );
            ui.painter().text(
                help_rect.center(),
                Align2::CENTER_CENTER,
                "Help",
                FontId::proportional(11.5),
                theme::TEXT,
            );
            if help.clicked() {
                self.toast("Preferences help: pick a category on the left, then Apply");
            }

            let apply_rect = Rect::from_min_size(
                Pos2::new(bar.right() - 96.0, bar.top() + 11.0),
                Vec2::new(76.0, 23.0),
            );
            let close_rect = Rect::from_min_size(
                Pos2::new(apply_rect.left() - 86.0, bar.top() + 11.0),
                Vec2::new(76.0, 23.0),
            );
            let close_btn = ui.interact(close_rect, egui::Id::new("dw_pref_close"), Sense::click());
            ui.painter().rect_stroke(
                close_rect,
                11.5,
                Stroke::new(1.0, theme::BORDER_SOFT),
                egui::StrokeKind::Inside,
            );
            ui.painter().text(
                close_rect.center(),
                Align2::CENTER_CENTER,
                "Close",
                FontId::proportional(11.5),
                theme::TEXT,
            );
            if close_btn.clicked() {
                close = true;
            }
            let apply_btn = ui.interact(apply_rect, egui::Id::new("dw_pref_apply"), Sense::click());
            let apply_fill = if apply_btn.hovered() {
                Color32::from_rgb(0x4a, 0x4a, 0x4a)
            } else {
                Color32::from_rgb(0x3b, 0x3b, 0x3b)
            };
            ui.painter().rect_filled(apply_rect, 11.5, apply_fill);
            ui.painter().rect_stroke(
                apply_rect,
                11.5,
                Stroke::new(1.0, Color32::from_rgb(0x8d, 0x8d, 0x8d)),
                egui::StrokeKind::Inside,
            );
            ui.painter().text(
                apply_rect.center(),
                Align2::CENTER_CENTER,
                "Apply",
                FontId::proportional(11.5),
                Color32::WHITE,
            );
            if apply_btn.clicked() {
                apply = true;
            }
        });

        if let Some(r) = &response {
            if r.response.clicked() {
                // Clicking the window body just takes focus.
            }
        }

        self.d.pref_cat = active;
        if apply {
            self.prefs.opts = opts;
            self.persist_chrome();
            if !self.prefs.opts.show_start_screen
                && self.screen == crate::Screen::Welcome
                && !self.recents.is_empty()
            {
                if let Some(path) = self.recents.first().cloned() {
                    self.open_document_in_site(path);
                }
            }
            self.toast("Preferences applied");
        }
        if !open || close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.dialog = crate::Dialog::None;
        }
    }

    // ---------------------------------------------------------------- General

    fn pref_general(ui: &mut Ui, o: &mut PrefOptions) {
        page_title(ui, "General");
        section(ui, "Document options:", |ui| {
            check(ui, &mut o.show_start_screen, "Show Start Screen");
            check(ui, &mut o.reopen_documents, "Reopen documents on startup");
            check(
                ui,
                &mut o.warn_read_only,
                "Warn when opening read-only files",
            );
            check(ui, &mut o.enable_related_files, "Enable Related Files");
            ui.horizontal(|ui| {
                ui.add_space(18.0);
                ui.label(
                    RichText::new("Discover Dynamically-Related Files:")
                        .size(11.0)
                        .color(theme::TEXT_DIM),
                );
                combo(
                    ui,
                    "dw_pref_related",
                    &mut o.related_discovery,
                    &["Manually", "Automatically"],
                    120.0,
                );
            });
        });
        ui.add_space(6.0);
        section(ui, "", |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Update links when moving files:")
                        .size(11.0)
                        .color(theme::TEXT_DIM),
                );
                combo(
                    ui,
                    "dw_pref_links",
                    &mut o.update_links,
                    &["Prompt", "Always", "Never"],
                    120.0,
                );
            });
            ui.add_space(4.0);
            check(
                ui,
                &mut o.show_insert_dialog,
                "Show dialog when inserting objects",
            );
        });
        ui.add_space(8.0);
        section(ui, "Editing options:", |ui| {
            check(ui, &mut o.dbl_byte_input, "Enable double-byte inline input");
            check(
                ui,
                &mut o.plain_after_heading,
                "Switch to plain paragraph after heading",
            );
            check(
                ui,
                &mut o.multiple_spaces,
                "Allow multiple consecutive spaces",
            );
            check(
                ui,
                &mut o.strong_em,
                "Use <strong> and <em> in place of <b> and <i>",
            );
            check(
                ui,
                &mut o.warn_editable_nested,
                "Warn when placing editable regions within <p> or <h1>-<h6> tags",
            );
            check(
                ui,
                &mut o.limit_undo_document,
                "Limit undo actions to the active document",
            );
        });
        ui.add_space(10.0);
        section(ui, "", |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Maximum number of history steps:")
                        .size(11.0)
                        .color(theme::TEXT_DIM),
                );
                let mut steps = o.history_steps as i32;
                if ui
                    .add(
                        egui::DragValue::new(&mut steps)
                            .range(1..=200)
                            .speed(1.0)
                            .fixed_decimals(0),
                    )
                    .changed()
                {
                    o.history_steps = steps.clamp(1, 200) as u32;
                }
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Spelling dictionary:")
                        .size(11.0)
                        .color(theme::TEXT_DIM),
                );
                combo(
                    ui,
                    "dw_pref_dict",
                    &mut o.spelling_dict,
                    &[
                        "English (United States)",
                        "English (United Kingdom)",
                        "Deutsch",
                        "Français",
                        "Español",
                    ],
                    190.0,
                );
            });
        });
    }

    fn pref_accessibility(ui: &mut Ui, o: &mut PrefOptions) {
        page_title(ui, "Accessibility");
        ui.label(
            RichText::new("Show attributes when inserting:")
                .size(11.0)
                .color(theme::TEXT_DIM),
        );
        ui.add_space(6.0);
        ui.vertical(|ui| {
            check(ui, &mut o.a11y_media, "Media");
            ui.add_space(4.0);
            check(
                ui,
                &mut o.a11y_keep_focus,
                "Keep focus in the panel when opening",
            );
            ui.add_space(4.0);
            check(
                ui,
                &mut o.a11y_offscreen,
                "Offscreen rendering (need to disable when using screen readers)",
            );
        });
    }

    fn pref_code_format(ui: &mut Ui, o: &mut PrefOptions) {
        page_title(ui, "Code Format");
        section(ui, "Indent:", |ui| {
            check(ui, &mut o.indent_use, "with");
            ui.horizontal(|ui| {
                let mut n = o.indent_size as i32;
                if ui
                    .add(egui::DragValue::new(&mut n).range(1..=12).fixed_decimals(0))
                    .changed()
                {
                    o.indent_size = n.clamp(1, 12) as u32;
                }
                combo(
                    ui,
                    "dw_pref_indent_unit",
                    &mut o.indent_unit,
                    &["Spaces", "Tabs"],
                    100.0,
                );
            });
        });
        ui.add_space(6.0);
        section(ui, "Tab size:", |ui| {
            ui.horizontal(|ui| {
                let mut n = o.tab_size as i32;
                if ui
                    .add(egui::DragValue::new(&mut n).range(1..=12).fixed_decimals(0))
                    .changed()
                {
                    o.tab_size = n.clamp(1, 12) as u32;
                }
                check(ui, &mut o.insert_spaces, "Insert as spaces");
            });
        });
        ui.add_space(6.0);
        section(ui, "Emmet:", |ui| {
            check(
                ui,
                &mut o.emmet_tab,
                "Expand abbreviations using the Tab key",
            );
        });
        ui.add_space(6.0);
        section(ui, "Line break type:", |ui| {
            combo(
                ui,
                "dw_pref_break",
                &mut o.line_break,
                &["CR LF (Windows)", "LF (Mac OS X)", "CR (Macintosh)"],
                170.0,
            );
        });
        ui.add_space(6.0);
        section(ui, "TD tag:", |ui| {
            check(
                ui,
                &mut o.td_no_break,
                "Do not include a break inside the TD tag",
            );
        });
        ui.add_space(6.0);
        section(ui, "Advanced Formatting:", |ui| {
            if ui
                .button(RichText::new("Tag Libraries…").size(11.0))
                .clicked()
            {
                // The library list is shared with the code formatter; nothing to
                // edit in this build yet.
            }
        });
        ui.add_space(6.0);
        section(ui, "Minimum code folding size:", |ui| {
            ui.horizontal(|ui| {
                let mut n = o.fold_min as i32;
                if ui
                    .add(egui::DragValue::new(&mut n).range(1..=99).fixed_decimals(0))
                    .changed()
                {
                    o.fold_min = n.clamp(1, 99) as u32;
                }
                ui.label(RichText::new("lines").size(11.0).color(theme::TEXT_DIM));
            });
        });
    }

    fn pref_code_hints(ui: &mut Ui, o: &mut PrefOptions) {
        page_title(ui, "Code Hints");
        section(ui, "Close tags:", |ui| {
            if radio(ui, &mut o.close_tags, 0, "After typing \u{201c}</\u{201d}") {}
            if radio(
                ui,
                &mut o.close_tags,
                1,
                "After typing the open tags \u{201c}>\u{201d}",
            ) {}
            if radio(ui, &mut o.close_tags, 2, "Never") {}
            check(
                ui,
                &mut o.auto_indent_close,
                "Enable auto-indent for close tags",
            );
        });
        ui.add_space(12.0);
        section(ui, "Options:", |ui| {
            check(ui, &mut o.code_hints, "Enable code hints");
            check(ui, &mut o.hint_tooltips, "Enable description tooltips");
        });
        ui.add_space(12.0);
        section(ui, "Auto Completion:", |ui| {
            check(ui, &mut o.auto_braces, "Auto-insert Braces");
            check(ui, &mut o.auto_quotes, "Auto-insert Quotes");
        });
    }

    fn pref_code_rewriting(ui: &mut Ui, o: &mut PrefOptions) {
        page_title(ui, "Code Rewriting");
        section(ui, "Rewrite code:", |ui| {
            check(
                ui,
                &mut o.rewrite_invalid,
                "Fix invalidly nested and unclosed tags",
            );
            check(
                ui,
                &mut o.rename_form_items,
                "Rename form items when pasting",
            );
            check(ui, &mut o.remove_extra_close, "Remove extra closing tags");
            ui.add_enabled_ui(false, |ui| {
                let mut warn = o.warn_fixing;
                check(ui, &mut warn, "Warn when fixing or removing tags");
            });
        });
        ui.add_space(8.0);
        section(ui, "Never rewrite code:", |ui| {
            ui.horizontal(|ui| {
                check(ui, &mut o.encode_attr, "In files with extensions");
                ui.add(
                    egui::TextEdit::singleline(&mut o.never_rewrite_exts)
                        .desired_width(330.0)
                        .font(FontId::monospace(9.5)),
                );
            });
        });
        ui.add_space(8.0);
        section(ui, "Special characters:", |ui| {
            check(
                ui,
                &mut o.encode_attr,
                "Encode <, >, &, and \u{201c} in attribute values using &;",
            );
        });
        ui.add_space(8.0);
        section(ui, "URL encoding:", |ui| {
            if radio(
                ui,
                &mut o.url_encoding,
                0,
                "Do not encode special characters",
            ) {}
            if radio(
                ui,
                &mut o.url_encoding,
                1,
                "Encode special characters in URLs using &#",
            ) {}
            if radio(
                ui,
                &mut o.url_encoding,
                2,
                "Encode special characters in URLs using %",
            ) {}
        });
    }

    fn pref_copy_paste(ui: &mut Ui, o: &mut PrefOptions) {
        page_title(ui, "Copy/Paste");
        ui.label(
            RichText::new("Edit > Paste from other applications into design view pastes:")
                .size(11.0)
                .color(theme::TEXT_DIM),
        );
        ui.add_space(8.0);
        ui.vertical(|ui| {
            if radio(ui, &mut o.paste_mode, 0, "Text only") {}
            if radio(
                ui,
                &mut o.paste_mode,
                1,
                "Text with structure (paragraphs, lists, tables, etc.)",
            ) {}
            if radio(
                ui,
                &mut o.paste_mode,
                2,
                "Text with structure plus basic formatting (bold, italic)",
            ) {}
            if radio(
                ui,
                &mut o.paste_mode,
                3,
                "Text with structure plus full formatting (bold, italic, styles)",
            ) {}
        });
        ui.add_space(14.0);
        ui.vertical(|ui| {
            check(ui, &mut o.retain_line_breaks, "Retain line breaks");
            check(
                ui,
                &mut o.clean_word_spacing,
                "Clean up Word paragraph spacing",
            );
            check(
                ui,
                &mut o.smart_quotes,
                "Convert smart quotes to straight quotes",
            );
        });
    }

    fn pref_css_styles(ui: &mut Ui, o: &mut PrefOptions) {
        page_title(ui, "CSS Styles");
        section(ui, "Use shorthand for:", |ui| {
            check(ui, &mut o.shorthand_font, "Font");
            check(ui, &mut o.shorthand_margin, "Margin and padding");
            check(ui, &mut o.shorthand_radius, "Border Radius");
            check(ui, &mut o.shorthand_border, "Border and border width");
            check(ui, &mut o.shorthand_list, "List-Style");
            check(ui, &mut o.shorthand_transition, "Transition");
        });
        ui.add_space(12.0);
        section(ui, "When editing CSS rules:", |ui| {
            if radio(
                ui,
                &mut o.css_edit_shorthand,
                0,
                "If original used shorthand",
            ) {}
            if radio(
                ui,
                &mut o.css_edit_shorthand,
                1,
                "According to settings above",
            ) {}
            ui.add_space(2.0);
            check(ui, &mut o.open_css_modified, "Open CSS files when modified");
        });
        ui.add_space(12.0);
        section(ui, "CSS Prefixes:", |ui| {
            check(ui, &mut o.prefix_webkit, "Webkit");
            check(ui, &mut o.prefix_firefox, "Firefox");
            check(ui, &mut o.prefix_opera, "Opera");
            hint(ui, "Prefixed styles will be added for gradients.");
        });
    }

    fn pref_extract(ui: &mut Ui, o: &mut PrefOptions) {
        page_title(ui, "Extract");
        ui.label(
            RichText::new("Save extracted images as:")
                .size(11.0)
                .color(theme::TEXT_DIM),
        );
        ui.add_space(6.0);
        ui.vertical(|ui| {
            if radio(ui, &mut o.extract_format, 0, "PNG-8 Alpha") {}
            if radio(ui, &mut o.extract_format, 1, "PNG-32") {}
            if radio(ui, &mut o.extract_format, 2, "JPEG") {}
        });
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Extract for Devices")
                    .size(11.0)
                    .color(theme::TEXT_DIM),
            );
            ui.label(
                RichText::new("(Learn more)")
                    .size(10.5)
                    .color(theme::ACCENT),
            );
        });
        ui.add_space(6.0);

        // Device table: Extract as / Suffix / Folder.
        let rows = [
            ("LDPI", "", ""),
            ("MDPI/1x", "@1x", "mdpi/"),
            ("TVDPI", "", ""),
            ("HDPI", "", ""),
            ("XHDPI/Retina 2x", "@2x", "xhdpi-2x/"),
            ("XXHDPI/Retina 3x", "@3x", "xxhdpi-3x/"),
            ("XXXHDPI", "", ""),
        ];
        egui::Frame::NONE
            .fill(theme::PANEL_ALT)
            .stroke(Stroke::new(1.0, theme::BORDER))
            .inner_margin(Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.set_width(466.0);
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::new(4.0, 16.0), Sense::hover());
                    let _ = r;
                    ui.add_space(24.0);
                    ui.label(
                        RichText::new("Extract as")
                            .size(10.5)
                            .color(theme::TEXT_DIM),
                    );
                    ui.add_space(66.0);
                    ui.label(RichText::new("Suffix").size(10.5).color(theme::TEXT_DIM));
                    ui.add_space(52.0);
                    ui.label(RichText::new("Folder").size(10.5).color(theme::TEXT_DIM));
                });
                ui.add_space(2.0);
                for (i, (name, suffix, folder)) in rows.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut o.extract_devices[i], "");
                        ui.add_space(4.0);
                        ui.label(RichText::new(*name).size(11.0));
                        ui.add_space(26.0);
                        ui.label(RichText::new(*suffix).size(10.5).color(theme::TEXT_DIM));
                        ui.add_space(34.0);
                        ui.label(RichText::new(*folder).size(10.5).color(theme::TEXT_DIM));
                    });
                }
            });
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Preferred font unit:")
                    .size(11.0)
                    .color(theme::TEXT_DIM),
            );
            combo(
                ui,
                "dw_pref_font_unit",
                &mut o.font_unit,
                &["px", "em", "rem", "%"],
                110.0,
            );
        });
        ui.add_space(14.0);
        ui.separator();
        ui.add_space(8.0);
        ui.label(
            RichText::new(
                "WebCraft caches data generated by Extract usage. This data includes metadata and images used to render PSD files inside the Extract panel. Click the \u{201c}Clear Cache\u{201d} button to delete this data.",
            )
            .size(10.0)
            .color(theme::TEXT_FAINT),
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Cache used:")
                    .size(10.5)
                    .color(theme::TEXT_DIM),
            );
            ui.label(RichText::new("0 MB").size(10.5));
            ui.add_space(10.0);
            if ui.button(RichText::new("Clear Cache").size(10.5)).clicked() {}
        });
    }

    // ------------------------------------------------------- simpler pages

    fn pref_file_compare(ui: &mut Ui, o: &mut PrefOptions) {
        page_title(ui, "File Compare");
        section(ui, "Compare:", |ui| {
            check(ui, &mut o.compare_by_content, "Compare files by content");
            check(
                ui,
                &mut o.compare_ignore_whitespace,
                "Ignore whitespace differences",
            );
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Show changes:")
                        .size(11.0)
                        .color(theme::TEXT_DIM),
                );
                combo(
                    ui,
                    "dw_pref_cmp_layout",
                    &mut o.compare_layout,
                    &["Inline", "Side by side"],
                    130.0,
                );
            });
        });
        ui.add_space(12.0);
        hint(
            ui,
            "Compared files open in a split view with the differences highlighted.",
        );
    }

    fn pref_editors(ui: &mut Ui, o: &mut PrefOptions) {
        page_title(ui, "File Types / Editors");
        section(ui, "Open with WebCraft:", |ui| {
            ui.add(
                egui::TextEdit::singleline(&mut o.editor_extensions)
                    .desired_width(400.0)
                    .font(FontId::monospace(10.5)),
            );
            hint(ui, "Extensions handled by the built-in code editor.");
        });
        ui.add_space(12.0);
        if ui
            .button(RichText::new("External Editors…").size(11.0))
            .clicked()
        {}
    }

    fn pref_fonts(ui: &mut Ui, o: &mut PrefOptions) {
        page_title(ui, "Fonts");
        section(ui, "Editor font:", |ui| {
            combo(
                ui,
                "dw_pref_font_family",
                &mut o.font_family,
                &["System proportional", "System monospace", "Serif"],
                190.0,
            );
            ui.horizontal(|ui| {
                ui.label(RichText::new("Size:").size(11.0).color(theme::TEXT_DIM));
                let mut n = o.font_size as i32;
                if ui
                    .add(egui::DragValue::new(&mut n).range(8..=24).fixed_decimals(0))
                    .changed()
                {
                    o.font_size = n.clamp(8, 24) as u32;
                }
                ui.label(RichText::new("pt").size(10.5).color(theme::TEXT_FAINT));
            });
        });
        ui.add_space(12.0);
        hint(
            ui,
            "Code text size and the line-number gutter live in Customize Workspace.",
        );
    }

    fn pref_git(ui: &mut Ui, o: &mut PrefOptions) {
        page_title(ui, "Git");
        section(ui, "Version control:", |ui| {
            check(ui, &mut o.git_enabled, "Enable Git integration");
            check(
                ui,
                &mut o.git_auto_stage,
                "Automatically stage deleted files",
            );
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Default branch:")
                        .size(11.0)
                        .color(theme::TEXT_DIM),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut o.git_branch)
                        .desired_width(160.0)
                        .font(FontId::monospace(10.5)),
                );
            });
        });
        ui.add_space(12.0);
        hint(
            ui,
            "The Git panel shows status, the diff and the commit history.",
        );
    }

    fn pref_highlighting(ui: &mut Ui, o: &mut PrefOptions) {
        page_title(ui, "Highlighting");
        section(ui, "Syntax colours:", |ui| {
            check(ui, &mut o.hl_colours, "Enable syntax colouring");
            check(ui, &mut o.hl_bold_tags, "Bold tag names");
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Colour theme:")
                        .size(11.0)
                        .color(theme::TEXT_DIM),
                );
                combo(
                    ui,
                    "dw_pref_hl_theme",
                    &mut o.hl_theme,
                    &["Dark (default)", "High contrast"],
                    150.0,
                );
            });
        });
    }

    fn pref_updates(ui: &mut Ui, o: &mut PrefOptions) {
        page_title(ui, "In-App Updates");
        section(ui, "Check for updates:", |ui| {
            if radio(ui, &mut o.update_mode, 0, "Automatically (recommended)") {}
            if radio(ui, &mut o.update_mode, 1, "Manually") {}
            if radio(ui, &mut o.update_mode, 2, "Never") {}
        });
        ui.add_space(10.0);
        hint(ui, "You are running the current build of WebCraft.");
    }

    fn pref_interface(ui: &mut Ui, o: &mut PrefOptions) {
        page_title(ui, "Interface");
        section(ui, "Panels:", |ui| {
            check(ui, &mut o.ui_tooltips, "Show tooltips");
            check(ui, &mut o.ui_remember_panels, "Remember panel positions");
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Interface scale:")
                        .size(11.0)
                        .color(theme::TEXT_DIM),
                );
                combo(
                    ui,
                    "dw_pref_scale",
                    &mut o.ui_scale,
                    &["100%", "125%", "150%"],
                    100.0,
                );
            });
        });
    }

    fn pref_invisible(ui: &mut Ui, o: &mut PrefOptions) {
        page_title(ui, "Invisible Elements");
        section(ui, "Show markers for:", |ui| {
            check(ui, &mut o.inv_anchors, "Named anchors");
            check(ui, &mut o.inv_scripts, "Scripts");
            check(ui, &mut o.inv_comments, "Comments");
            check(ui, &mut o.inv_breaks, "Line breaks");
            check(ui, &mut o.inv_tables, "Table borders");
        });
    }

    fn pref_linting(ui: &mut Ui, o: &mut PrefOptions) {
        page_title(ui, "Linting");
        section(ui, "Validation:", |ui| {
            check(ui, &mut o.lint_on_save, "Lint when a file is saved");
            check(ui, &mut o.lint_warnings_only, "Show warnings only");
            ui.horizontal(|ui| {
                ui.label(RichText::new("Profile:").size(11.0).color(theme::TEXT_DIM));
                combo(
                    ui,
                    "dw_pref_lint_profile",
                    &mut o.lint_profile,
                    &["HTML5", "XHTML 1.0 Strict", "Accessibility"],
                    160.0,
                );
            });
        });
        ui.add_space(10.0);
        if ui
            .button(RichText::new("Validate Open Document Now").size(11.0))
            .clicked()
        {}
    }

    fn pref_new_document(ui: &mut Ui, o: &mut PrefOptions) {
        page_title(ui, "New Document");
        section(ui, "Default document:", |ui| {
            combo(
                ui,
                "dw_pref_newdoc",
                &mut o.newdoc_kind,
                &["HTML page", "Stylesheet", "Script"],
                150.0,
            );
            check(
                ui,
                &mut o.newdoc_starter,
                "Start from the current starter page",
            );
        });
    }

    fn pref_guides(ui: &mut Ui, o: &mut PrefOptions) {
        page_title(ui, "New Feature Guides");
        ui.vertical(|ui| {
            check(
                ui,
                &mut o.guides_at_startup,
                "Show feature guides at startup",
            );
        });
        ui.add_space(10.0);
        hint(ui, "Guides point at newly added panels and tools.");
    }

    fn pref_php(ui: &mut Ui, o: &mut PrefOptions) {
        page_title(ui, "PHP");
        section(ui, "PHP support:", |ui| {
            check(ui, &mut o.php_syntax, "Colour PHP blocks in the code view");
            check(
                ui,
                &mut o.php_local_preview,
                "Render PHP tags as placeholders in Design view",
            );
        });
    }

    fn pref_rtp(ui: &mut Ui, o: &mut PrefOptions) {
        page_title(ui, "Real-time Preview");
        section(ui, "Preview source:", |ui| {
            if radio(
                ui,
                &mut o.rtp_mode,
                0,
                "Built-in preview (no server needed)",
            ) {}
            if radio(ui, &mut o.rtp_mode, 1, "Local testing server") {}
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Preview URL:")
                        .size(11.0)
                        .color(theme::TEXT_DIM),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut o.rtp_url)
                        .desired_width(240.0)
                        .font(FontId::monospace(10.5)),
                );
            });
        });
    }

    fn pref_site(ui: &mut Ui, o: &mut PrefOptions) {
        page_title(ui, "Site");
        section(ui, "On save:", |ui| {
            check(ui, &mut o.site_check_links, "Check links after saving");
            check(
                ui,
                &mut o.site_confirm_delete,
                "Confirm before deleting site files",
            );
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Default site folder:")
                        .size(11.0)
                        .color(theme::TEXT_DIM),
                );
                ui.add(egui::TextEdit::singleline(&mut o.site_default_folder).desired_width(190.0));
            });
        });
    }

    fn pref_sync(ui: &mut Ui, o: &mut PrefOptions) {
        page_title(ui, "Sync Settings");
        section(ui, "Remote sync:", |ui| {
            check(
                ui,
                &mut o.sync_on_save,
                "Sync to the server when a file is saved",
            );
            check(
                ui,
                &mut o.sync_compare,
                "Compare local and remote copies before syncing",
            );
        });
    }

    fn pref_w3c(ui: &mut Ui, o: &mut PrefOptions) {
        page_title(ui, "W3C Validator");
        section(ui, "Validator:", |ui| {
            if radio(ui, &mut o.w3c_mode, 0, "Use the built-in validator") {}
            if radio(ui, &mut o.w3c_mode, 1, "Use the W3C online validator") {}
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Service URL:")
                        .size(11.0)
                        .color(theme::TEXT_DIM),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut o.w3c_url)
                        .desired_width(280.0)
                        .font(FontId::monospace(10.5)),
                );
            });
        });
    }

    fn pref_window_sizes(ui: &mut Ui, o: &mut PrefOptions) {
        page_title(ui, "Window Sizes");
        section(ui, "Panel widths:", |ui| {
            for (i, label) in ["Left rail", "Files panel", "Right dock", "Bottom dock"]
                .iter()
                .enumerate()
            {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(*label).size(11.0).color(theme::TEXT_DIM));
                    let mut v = o.panel_sizes[i];
                    if ui
                        .add(egui::DragValue::new(&mut v).range(80.0..=720.0).speed(1.0))
                        .changed()
                    {
                        o.panel_sizes[i] = v;
                    }
                    ui.label(RichText::new("px").size(10.0).color(theme::TEXT_FAINT));
                });
            }
            if ui.button(RichText::new("Reset Sizes").size(10.5)).clicked() {
                o.panel_sizes = PrefOptions::default().panel_sizes;
            }
        });
    }
}
