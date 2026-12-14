//! The bottom Property inspector bar: an HTML tab (Format, Class, ID, Link,
//! formatting buttons, Page Properties, Font, Size, Colour, Align, Weight,
//! Title, Target, List) and a CSS tab (Selector, Font, Size, Color + Swatch,
//! Background, Margin, Padding). Writes go to the selected element's inline
//! style or attributes, mirroring the web build's inspector.

use eframe::egui::{
    self, Align2, Color32, ComboBox, FontId, Id, Key, Margin, Pos2, Rect, RichText, Sense, Stroke,
    TextEdit, Ui, Vec2,
};

use crate::theme;
use crate::{App, attr};

pub(crate) const FONT_STACKS: [(&str, &str); 13] = [
    ("", "Default"),
    ("Georgia, serif", "Georgia (serif)"),
    ("'Times New Roman', Times, serif", "Times New Roman (serif)"),
    ("Garamond, Georgia, serif", "Garamond (serif)"),
    ("Arial, Helvetica, sans-serif", "Arial (sans-serif)"),
    ("Helvetica, Arial, sans-serif", "Helvetica (sans-serif)"),
    ("Verdana, sans-serif", "Verdana (sans-serif)"),
    (
        "'Century Gothic', sans-serif",
        "Century Gothic (sans-serif)",
    ),
    ("'Trebuchet MS', sans-serif", "Trebuchet MS (sans-serif)"),
    ("Tahoma, sans-serif", "Tahoma (sans-serif)"),
    (
        "'Courier New', Courier, monospace",
        "Courier New (monospace)",
    ),
    ("Impact, sans-serif", "Impact (display)"),
    ("system-ui, sans-serif", "System UI (sans-serif)"),
];

const WEIGHTS: [(&str, &str); 5] = [
    ("400", "Normal"),
    ("500", "Medium (500)"),
    ("600", "Semibold (600)"),
    ("700", "Bold (700)"),
    ("800", "Black (800)"),
];

const TRANSFORMS: [(&str, &str); 5] = [
    ("none", "None"),
    ("uppercase", "UPPERCASE"),
    ("lowercase", "lowercase"),
    ("capitalize", "Capitalize"),
    ("full-width", "Full width"),
];

const TARGETS: [(&str, &str); 5] = [
    ("", "None"),
    ("_blank", "_blank"),
    ("_self", "_self"),
    ("_parent", "_parent"),
    ("_top", "_top"),
];

pub(crate) fn hex_color(s: &str) -> Option<Color32> {
    let s = s.trim().trim_start_matches('#');
    let full = if s.len() == 3 || s.len() == 4 {
        s.chars().flat_map(|c| [c, c]).collect::<String>()
    } else {
        s.to_string()
    };
    if full.len() != 6 && full.len() != 8 {
        return None;
    }
    let parse = |i: usize| u8::from_str_radix(&full[i..i + 2], 16).ok();
    Some(Color32::from_rgb(parse(0)?, parse(2)?, parse(4)?))
}

pub(crate) fn to_hex(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

fn small(ui: &mut Ui, text: impl Into<String>) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(text.into()).size(9.5)).frame(false))
}

impl App {
    pub(crate) fn apply_style_attr(&mut self, prop: &str, value: &str) {
        let Some(id) = self.selected else { return };
        if self.dom.get(id).map(|n| n.kind) != Some(0) {
            return;
        }
        let value = value.trim().to_string();
        // Class-first: an element with a class gets a clean `.class` rule in
        // the generated stylesheet. Only classless elements fall back to an
        // inline declaration.
        let html = dw_engine::api_style_class_set(&self.html_text(), id, prop, &value);
        self.set_html(html);
    }

    pub(crate) fn apply_html_attr(&mut self, name: &str, value: &str) {
        let Some(id) = self.selected else { return };
        if self.dom.get(id).map(|n| n.kind) != Some(0) {
            return;
        }
        let html = dw_engine::api_set_attr(&self.html_text(), id, name, value.trim());
        self.set_html(html);
    }

    /// Fires when the user commits a single-line field (Enter or focus-out).
    pub(crate) fn commit(resp: &egui::Response, ui: &Ui) -> bool {
        resp.lost_focus() || (resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
    }

    pub fn set_bar_tab(&mut self, tab: u8) {
        self.prop_tab = tab;
    }

    /// The Property inspector. `ui` is the whole bar strip.
    pub fn property_bar(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect();
        theme::vgrad(
            ui.painter(),
            rect,
            Color32::from_rgb(0x2d, 0x30, 0x35),
            Color32::from_rgb(0x26, 0x28, 0x2d),
        );
        ui.painter().line_segment(
            [rect.left_top(), rect.right_top()],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 14)),
        );

        // Header strip: "Property" + HTML/CSS tabs + collapse chevron.
        let header_h = 22.0;
        let header = Rect::from_min_size(rect.left_top(), Vec2::new(rect.width(), header_h));
        let p = ui.painter().clone();
        theme::vgrad(
            &p,
            header,
            Color32::from_rgb(0x2b, 0x2e, 0x33),
            Color32::from_rgb(0x23, 0x25, 0x29),
        );
        p.line_segment(
            [header.left_bottom(), header.right_bottom()],
            Stroke::new(1.0, theme::BORDER),
        );
        p.line_segment(
            [
                Pos2::new(header.left(), header.bottom() + 1.0),
                Pos2::new(header.right(), header.bottom() + 1.0),
            ],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 8)),
        );
        p.text(
            Pos2::new(header.left() + 8.0, header.center().y),
            Align2::LEFT_CENTER,
            "Property",
            FontId::proportional(9.0),
            theme::TEXT_DIM,
        );
        let tab_y = header.center().y;
        for (i, label) in ["HTML", "CSS"].iter().enumerate() {
            let x = header.left() + 62.0 + i as f32 * 52.0;
            let r = Rect::from_min_size(Pos2::new(x, tab_y - 9.0), Vec2::new(44.0, 18.0));
            let active = self.prop_tab == i as u8;
            if active {
                theme::raised(
                    &p,
                    r,
                    3,
                    theme::ACCENT_SOFT,
                    Color32::from_rgb(0x20, 0x39, 0x50),
                    60,
                );
            }
            let resp = ui.interact(r, Id::new(("dw_prop_tab", i)), Sense::click());
            if !active && resp.hovered() {
                p.rect_filled(r, 3, Color32::from_rgba_unmultiplied(255, 255, 255, 12));
            }
            p.text(
                r.center(),
                Align2::CENTER_CENTER,
                *label,
                FontId::proportional(10.0),
                if active {
                    Color32::WHITE
                } else {
                    theme::TEXT_DIM
                },
            );
            if resp.clicked() {
                self.prop_tab = i as u8;
            }
        }
        let chevron = Rect::from_min_size(
            Pos2::new(header.right() - 26.0, tab_y - 9.0),
            Vec2::new(20.0, 18.0),
        );
        let chev_resp = ui.interact(chevron, Id::new("dw_prop_collapse"), Sense::click());
        if chev_resp.hovered() {
            p.rect_filled(chevron, 2, theme::HOVER_ROW);
        }
        p.text(
            chevron.center(),
            Align2::CENTER_CENTER,
            if self.bar_collapsed { "▸" } else { "▾" },
            FontId::proportional(10.0),
            theme::TEXT_DIM,
        );
        if chev_resp.clicked() {
            self.bar_collapsed = !self.bar_collapsed;
        }
        chev_resp.on_hover_text(if self.bar_collapsed {
            "Expand the property inspector"
        } else {
            "Collapse the property inspector"
        });

        if self.bar_collapsed {
            return;
        }

        // Body: four rows, scrolls sideways if the window is narrow.
        let body = Rect::from_min_max(rect.min + Vec2::new(0.0, header_h), rect.max);
        let mut body_ui = ui.new_child(egui::UiBuilder::new().max_rect(body));
        egui::ScrollArea::horizontal()
            .id_salt("dw_prop_bar_scroll")
            .show(&mut body_ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 2.0);
                if self.prop_tab == 0 {
                    self.html_tab(ui);
                } else {
                    self.css_tab(ui);
                }
            });
    }

    // -------------------------------------------------------------- HTML tab

    fn html_tab(&mut self, ui: &mut Ui) {
        let Some(id) = self.selected else {
            self.empty_hint(ui);
            return;
        };
        if self.dom.get(id).map(|n| n.kind) != Some(0) {
            self.empty_hint(ui);
            return;
        }
        let tag = self.dom.get(id).map(|n| n.tag.clone()).unwrap_or_default();

        // Row 1: Format · Class · ID · Link · formatting buttons · Page Properties…
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            ui.label(RichText::new("Format").size(8.5).color(theme::TEXT_FAINT));
            ui.label(RichText::new(&tag).size(9.5).color(theme::TEXT).strong());
            ui.separator();
            ui.label(RichText::new("Class").size(8.5).color(theme::TEXT_FAINT));
            let class_options = self.class_options();
            let selected = attr(&self.dom[id], "class").unwrap_or_default();
            let mut class_pick = if selected.is_empty() {
                "None".to_string()
            } else {
                selected.clone()
            };
            let class_response = ComboBox::from_id_salt("dw_bar_class")
                .width(108.0)
                .selected_text(class_pick.clone())
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut class_pick, "None".to_string(), "None");
                    for option in &class_options {
                        ui.selectable_value(&mut class_pick, option.clone(), option.clone());
                    }
                });
            let _ = class_response;
            if class_pick != selected {
                let new_value = if class_pick == "None" {
                    String::new()
                } else {
                    class_pick
                };
                if new_value != selected {
                    self.apply_html_attr("class", &new_value);
                }
            }
            ui.label(RichText::new("ID").size(8.5).color(theme::TEXT_FAINT));
            let id_resp = ui.add(
                TextEdit::singleline(&mut self.id_buf)
                    .desired_width(86.0)
                    .font(FontId::monospace(9.5))
                    .margin(Margin::symmetric(4, 2)),
            );
            if Self::commit(&id_resp, ui) {
                self.apply_attributes();
            }
            ui.label(RichText::new("Link").size(8.5).color(theme::TEXT_FAINT));
            let href_resp = ui.add(
                TextEdit::singleline(&mut self.bar_href)
                    .desired_width(120.0)
                    .hint_text("https://")
                    .font(FontId::monospace(9.5))
                    .margin(Margin::symmetric(4, 2)),
            );
            if Self::commit(&href_resp, ui) {
                self.apply_html_attr("href", &self.bar_href.clone());
                self.toast("Link updated");
            }
            ui.separator();
            for (label, kind) in [
                ("B", "bold"),
                ("I", "italic"),
                ("U", "underline"),
                ("S", "strike"),
            ] {
                if ui
                    .add(
                        egui::Button::new(RichText::new(label).strong().size(9.5))
                            .min_size(Vec2::new(22.0, 18.0)),
                    )
                    .clicked()
                {
                    self.toggle_text_style(kind);
                }
            }
            if ui
                .button(RichText::new("Clear").size(9.5))
                .on_hover_text("Clear formatting")
                .clicked()
            {
                self.clear_formatting();
            }
            if ui
                .button(RichText::new("Page Properties…").size(9.5))
                .clicked()
            {
                self.open_page_properties();
            }
        });

        // Row 2: Font · Size · Colour · Align · Weight
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            ui.label(RichText::new("Font").size(8.5).color(theme::TEXT_FAINT));
            let current = self.bar_font.clone();
            let font_label = FONT_STACKS
                .iter()
                .find(|(value, _)| value == &current.as_str())
                .map(|(_, label)| *label)
                .unwrap_or("Custom");
            let mut font_pick = current.clone();
            ComboBox::from_id_salt("dw_bar_font")
                .width(150.0)
                .selected_text(font_label)
                .show_ui(ui, |ui| {
                    for (value, label) in FONT_STACKS {
                        ui.selectable_value(&mut font_pick, value.to_string(), label);
                    }
                });
            if font_pick != current {
                self.bar_font = font_pick.clone();
                self.apply_style_attr("font-family", &font_pick);
            }
            ui.label(RichText::new("Size").size(8.5).color(theme::TEXT_FAINT));
            if small(ui, "A−")
                .on_hover_text("Decrease font size")
                .clicked()
            {
                self.bump_font_size(-1);
            }
            let size_resp = ui.add(
                TextEdit::singleline(&mut self.bar_font_size)
                    .desired_width(48.0)
                    .hint_text("13px")
                    .font(FontId::monospace(9.5))
                    .margin(Margin::symmetric(4, 2)),
            );
            if Self::commit(&size_resp, ui) {
                let value = self.bar_font_size.clone();
                self.apply_style_attr("font-size", &value);
            }
            if small(ui, "A+")
                .on_hover_text("Increase font size")
                .clicked()
            {
                self.bump_font_size(1);
            }
            ui.separator();
            ui.label(RichText::new("Colour").size(8.5).color(theme::TEXT_FAINT));
            let mut current =
                hex_color(&self.bar_color).unwrap_or(Color32::from_rgb(0xd2, 0xd2, 0xd2));
            if ui.color_edit_button_srgba(&mut current).changed() {
                let hex = to_hex(current);
                self.bar_color = hex.clone();
                self.apply_style_attr("color", &hex);
            }
            ui.separator();
            ui.label(RichText::new("Align").size(8.5).color(theme::TEXT_FAINT));
            for (align, _label) in [
                ("left", "Align left"),
                ("center", "Align center"),
                ("right", "Align right"),
                ("justify", "Justify"),
            ] {
                if self.align_button(ui, align) {
                    self.bar_align = align.to_string();
                    self.apply_style_attr("text-align", align);
                }
            }
            ui.separator();
            ui.label(RichText::new("Weight").size(8.5).color(theme::TEXT_FAINT));
            let current_weight = if self.bar_weight.is_empty() {
                "400".to_string()
            } else {
                self.bar_weight.clone()
            };
            let mut weight_pick = current_weight.clone();
            let weight_label = WEIGHTS
                .iter()
                .find(|(value, _)| value == &weight_pick.as_str())
                .map(|(_, label)| *label)
                .unwrap_or("Custom");
            ComboBox::from_id_salt("dw_bar_weight")
                .width(108.0)
                .selected_text(weight_label)
                .show_ui(ui, |ui| {
                    for (value, label) in WEIGHTS {
                        ui.selectable_value(&mut weight_pick, value.to_string(), label);
                    }
                });
            if weight_pick != current_weight {
                self.bar_weight = weight_pick.clone();
                self.apply_style_attr("font-weight", &weight_pick);
            }
        });

        // Row 3: Title · Target · List · hint
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            ui.label(RichText::new("Title").size(8.5).color(theme::TEXT_FAINT));
            let title_resp = ui.add(
                TextEdit::singleline(&mut self.bar_title)
                    .desired_width(140.0)
                    .font(FontId::monospace(9.5))
                    .margin(Margin::symmetric(4, 2)),
            );
            if Self::commit(&title_resp, ui) {
                self.apply_html_attr("title", &self.bar_title.clone());
                self.toast("Title updated");
            }
            ui.label(RichText::new("Target").size(8.5).color(theme::TEXT_FAINT));
            let current_target = if self.bar_target.is_empty() {
                "None".to_string()
            } else {
                self.bar_target.clone()
            };
            let mut target_pick = current_target.clone();
            ComboBox::from_id_salt("dw_bar_target")
                .width(72.0)
                .selected_text(target_pick.clone())
                .show_ui(ui, |ui| {
                    for (value, label) in TARGETS {
                        ui.selectable_value(&mut target_pick, value.to_string(), label);
                    }
                });
            if target_pick != current_target {
                let new_value = if target_pick == "None" {
                    String::new()
                } else {
                    target_pick
                };
                self.bar_target = new_value.clone();
                self.apply_html_attr("target", &new_value);
            }
            ui.label(RichText::new("List").size(8.5).color(theme::TEXT_FAINT));
            let li_resp = ui.add(
                TextEdit::singleline(&mut self.bar_li)
                    .desired_width(44.0)
                    .hint_text("—")
                    .font(FontId::monospace(9.5))
                    .margin(Margin::symmetric(4, 2)),
            );
            if Self::commit(&li_resp, ui) {
                self.apply_li_value();
            }
            if ui
                .button(RichText::new("List Item…").size(9.5))
                .on_hover_text("Set the value of a list item (li)")
                .clicked()
            {
                self.apply_li_value();
            }
            ui.separator();
            ui.label(
                RichText::new(
                    "Changes apply to the selected element and are written to the source.",
                )
                .size(8.5)
                .color(theme::TEXT_FAINT),
            );
        });

        // Row 4: Line height · Letter spacing · Transform · Vertical align · Centre
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            ui.label(
                RichText::new("Line height")
                    .size(8.5)
                    .color(theme::TEXT_FAINT),
            );
            let lh_resp = ui.add(
                TextEdit::singleline(&mut self.bar_line_height)
                    .desired_width(52.0)
                    .hint_text("1.5")
                    .font(FontId::monospace(9.5))
                    .margin(Margin::symmetric(4, 2)),
            );
            if Self::commit(&lh_resp, ui) {
                let value = self.bar_line_height.clone();
                self.apply_style_attr("line-height", &value);
            }
            ui.label(
                RichText::new("Letter spacing")
                    .size(8.5)
                    .color(theme::TEXT_FAINT),
            );
            let ls_resp = ui.add(
                TextEdit::singleline(&mut self.bar_letter)
                    .desired_width(52.0)
                    .hint_text("0.5px")
                    .font(FontId::monospace(9.5))
                    .margin(Margin::symmetric(4, 2)),
            );
            if Self::commit(&ls_resp, ui) {
                let value = self.bar_letter.clone();
                self.apply_style_attr("letter-spacing", &value);
            }
            ui.separator();
            ui.label(
                RichText::new("Transform")
                    .size(8.5)
                    .color(theme::TEXT_FAINT),
            );
            let current_transform = if self.bar_transform.is_empty() {
                "none".to_string()
            } else {
                self.bar_transform.clone()
            };
            let mut transform_pick = current_transform.clone();
            let transform_label = TRANSFORMS
                .iter()
                .find(|(value, _)| value == &transform_pick.as_str())
                .map(|(_, label)| *label)
                .unwrap_or("Custom");
            ComboBox::from_id_salt("dw_bar_transform")
                .width(104.0)
                .selected_text(transform_label)
                .show_ui(ui, |ui| {
                    for (value, label) in TRANSFORMS {
                        ui.selectable_value(&mut transform_pick, value.to_string(), label);
                    }
                });
            if transform_pick != current_transform {
                self.bar_transform = transform_pick.clone();
                self.apply_style_attr("text-transform", &transform_pick);
            }
            ui.separator();
            ui.label(RichText::new("Vertical").size(8.5).color(theme::TEXT_FAINT));
            for (value, label) in [("top", "Top"), ("middle", "Middle"), ("bottom", "Bottom")] {
                let active = self.bar_valign.eq_ignore_ascii_case(value);
                if ui
                    .selectable_label(
                        active,
                        RichText::new(label).size(9.0).color(if active {
                            Color32::WHITE
                        } else {
                            theme::TEXT_DIM
                        }),
                    )
                    .on_hover_text(match value {
                        "top" => "Align the text to the top of its box",
                        "middle" => "Centre the text vertically in its box",
                        _ => "Align the text to the bottom of its box",
                    })
                    .clicked()
                {
                    self.bar_valign = value.to_string();
                    self.apply_style_attr("vertical-align", value);
                }
            }
            ui.separator();
            if ui
                .button(RichText::new("Center text & box").size(9.5))
                .on_hover_text("Centre the text, and centre the selected box on the page")
                .clicked()
            {
                self.center_text_and_box();
            }
        });
    }

    // --------------------------------------------------------------- CSS tab

    fn css_tab(&mut self, ui: &mut Ui) {
        let Some(id) = self.selected else {
            self.empty_hint(ui);
            return;
        };
        if self.dom.get(id).map(|n| n.kind) != Some(0) {
            self.empty_hint(ui);
            return;
        }
        // Row 1: Selector · Font · Size · Color · Swatch
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            ui.label(RichText::new("Selector").size(8.5).color(theme::TEXT_FAINT));
            ui.label(
                RichText::new(&self.css_sel)
                    .size(9.0)
                    .color(theme::TEXT)
                    .monospace(),
            );
            ui.separator();
            ui.label(RichText::new("Font").size(8.5).color(theme::TEXT_FAINT));
            let current = self.bar_font.clone();
            let font_label = FONT_STACKS
                .iter()
                .find(|(value, _)| value == &current.as_str())
                .map(|(_, label)| *label)
                .unwrap_or("Custom");
            let mut font_pick = current.clone();
            ComboBox::from_id_salt("dw_bar_font_css")
                .width(140.0)
                .selected_text(font_label)
                .show_ui(ui, |ui| {
                    for (value, label) in FONT_STACKS {
                        ui.selectable_value(&mut font_pick, value.to_string(), label);
                    }
                });
            if font_pick != current {
                self.bar_font = font_pick.clone();
                self.apply_style_attr("font-family", &font_pick);
            }
            ui.label(RichText::new("Size").size(8.5).color(theme::TEXT_FAINT));
            let size_resp = ui.add(
                TextEdit::singleline(&mut self.bar_font_size)
                    .desired_width(52.0)
                    .hint_text("13px")
                    .font(FontId::monospace(9.5))
                    .margin(Margin::symmetric(4, 2)),
            );
            if Self::commit(&size_resp, ui) {
                let value = self.bar_font_size.clone();
                self.apply_style_attr("font-size", &value);
            }
            ui.separator();
            ui.label(RichText::new("Color").size(8.5).color(theme::TEXT_FAINT));
            let tended = ui.add(
                TextEdit::singleline(&mut self.bar_color)
                    .desired_width(74.0)
                    .hint_text("#22201d")
                    .font(FontId::monospace(9.5))
                    .margin(Margin::symmetric(4, 2)),
            );
            if Self::commit(&tended, ui) {
                let value = self.bar_color.clone();
                self.apply_style_attr("color", &value);
            }
            let mut current =
                hex_color(&self.bar_color).unwrap_or(Color32::from_rgb(0x22, 0x20, 0x1d));
            if ui
                .color_edit_button_srgba(&mut current)
                .on_hover_text("Advanced colour picker")
                .changed()
            {
                let hex = to_hex(current);
                self.bar_color = hex.clone();
                self.apply_style_attr("color", &hex);
            }
            ui.label(RichText::new("Swatch").size(8.5).color(theme::TEXT_FAINT));
            let mut swatch = hex_color(&self.bar_bg).unwrap_or(Color32::from_rgb(0x3d, 0x7a, 0x5c));
            if ui
                .color_edit_button_srgba(&mut swatch)
                .on_hover_text("Advanced colour picker — sets the background")
                .changed()
            {
                let hex = to_hex(swatch);
                self.bar_bg = hex.clone();
                self.apply_style_attr("background-color", &hex);
            }
        });

        // Row 2: Background · Margin · Padding · hint
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            ui.label(RichText::new("Background").size(8.5).color(theme::TEXT_FAINT));
            let bg_resp = ui.add(
                TextEdit::singleline(&mut self.bar_bg)
                    .desired_width(76.0)
                    .hint_text("transparent")
                    .font(FontId::monospace(9.5))
                    .margin(Margin::symmetric(4, 2)),
            );
            if Self::commit(&bg_resp, ui) {
                let value = self.bar_bg.clone();
                self.apply_style_attr("background-color", &value);
            }
            let mut bg_color = hex_color(&self.bar_bg).unwrap_or(Color32::from_rgb(0x33, 0x44, 0x35));
            if ui
                .color_edit_button_srgba(&mut bg_color)
                .on_hover_text("Advanced colour picker")
                .changed()
            {
                let hex = to_hex(bg_color);
                self.bar_bg = hex.clone();
                self.apply_style_attr("background-color", &hex);
            }
            ui.separator();
            ui.label(RichText::new("Margin").size(8.5).color(theme::TEXT_FAINT));
            let margin_resp = ui.add(
                TextEdit::singleline(&mut self.bar_margin)
                    .desired_width(52.0)
                    .hint_text("0")
                    .font(FontId::monospace(9.5))
                    .margin(Margin::symmetric(4, 2)),
            );
            if Self::commit(&margin_resp, ui) {
                let value = self.bar_margin.clone();
                self.apply_style_attr("margin", &value);
            }
            ui.label(RichText::new("Padding").size(8.5).color(theme::TEXT_FAINT));
            let padding_resp = ui.add(
                TextEdit::singleline(&mut self.bar_padding)
                    .desired_width(52.0)
                    .hint_text("0")
                    .font(FontId::monospace(9.5))
                    .margin(Margin::symmetric(4, 2)),
            );
            if Self::commit(&padding_resp, ui) {
                let value = self.bar_padding.clone();
                self.apply_style_attr("padding", &value);
            }
            ui.separator();
            ui.label(
                RichText::new("Changes are written to the selected element's styles and appear in both views.")
                    .size(8.5)
                    .color(theme::TEXT_FAINT),
            );
        });
    }

    fn empty_hint(&mut self, ui: &mut Ui) {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.label(
                RichText::new("Select an element in the page, DOM tree or code.")
                    .size(9.5)
                    .color(theme::TEXT_FAINT),
            );
        });
    }

    fn class_options(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for node in &self.dom {
            if node.kind != 0 {
                continue;
            }
            if let Some(classes) = attr(node, "class") {
                for class in classes.split_whitespace() {
                    if !out.iter().any(|c| c == class) {
                        out.push(class.to_string());
                    }
                }
            }
        }
        let css = self.composite_css();
        for rule in dw_engine::api_css_rules(&css) {
            for part in rule.selector.split(',') {
                let part = part.trim();
                if let Some(rest) = part.strip_prefix('.') {
                    let name: String = rest
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                        .collect();
                    if !name.is_empty() && !out.iter().any(|c| c == &name) {
                        out.push(name);
                    }
                }
            }
        }
        out.sort();
        out
    }

    pub(crate) fn bump_font_size(&mut self, delta: i32) {
        let current = self
            .bar_font_size
            .trim()
            .trim_end_matches("px")
            .trim()
            .parse::<f32>()
            .unwrap_or(13.0);
        let next = (current + delta as f32).clamp(6.0, 96.0);
        self.bar_font_size = format!("{next:.0}px");
        let value = self.bar_font_size.clone();
        self.apply_style_attr("font-size", &value);
    }

    /// One click: centre the element's text, then centre the box itself.
    ///
    /// Static blocks get automatic side margins; absolutely positioned boxes
    /// are moved to half the page minus half their width, which both the live
    /// canvas and a real browser render the same way.
    pub(crate) fn center_text_and_box(&mut self) {
        let Some(id) = self.selected else {
            self.toast("Select an element first");
            return;
        };
        if self.dom.get(id).map(|n| n.kind) != Some(0) {
            self.toast("Select an element first");
            return;
        }
        let Some(node) = self.dom.get(id).cloned() else {
            return;
        };
        let mut html = self.html_text();
        html = dw_engine::api_style_set(&html, id, "text-align", "center");
        let position = self.pos_position.to_ascii_lowercase();
        if position == "absolute" || position == "fixed" {
            let width = self
                .pos_w
                .trim()
                .trim_end_matches("px")
                .trim()
                .parse::<f32>()
                .ok();
            if let Some(w) = width {
                let page = self.preview_page.0.max(320.0);
                let left = ((page - w) / 2.0).max(0.0).round();
                html = dw_engine::api_style_set(&html, id, "left", &format!("{left:.0}px"));
            }
            html = dw_engine::api_style_set(&html, id, "right", "auto");
        } else {
            html = dw_engine::api_style_set(&html, id, "margin-left", "auto");
            html = dw_engine::api_style_set(&html, id, "margin-right", "auto");
            if matches!(
                node.tag.to_ascii_lowercase().as_str(),
                "span" | "a" | "strong" | "em" | "b" | "i" | "u" | "small" | "code"
            ) {
                html = dw_engine::api_style_set(&html, id, "display", "block");
            }
        }
        self.set_html(html);
        self.bar_align = "center".into();
        self.toast("Text and box centered");
    }

    fn apply_li_value(&mut self) {
        let Some(id) = self.selected else { return };
        let tag_ok = self
            .dom
            .get(id)
            .map(|n| n.kind == 0 && n.tag.eq_ignore_ascii_case("li"))
            .unwrap_or(false);
        if !tag_ok {
            self.toast("Select a list item (li) first");
            return;
        }
        let value = self.bar_li.trim().to_string();
        let html = dw_engine::api_set_attr(&self.html_text(), id, "value", &value);
        self.set_html(html);
        self.toast(if value.is_empty() {
            "List value cleared"
        } else {
            "List value updated"
        });
    }

    /// Small alignment toggle with painted line icons. Returns true when clicked.
    fn align_button(&mut self, ui: &mut Ui, align: &str) -> bool {
        let active = self.bar_align.eq_ignore_ascii_case(align);
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(20.0, 18.0), Sense::click());
        let p = ui.painter();
        if active {
            p.rect_filled(rect, 2, theme::ACCENT);
        } else if resp.hovered() {
            p.rect_filled(rect, 2, theme::HOVER_ROW);
        }
        let c = rect.center();
        let stroke = Stroke::new(
            1.3,
            if active {
                Color32::WHITE
            } else {
                theme::TEXT_DIM
            },
        );
        let rows = [-3.2f32, 0.0, 3.2];
        let widths = match align {
            "left" => [10.0, 6.0, 10.0],
            "center" => [10.0, 6.0, 10.0],
            "right" => [10.0, 6.0, 10.0],
            _ => [10.0, 10.0, 10.0],
        };
        for (i, dy) in rows.iter().enumerate() {
            let w = widths[i];
            let x0 = match align {
                "left" | "justify" => c.x - 5.0,
                "right" => c.x + 5.0 - w,
                _ => c.x - w / 2.0,
            };
            p.line_segment(
                [Pos2::new(x0, c.y + dy), Pos2::new(x0 + w, c.y + dy)],
                stroke,
            );
        }
        let clicked = resp.clicked();
        resp.on_hover_text(match align {
            "left" => "Align left",
            "center" => "Align center",
            "right" => "Align right",
            _ => "Justify",
        });
        clicked
    }
}

#[cfg(test)]
mod tests {
    use super::hex_color;
    use eframe::egui::Color32;

    #[test]
    fn parses_hex_colors() {
        assert_eq!(hex_color("#fff"), Some(Color32::from_rgb(255, 255, 255)));
        assert_eq!(
            hex_color("#3b3c2d"),
            Some(Color32::from_rgb(0x3b, 0x3c, 0x2d))
        );
        assert_eq!(hex_color("zz"), None);
    }
}
