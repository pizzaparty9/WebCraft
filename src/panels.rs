//! Work area panels: the source editor, the live view, and the Files / DOM /
//! Properties inspector on the right.

use std::path::PathBuf;

use eframe::egui::{
    self, Align, Align2, Color32, ComboBox, Context, FontId, Id, Layout, Margin, Pos2, Rect,
    RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, Vec2, vec2,
};

use crate::{App, attr, code, preview, theme};

/// Notice shown over a server-side page: the HTML half previews, but includes
/// and echoes need a testing server. The short form is used on narrow panes.
const FULL_NOTICE: &str =
    "Dynamically-related files cannot be discovered because a testing server is not defined.";
const SHORT_NOTICE: &str = "Dynamically-related files need a testing server.";

impl App {
    // ------------------------------------------------------------- code

    pub fn code_pane(&mut self, ui: &mut Ui) {
        let full = ui.max_rect();
        theme::vgrad(
            ui.painter(),
            full,
            Color32::from_rgb(0x21, 0x24, 0x28),
            Color32::from_rgb(0x1a, 0x1c, 0x1f),
        );
        // A short penumbra under the tab strip makes the source page feel
        // recessed into the chrome instead of pasted onto it.
        let lip = Rect::from_min_size(full.left_top(), Vec2::new(full.width(), 7.0));
        for i in 0..6 {
            let a = (26.0 * (1.0 - i as f32 / 6.0)) as u8;
            ui.painter().line_segment(
                [
                    Pos2::new(lip.left(), lip.top() + i as f32 + 0.5),
                    Pos2::new(lip.right(), lip.top() + i as f32 + 0.5),
                ],
                Stroke::new(1.0, Color32::from_black_alpha(a)),
            );
        }
        ui.spacing_mut().item_spacing = Vec2::ZERO;

        // Server-template badge: says which language the blocks belong to and
        // that they are protected, without opening another panel.
        let server_ctx = self
            .tabs
            .get(self.active)
            .and_then(|t| crate::site::server_context(&t.path, &t.text));
        if let Some((label, hint)) = server_ctx {
            let (bar, resp) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 17.0), Sense::hover());
            let p = ui.painter();
            p.rect_filled(bar, 0, Color32::from_rgb(0x25, 0x28, 0x2e));
            p.circle_filled(
                Pos2::new(bar.left() + 9.0, bar.center().y),
                2.6,
                Color32::from_rgb(0x7f, 0xb0, 0x7a),
            );
            p.text(
                Pos2::new(bar.left() + 16.0, bar.center().y),
                Align2::LEFT_CENTER,
                format!("{label} template · server blocks stay intact"),
                FontId::proportional(9.0),
                theme::TEXT_DIM,
            );
            p.line_segment(
                [bar.left_bottom(), bar.right_bottom()],
                Stroke::new(1.0, theme::BORDER),
            );
            resp.on_hover_text(hint);
        }

        if self.goto_open {
            self.goto_bar(ui);
            let (line, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
            ui.painter().rect_filled(line, 0, theme::BORDER);
        }

        if self.find_open {
            self.find_bar(ui);
            let (line, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
            ui.painter().rect_filled(line, 0, theme::BORDER);
        }

        // ----------------------------------------------- autocomplete strip
        // Suggest tags/attrs/properties for the word being typed. Far simpler
        // than the website's popup, but genuinely useful and engine-driven.
        if let Some(tab) = self.tabs.get(self.active) {
            let kind = tab.kind;
            let caret_char = self.last_caret_char;
            let text = tab.text.clone();
            let byte = crate::char_to_byte(&text, caret_char);
            let mut word_start = byte;
            let bytes = text.as_bytes();
            let is_name =
                |b: u8| (b as char).is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b':';
            while word_start > 0 && is_name(bytes[word_start - 1]) {
                word_start -= 1;
            }
            let word_len = byte - word_start;
            if word_len >= 2 && self.prefs.opts.code_hints {
                let items = dw_engine::api_complete(&text, byte, kind as u32);
                if !items.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
                        ui.add_space(6.0);
                        ui.label(RichText::new("suggest:").size(9.0).color(theme::TEXT_FAINT));
                        for item in items.iter().take(9) {
                            let first = item.lines().next().unwrap_or(item.as_str());
                            let label: String = first.chars().take(28).collect();
                            let resp = ui.add(egui::Button::new(
                                RichText::new(label).monospace().size(9.5),
                            ));
                            if resp.clicked() {
                                // A snippet may carry its own leading "<"; drop
                                // the one already typed so it is not doubled.
                                let mut start = word_start;
                                if item.starts_with('<')
                                    && start > 0
                                    && text.as_bytes()[start - 1] == b'<'
                                {
                                    start -= 1;
                                }
                                let mut new_text = String::with_capacity(text.len() + item.len());
                                new_text.push_str(&text[..start]);
                                new_text.push_str(item);
                                new_text.push_str(&text[byte..]);
                                let i = self.active;
                                let before = self.tabs[i].text.clone();
                                self.tabs[i].text = new_text;
                                self.push_undo(i, &before, &self.tabs[i].text.clone());
                                if self.tabs[i].kind == 0 {
                                    self.reload();
                                }
                            }
                            resp.on_hover_text(item.as_str());
                        }
                    });
                }
            }
        }

        if self.tabs.is_empty() {
            ui.centered_and_justified(|ui| {
                ui.label(
                    RichText::new("No document open\nFile › Open Folder…")
                        .size(12.0)
                        .color(theme::TEXT_FAINT),
                );
            });
            return;
        }

        let idx = self.active.min(self.tabs.len() - 1);
        let kind = self.tabs[idx].kind;
        let large = self.tabs[idx].text.len() > crate::LARGE_DOC;
        if (self.tabs[idx].tokens_stale || self.tabs[idx].tokens.is_empty())
            && !self.tabs[idx].text.is_empty()
        {
            // Tokenise once per edit, not once per frame. Very large documents
            // (a full page pasted in one go) skip colouring so the view keeps
            // up with the keyboard and the window never stops responding.
            self.tabs[idx].tokens = if large {
                Vec::new()
            } else {
                dw_engine::api_tokens(&self.tabs[idx].text, kind as u32)
            };
            self.tabs[idx].tokens_stale = false;
        }
        let tokens = std::mem::take(&mut self.tabs[idx].tokens);
        let before = self.tabs[idx].text.clone();
        let reveal = self.reveal.take();
        let scroll_line = self.scroll_line.take();

        // Keep a persistent wash behind the selected element's opening tag.
        // It is derived from the current selection rather than `reveal`, so it
        // survives focus changes and still shows after switching back to Code.
        let highlight = if kind == 0 && self.preview_index() == Some(idx) {
            self.selected
                .and_then(|id| self.dom.get(id))
                .map(|node| (node.start, node.open_end.max(node.start + 1)))
                .filter(|(start, end)| end > start && *end <= self.tabs[idx].text.len())
        } else {
            None
        };

        let mut text = std::mem::take(&mut self.tabs[idx].text);
        let triggers: Vec<String> = self
            .snippets
            .items
            .iter()
            .map(|s| s.trigger.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect();
        let info = code::code_editor(
            ui,
            &mut text,
            &tokens,
            reveal,
            scroll_line,
            self.prefs.opts.php_syntax,
            highlight,
            &triggers,
        );
        self.tabs[idx].text = text;
        self.tabs[idx].tokens = tokens;
        self.caret = (info.line, info.col);
        let mut caret_out = info.caret;
        if info.expand && self.expand_snippet_trigger(info.caret) {
            caret_out = self.last_caret_char;
        }
        self.last_caret_char = caret_out;

        if info.changed {
            self.tabs[idx].tokens_stale = true;
            let now = ui.ctx().input(|i| i.time);
            if now - self.last_edit > 0.9 {
                self.typing_group = false;
            }
            self.note_text_edit(idx, &before);
            self.last_edit = now;
            if kind == 0 {
                self.reload();
            }
            ui.ctx().request_repaint();
        }

        if kind == 0 && info.clicked {
            let html = self.tabs[idx].text.clone();
            let byte = crate::char_to_byte(&html, info.caret);
            let node = dw_engine::api_select_at(&html, byte);
            if node < self.dom.len() {
                let changed = self.selected != Some(node);
                self.select_node(node, false);
                if !changed {
                    // Keep the buffers in sync for repeated clicks.
                }
            }
        }
    }

    fn find_bar(&mut self, ui: &mut Ui) {
        let mut next = false;
        let mut prev = false;
        let mut close = false;
        let mut replace_one = false;
        let mut replace_all = false;

        egui::Frame::NONE
            .fill(theme::PANEL)
            .inner_margin(Margin::symmetric(8, 4))
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(RichText::new("Find").size(10.0).color(theme::TEXT_DIM));
                    let resp = ui.add(
                        TextEdit::singleline(&mut self.find_text)
                            .hint_text("Search this document")
                            .desired_width(180.0)
                            .font(FontId::proportional(11.5))
                            .margin(Margin::symmetric(5, 3)),
                    );
                    if resp.changed() {
                        self.find_index = 0;
                    }
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        next = true;
                    }
                    ui.checkbox(&mut self.find_case, RichText::new("Aa").size(10.0));

                    let (hits, count) = match self.tabs.get(self.active) {
                        Some(tab) if !self.find_text.is_empty() => {
                            let h = dw_engine::api_find(&tab.text, &self.find_text, self.find_case);
                            let c = h.len();
                            (h, c)
                        }
                        _ => (Vec::new(), 0),
                    };
                    ui.label(
                        RichText::new(if self.find_text.is_empty() {
                            "—".to_string()
                        } else {
                            format!("{count} matches")
                        })
                        .size(10.0)
                        .color(theme::TEXT_FAINT),
                    );
                    if hits.is_empty() && !self.find_text.is_empty() {
                        ui.label(
                            RichText::new("no results")
                                .size(10.0)
                                .color(Color32::from_rgb(0xd8, 0xb4, 0x5d)),
                        );
                    }
                    if ui
                        .add(egui::Button::new(RichText::new("‹").size(13.0)).frame(false))
                        .clicked()
                    {
                        prev = true;
                    }
                    if ui
                        .add(egui::Button::new(RichText::new("›").size(13.0)).frame(false))
                        .clicked()
                    {
                        next = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(egui::Button::new(RichText::new("x").size(11.0)).frame(false))
                            .clicked()
                        {
                            close = true;
                        }
                    });
                });
                ui.add_space(3.0);
                ui.horizontal_centered(|ui| {
                    ui.label(RichText::new("Replace").size(10.0).color(theme::TEXT_DIM));
                    let resp = ui.add(
                        TextEdit::singleline(&mut self.replace_text)
                            .hint_text("Replace with…")
                            .desired_width(180.0)
                            .font(FontId::proportional(11.5))
                            .margin(Margin::symmetric(5, 3)),
                    );
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        replace_one = true;
                    }
                    if ui.button(RichText::new("Replace").size(10.5)).clicked() {
                        replace_one = true;
                    }
                    if ui.button(RichText::new("All").size(10.5)).clicked() {
                        replace_all = true;
                    }
                });
            });

        if next {
            self.find_next();
            ui.ctx().request_repaint();
        }
        if prev {
            self.find_index = self.find_index.saturating_sub(2);
            self.find_next();
            ui.ctx().request_repaint();
        }
        if replace_one {
            self.replace_one();
            ui.ctx().request_repaint();
        }
        if replace_all {
            self.replace_all();
            ui.ctx().request_repaint();
        }
        if close {
            self.find_open = false;
        }
    }

    /// A one-line "Go to line" strip above the code editor (Ctrl+G).
    fn goto_bar(&mut self, ui: &mut Ui) {
        let mut go = false;
        let mut close = false;
        let lines = self
            .tabs
            .get(self.active)
            .map(|t| t.text.lines().count().max(1))
            .unwrap_or(1);
        egui::Frame::NONE
            .fill(theme::PANEL)
            .inner_margin(Margin::symmetric(8, 4))
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(
                        RichText::new("Go to line")
                            .size(10.0)
                            .color(theme::TEXT_DIM),
                    );
                    let resp = ui.add(
                        TextEdit::singleline(&mut self.goto_text)
                            .hint_text("line number")
                            .desired_width(80.0)
                            .font(FontId::monospace(11.5))
                            .margin(Margin::symmetric(5, 3)),
                    );
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        go = true;
                    }
                    if ui.button(RichText::new("Go").size(10.5)).clicked() {
                        go = true;
                    }
                    ui.label(
                        RichText::new(format!("1–{lines}"))
                            .size(9.5)
                            .color(theme::TEXT_FAINT),
                    );
                    ui.label(
                        RichText::new("Enter jumps and highlights that line.")
                            .size(9.5)
                            .color(theme::TEXT_FAINT),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(egui::Button::new(RichText::new("x").size(11.0)).frame(false))
                            .clicked()
                        {
                            close = true;
                        }
                    });
                });
            });
        if go {
            let target = self.goto_text.trim().parse::<usize>().unwrap_or(0);
            if target == 0 {
                self.toast(format!("Type a line number between 1 and {lines}"));
            } else {
                let target = target.clamp(1, lines);
                let text = self
                    .tabs
                    .get(self.active)
                    .map(|t| t.text.clone())
                    .unwrap_or_default();
                let start = text
                    .lines()
                    .take(target - 1)
                    .map(|l| l.len() + 1)
                    .sum::<usize>()
                    .min(text.len());
                let end = text[start..]
                    .find('\n')
                    .map(|i| start + i)
                    .unwrap_or(text.len());
                self.scroll_line = Some(target);
                self.reveal = Some((start, end));
                self.toast(format!("Line {target} of {lines}"));
                ui.ctx().request_repaint();
            }
        }
        if close {
            self.goto_open = false;
        }
    }

    // ------------------------------------------------------------- live view

    pub fn preview_pane(&mut self, ui: &mut Ui) {
        let width = ui.available_width();

        // ------------------------------------------------------------- header
        let (head, _) = ui.allocate_exact_size(Vec2::new(width, 27.0), Sense::hover());
        let p = ui.painter();
        theme::vgrad(
            p,
            head,
            Color32::from_rgb(0x34, 0x37, 0x3c),
            Color32::from_rgb(0x28, 0x2a, 0x2f),
        );
        p.line_segment(
            [head.left_top(), head.right_top()],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 14)),
        );
        p.line_segment(
            [head.left_bottom(), head.right_bottom()],
            Stroke::new(1.0, theme::BORDER),
        );
        p.circle_filled(
            Pos2::new(head.left() + 12.0, head.center().y),
            3.2,
            if self.live_mode {
                Color32::from_rgb(0x8a, 0xb4, 0xd8)
            } else {
                Color32::from_rgb(0x63, 0xc2, 0x55)
            },
        );
        p.text(
            Pos2::new(head.left() + 20.0, head.center().y),
            Align2::LEFT_CENTER,
            if self.live_mode {
                "LIVE VIEW"
            } else {
                "LIVE VIEW · INSPECT"
            },
            FontId::proportional(9.0),
            Color32::from_rgb(0x9d, 0xcf, 0x94),
        );
        // Inspect toggle: switches between plain Live view and Inspect mode.
        let inspect = Rect::from_min_size(
            Pos2::new(head.left() + 104.0, head.center().y - 9.0),
            Vec2::new(56.0, 18.0),
        );
        let inspect_resp = ui.interact(inspect, Id::new("dw_inspect_toggle"), Sense::click());
        let inspect_on = !self.live_mode;
        if inspect_on {
            theme::raised(
                p,
                inspect,
                3,
                Color32::from_rgb(0x3f, 0x7d, 0xb4),
                Color32::from_rgb(0x24, 0x4c, 0x6e),
                80,
            );
        } else {
            theme::sunken(p, inspect, 3, Color32::from_rgb(0x26, 0x28, 0x2c));
        }
        if inspect_resp.hovered() {
            p.rect_stroke(
                inspect,
                3,
                Stroke::new(1.0, Color32::from_rgb(0x5a, 0x60, 0x69)),
                StrokeKind::Inside,
            );
        }
        p.text(
            inspect.center(),
            Align2::CENTER_CENTER,
            "Inspect",
            FontId::proportional(9.0),
            if inspect_on {
                Color32::WHITE
            } else {
                theme::TEXT_DIM
            },
        );
        if inspect_resp.clicked() {
            self.live_mode = !self.live_mode;
        }
        inspect_resp.on_hover_text("Inspect element (Alt+F12)");

        let mut x = head.right() - 8.0;
        let right_text = format!("{:.0}%", self.preview_scale * 100.0);
        let scale_w = 44.0;
        p.text(
            Pos2::new(x - scale_w / 2.0, head.center().y),
            Align2::CENTER_CENTER,
            &right_text,
            FontId::proportional(9.5),
            theme::TEXT_FAINT,
        );
        x -= scale_w + 6.0;
        // Preview-in-browser button (drawn icon: a box with a diagonal arrow).
        let browser =
            Rect::from_center_size(Pos2::new(x - 10.0, head.center().y), Vec2::new(20.0, 18.0));
        let browser_resp = ui.interact(browser, Id::new("dw_browser_button"), Sense::click());
        if browser_resp.hovered() {
            p.rect_filled(browser, 2, theme::HOVER_ROW);
        }
        let bp = browser.center();
        p.line_segment(
            [
                Pos2::new(bp.x - 4.0, bp.y + 3.0),
                Pos2::new(bp.x + 3.0, bp.y - 4.0),
            ],
            Stroke::new(
                1.3,
                if browser_resp.hovered() {
                    theme::TEXT
                } else {
                    theme::TEXT_DIM
                },
            ),
        );
        p.line_segment(
            [
                Pos2::new(bp.x + 0.4, bp.y - 4.6),
                Pos2::new(bp.x + 3.5, bp.y - 4.6),
            ],
            Stroke::new(
                1.3,
                if browser_resp.hovered() {
                    theme::TEXT
                } else {
                    theme::TEXT_DIM
                },
            ),
        );
        p.line_segment(
            [
                Pos2::new(bp.x + 4.0, bp.y - 0.5),
                Pos2::new(bp.x + 4.0, bp.y + 4.0),
            ],
            Stroke::new(
                1.3,
                if browser_resp.hovered() {
                    theme::TEXT
                } else {
                    theme::TEXT_DIM
                },
            ),
        );
        p.line_segment(
            [
                Pos2::new(bp.x + 4.0, bp.y + 4.0),
                Pos2::new(bp.x, bp.y + 4.0),
            ],
            Stroke::new(
                1.3,
                if browser_resp.hovered() {
                    theme::TEXT
                } else {
                    theme::TEXT_DIM
                },
            ),
        );
        if browser_resp.clicked() {
            self.open_browser();
        }
        browser_resp.on_hover_text("Preview in Browser (F12)");
        x -= 26.0;
        let refresh =
            Rect::from_center_size(Pos2::new(x - 24.0, head.center().y), Vec2::new(48.0, 18.0));
        x -= 52.0;
        let device_w = 118.0;
        let device = Rect::from_min_size(
            Pos2::new(x - device_w, head.top() + 3.0),
            Vec2::new(device_w, 21.0),
        );
        let resp = ui.interact(refresh, Id::new("dw_preview_refresh"), Sense::click());
        if resp.hovered() {
            p.rect_filled(refresh, 2, theme::HOVER_ROW);
        }
        p.text(
            refresh.center(),
            Align2::CENTER_CENTER,
            "Refresh",
            FontId::proportional(9.5),
            if resp.hovered() {
                theme::TEXT
            } else {
                theme::TEXT_DIM
            },
        );
        if resp.clicked() {
            self.reload();
        }
        resp.on_hover_text("Re-parse the document and redraw the live view");

        // Device preset buttons: Desktop / Tablet / Phone.
        let mut device_x = device.left();
        for (i, label) in ["Desktop", "Tablet", "Phone"].iter().enumerate() {
            let r = Rect::from_min_size(Pos2::new(device_x, device.top()), Vec2::new(37.0, 21.0));
            device_x += 39.0;
            let active = self.device == i as u8;
            let resp = ui.interact(r, Id::new(("dw_device", i)), Sense::click());
            if active {
                theme::raised(
                    p,
                    r,
                    3,
                    Color32::from_rgb(0x3f, 0x7d, 0xb4),
                    Color32::from_rgb(0x24, 0x4c, 0x6e),
                    80,
                );
            } else if resp.hovered() {
                p.rect_filled(r, 3, Color32::from_rgb(0x43, 0x47, 0x4e));
            }
            p.text(
                r.center(),
                Align2::CENTER_CENTER,
                *label,
                FontId::proportional(9.0),
                if active {
                    Color32::WHITE
                } else {
                    theme::TEXT_DIM
                },
            );
            if resp.clicked() {
                self.set_device(i as u8);
            }
        }

        // A server-side page keeps its HTML half, but its PHP/ASP blocks are
        // placeholders: includes, echoes and redirects cannot run without a
        // testing server. Say so above the canvas, as the original does.
        if let Some(server_doc) = self.preview_server_path() {
            if !self.php_notice_hidden.contains(&server_doc) {
                let bar_h = 30.0;
                let (bar, _) = ui.allocate_exact_size(Vec2::new(width, bar_h), Sense::hover());
                let bp = ui.painter();
                bp.rect_filled(bar, 0, Color32::from_rgb(0x26, 0x2a, 0x2f));
                bp.line_segment(
                    [bar.left_bottom(), bar.right_bottom()],
                    Stroke::new(1.0, theme::BORDER),
                );
                let icon = Pos2::new(bar.left() + 16.0, bar.center().y);
                bp.circle_filled(icon, 7.0, Color32::from_rgb(0x4f, 0x86, 0xc4));
                bp.text(
                    icon,
                    Align2::CENTER_CENTER,
                    "i",
                    FontId::proportional(9.5),
                    Color32::WHITE,
                );
                let msg_font = FontId::proportional(11.0);
                let measure = |s: &str| {
                    ui.fonts_mut(|f| {
                        f.layout_no_wrap(s.to_string(), msg_font.clone(), theme::TEXT)
                            .size()
                            .x
                    })
                };
                let full_w = measure(FULL_NOTICE);
                let short_w = measure(SHORT_NOTICE);
                let room = (bar.width() - 30.0 - 46.0 - 42.0).max(60.0);
                let (msg, msg_w) = if full_w <= room {
                    (FULL_NOTICE, full_w)
                } else if short_w <= room {
                    (SHORT_NOTICE, short_w)
                } else {
                    ("", 0.0)
                };
                if !msg.is_empty() {
                    bp.text(
                        Pos2::new(bar.left() + 30.0, bar.center().y),
                        Align2::LEFT_CENTER,
                        msg,
                        msg_font,
                        theme::TEXT,
                    );
                }
                let setup = Rect::from_min_size(
                    Pos2::new(bar.left() + 34.0 + msg_w, bar.center().y - 9.0),
                    Vec2::new(46.0, 18.0),
                );
                let setup_resp = ui
                    .interact(setup, Id::new("dw_php_setup"), Sense::click())
                    .on_hover_text("Open the testing-server settings");
                let setup_col = if setup_resp.hovered() {
                    Color32::from_rgb(0x8c, 0xbc, 0xf0)
                } else {
                    Color32::from_rgb(0x6f, 0xa8, 0xe8)
                };
                bp.text(
                    Pos2::new(setup.left() + 2.0, setup.center().y),
                    Align2::LEFT_CENTER,
                    "Setup",
                    FontId::proportional(10.5),
                    setup_col,
                );
                let sw = ui.fonts_mut(|f| {
                    f.layout_no_wrap("Setup".to_string(), FontId::proportional(10.5), setup_col)
                        .size()
                        .x
                });
                bp.line_segment(
                    [
                        Pos2::new(setup.left() + 2.0, setup.center().y + 6.0),
                        Pos2::new(setup.left() + 2.0 + sw, setup.center().y + 6.0),
                    ],
                    Stroke::new(1.0, setup_col),
                );
                let close = Rect::from_center_size(
                    Pos2::new(bar.right() - 18.0, bar.center().y),
                    Vec2::splat(20.0),
                );
                let close_resp = ui
                    .interact(close, Id::new("dw_php_notice_close"), Sense::click())
                    .on_hover_text("Hide this notice");
                if close_resp.hovered() {
                    bp.rect_filled(close, 2, theme::HOVER_ROW);
                }
                let cc = close.center();
                let cross = if close_resp.hovered() {
                    theme::TEXT
                } else {
                    theme::TEXT_DIM
                };
                bp.line_segment(
                    [
                        Pos2::new(cc.x - 4.0, cc.y - 4.0),
                        Pos2::new(cc.x + 4.0, cc.y + 4.0),
                    ],
                    Stroke::new(1.1, cross),
                );
                bp.line_segment(
                    [
                        Pos2::new(cc.x + 4.0, cc.y - 4.0),
                        Pos2::new(cc.x - 4.0, cc.y + 4.0),
                    ],
                    Stroke::new(1.1, cross),
                );
                if setup_resp.clicked() {
                    self.d.pref_cat = 20;
                    self.dialog = crate::Dialog::Preferences;
                }
                if close_resp.clicked() {
                    self.php_notice_hidden.insert(server_doc);
                }
            }
        }

        // ------------------------------------------------------ ruler strips
        let footer_h = 26.0;
        let mut corner: Option<Rect> = None;
        let mut top_strip: Option<(Rect, egui::Response)> = None;
        let mut left_strip: Option<(Rect, egui::Response)> = None;
        let canvas_area = if self.rulers {
            let content_h = (ui.available_height() - footer_h).max(120.0);
            // Row 1: corner + top ruler (horizontal container so the strips sit inline).
            let mut corner_r = None;
            let mut top_r = None;
            ui.horizontal(|ui| {
                let (corner_rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                let (top_rect, top_resp) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width(), 18.0),
                    Sense::click_and_drag(),
                );
                corner_r = Some(corner_rect);
                top_r = Some((top_rect, top_resp));
            });
            // Row 2: left ruler + canvas.
            let row2_h = (content_h - 18.0).max(80.0);
            let mut left_r = None;
            let mut canvas_r = None;
            ui.horizontal(|ui| {
                let (left_rect, left_resp) =
                    ui.allocate_exact_size(Vec2::new(18.0, row2_h), Sense::click_and_drag());
                let (canvas_rect, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), row2_h), Sense::hover());
                left_r = Some((left_rect, left_resp));
                canvas_r = Some(canvas_rect);
            });
            corner = corner_r;
            top_strip = top_r;
            left_strip = left_r;
            canvas_r.unwrap_or_else(|| ui.available_rect_before_wrap())
        } else {
            let mut area = ui.available_rect_before_wrap();
            area.set_bottom(area.bottom() - footer_h);
            area
        };

        let area = canvas_area;
        let html = self.preview_render_html();
        let css = self.composite_css();
        let doc_path = self
            .preview_index()
            .and_then(|i| self.tabs.get(i))
            .map(|t| t.path.clone());
        let selected = self.selected;
        let editing = self.inline_edit.is_some();
        let mut textures = std::mem::take(&mut self.textures);
        let mut drag = self.drag.take();
        let mut resize = self.resize.take();
        let live_mode = self.live_mode;
        let visual_aids = self.visual_aids;
        let layout_grid = self.layout_grid;
        let user_zoom = self.zoom;
        let viewport_w = self.device_viewport();
        let guides = if self.rulers {
            self.guides.clone()
        } else {
            Vec::new()
        };
        let snap_guides = self.snap_to_guides;
        let guides_visible = self.rulers;
        let result = preview::show(
            ui,
            area,
            &html,
            &css,
            selected,
            &mut drag,
            &mut resize,
            editing,
            &self.root,
            doc_path.as_deref(),
            &mut textures,
            preview::PreviewOpts {
                guides: &guides,
                user_zoom,
                viewport_w,
                visual_aids,
                layout_grid,
                interactive: true,
                live_mode,
                snap_guides,
                snap_grid: self.snap_grid,
                guides_visible,
                linked_generation: self.css_generation,
            },
        );
        self.textures = textures;
        self.drag = drag;
        self.resize = resize;

        self.preview_scale = result.scale;
        self.preview_page = result.page;
        self.hovered = result.hovered;
        self.preview_boxes = result.boxes.clone();
        self.live_dom = result.dom_tree.clone();

        if let Some(idx) = result.guide_press {
            if let Some((g, _)) = self.guides.get(idx) {
                self.guide_drag = Some((idx, *g));
            }
        }

        if let Some(id) = result.clicked {
            self.select_node(id, true);
            ui.ctx().request_repaint();
        }

        if let Some(node) = result.secondary_clicked {
            if let Some(p) = ui.ctx().pointer_interact_pos() {
                self.context_node = Some(node);
                self.context_pos = Some(p);
            }
        }

        if let Some(commit) = result.resize_commit {
            let target = commit.node;
            let html = self.html_text();
            let mut html =
                dw_engine::api_style_set(&html, target, "width", &format!("{:.0}px", commit.width));
            html = dw_engine::api_style_set(
                &html,
                target,
                "height",
                &format!("{:.0}px", commit.height),
            );
            if let Some(left) = commit.left {
                html = dw_engine::api_style_set(&html, target, "left", &format!("{left:.0}px"));
            }
            if let Some(top) = commit.top {
                html = dw_engine::api_style_set(&html, target, "top", &format!("{top:.0}px"));
            }
            self.set_html(html);
            self.load_position_buffers(target);
            self.toast(format!(
                "Resized to {:.0} × {:.0}",
                commit.width, commit.height
            ));
        }

        if let Some(node) = result.drag_started {
            self.select_node(node, true);
            let (position, left, top) = self.element_position(node);
            let absolute = position == "absolute" || position == "fixed";
            let (base_left, base_top) = if absolute {
                let page = self
                    .preview_boxes
                    .iter()
                    .find(|b| b.node == node)
                    .map(|b| b.page_rect)
                    .unwrap_or(egui::Rect::NOTHING);
                let parent = self.dom.get(node).map(|n| n.parent).unwrap_or(-1);
                let origin = if parent >= 0 {
                    self.preview_boxes
                        .iter()
                        .find(|b| b.node == parent as usize)
                        .map(|b| b.page_rect.min)
                        .unwrap_or(Pos2::ZERO)
                } else {
                    Pos2::ZERO
                };
                (
                    left.unwrap_or(page.left() - origin.x),
                    top.unwrap_or(page.top() - origin.y),
                )
            } else {
                (left.unwrap_or(0.0), top.unwrap_or(0.0))
            };
            if let Some(d) = self.drag.as_mut() {
                d.position = position;
                d.base_left = base_left;
                d.base_top = base_top;
            }
        }

        if let Some((node, dx, dy)) = result.drag_commit {
            if let Some(d) = self.drag.take() {
                let mode = match d.position.as_str() {
                    "absolute" => 1,
                    "fixed" => 2,
                    _ => 0,
                };
                let html = dw_engine::api_move(
                    &self.html_text(),
                    node,
                    dx,
                    dy,
                    mode,
                    d.base_left,
                    d.base_top,
                );
                self.set_html(html);
                self.load_position_buffers(node);
                self.toast(format!("Moved {dx:.0}px × {dy:.0}px"));
            }
        } else if result.drag_released {
            self.drag = None;
        }

        if let Some(node) = result.double_clicked {
            let is_image = self
                .dom
                .get(node)
                .map(|n| n.tag.eq_ignore_ascii_case("img"))
                .unwrap_or(false);
            if is_image {
                self.select_node(node, false);
                self.replace_selected_image();
            } else if let Some(b) = result.boxes.iter().rev().find(|b| b.node == node) {
                self.begin_inline_edit(node, b.rect);
            }
        }

        // ------------------------------------------------------ rulers & guides
        if self.rulers {
            let origin = result.origin;
            let scale = result.scale;
            let pointer = ui.ctx().pointer_interact_pos();
            let top_strip_rect = top_strip.as_ref().map(|(r, _)| *r);
            let left_strip_rect = left_strip.as_ref().map(|(r, _)| *r);
            let over_strip = pointer
                .map(|p| {
                    top_strip_rect.map(|r| r.contains(p)).unwrap_or(false)
                        || left_strip_rect.map(|r| r.contains(p)).unwrap_or(false)
                })
                .unwrap_or(false);
            let release = ui.ctx().input(|i| i.pointer.any_released());
            let esc = ui.ctx().input(|i| i.key_pressed(egui::Key::Escape));

            // A guide being moved with the pointer: track the page position live,
            // drop it back on a ruler to delete it.
            if let Some((idx, original)) = self.guide_drag {
                if esc {
                    if let Some(g) = self.guides.get_mut(idx) {
                        g.0 = original;
                    }
                    self.guide_drag = None;
                } else if let Some(p) = pointer {
                    if let Some(g) = self.guides.get_mut(idx) {
                        g.0 = (if g.1 {
                            (p.x - origin.x) / scale
                        } else {
                            (p.y - origin.y) / scale
                        })
                        .max(0.0);
                    }
                    if release {
                        if over_strip {
                            self.guides.remove(idx);
                            self.toast("Guide removed");
                        }
                        self.guide_drag = None;
                    }
                } else if release {
                    self.guide_drag = None;
                }
            }

            // A guide being pulled out of a ruler: paint the provisional line and
            // commit on release over the page; releasing over a ruler cancels.
            if let Some(vertical) = self.guide_draft {
                if esc {
                    self.guide_draft = None;
                } else if let Some(p) = pointer {
                    let page = (if vertical {
                        (p.x - origin.x) / scale
                    } else {
                        (p.y - origin.y) / scale
                    })
                    .max(0.0)
                    .round();
                    if !over_strip && area.contains(p) {
                        let p_line = ui.painter();
                        let color = Color32::from_rgb(0xe0, 0x40, 0xa0);
                        if vertical {
                            let x = origin.x + page * scale;
                            p_line.line_segment(
                                [Pos2::new(x, area.top()), Pos2::new(x, area.bottom())],
                                Stroke::new(1.0, color),
                            );
                        } else {
                            let y = origin.y + page * scale;
                            p_line.line_segment(
                                [Pos2::new(area.left(), y), Pos2::new(area.right(), y)],
                                Stroke::new(1.0, color),
                            );
                        }
                    }
                    if release {
                        if !over_strip && area.contains(p) {
                            self.guides.push((page, vertical));
                            self.toast(if vertical {
                                "Vertical guide added"
                            } else {
                                "Horizontal guide added"
                            });
                        }
                        self.guide_draft = None;
                    }
                } else if release {
                    self.guide_draft = None;
                }
            }

            let p = ui.painter();
            // Guide lines across the canvas.
            for (i, (g, vertical)) in self.guides.iter().enumerate() {
                let guide_color = if self.guide_drag.map(|(idx, _)| idx) == Some(i) && over_strip {
                    Color32::from_rgb(0xff, 0x5a, 0x4e)
                } else {
                    Color32::from_rgb(0x3f, 0xd2, 0xd2)
                };
                if *vertical {
                    let x = origin.x + g * scale;
                    if x >= area.left() && x <= area.right() {
                        p.line_segment(
                            [Pos2::new(x, area.top()), Pos2::new(x, area.bottom())],
                            Stroke::new(1.0, guide_color),
                        );
                    }
                } else {
                    let y = origin.y + g * scale;
                    if y >= area.top() && y <= area.bottom() {
                        p.line_segment(
                            [Pos2::new(area.left(), y), Pos2::new(area.right(), y)],
                            Stroke::new(1.0, guide_color),
                        );
                    }
                }
            }
            // Strips.
            let step = ruler_step(scale);
            let tick_color = theme::TEXT_FAINT;
            if let Some(c) = corner {
                p.rect_filled(c, 0, theme::PANEL);
                p.line_segment(
                    [c.right_top(), c.right_bottom()],
                    Stroke::new(1.0, theme::BORDER),
                );
                p.line_segment(
                    [c.left_bottom(), c.right_bottom()],
                    Stroke::new(1.0, theme::BORDER),
                );
            }
            if let Some((strip, _)) = &top_strip {
                theme::vgrad(
                    p,
                    *strip,
                    Color32::from_rgb(0x2f, 0x32, 0x37),
                    Color32::from_rgb(0x24, 0x26, 0x2b),
                );
                p.line_segment(
                    [strip.left_bottom(), strip.right_bottom()],
                    Stroke::new(1.0, theme::BORDER),
                );
                let mut page = ((0.0 - origin.x) / scale / step).floor().max(0.0) * step;
                let mut guard = 0;
                while origin.x + page * scale < strip.right() && guard < 400 {
                    let x = origin.x + page * scale;
                    let major = true;
                    let h = if major { 7.0 } else { 4.0 };
                    p.line_segment(
                        [
                            Pos2::new(x, strip.bottom() - h),
                            Pos2::new(x, strip.bottom()),
                        ],
                        Stroke::new(1.0, tick_color),
                    );
                    p.text(
                        Pos2::new(x + 1.0, strip.top() + 3.0),
                        Align2::LEFT_TOP,
                        format!("{page:.0}"),
                        FontId::proportional(7.0),
                        tick_color,
                    );
                    page += step;
                    guard += 1;
                }
            }
            if let Some((strip, _)) = &left_strip {
                theme::vgrad(
                    p,
                    *strip,
                    Color32::from_rgb(0x2f, 0x32, 0x37),
                    Color32::from_rgb(0x24, 0x26, 0x2b),
                );
                p.line_segment(
                    [strip.right_top(), strip.right_bottom()],
                    Stroke::new(1.0, theme::BORDER),
                );
                let mut page = ((0.0 - origin.y) / scale / step).floor().max(0.0) * step;
                let mut guard = 0;
                while origin.y + page * scale < strip.bottom() && guard < 400 {
                    let y = origin.y + page * scale;
                    p.line_segment(
                        [
                            Pos2::new(strip.right() - 7.0, y),
                            Pos2::new(strip.right(), y),
                        ],
                        Stroke::new(1.0, tick_color),
                    );
                    p.text(
                        Pos2::new(strip.left() + 2.0, y + 1.0),
                        Align2::LEFT_TOP,
                        format!("{page:.0}"),
                        FontId::proportional(7.0),
                        tick_color,
                    );
                    page += step;
                    guard += 1;
                }
            }
            // Clicks toggle guides on the strips; drags pull a new guide out.
            if let Some((_, resp)) = top_strip {
                if resp.drag_started() {
                    self.guide_draft = Some(true);
                }
                if let Some(p) = resp.interact_pointer_pos().filter(|_| resp.clicked()) {
                    let page = ((p.x - origin.x) / scale).max(0.0).round();
                    if let Some(i) = self
                        .guides
                        .iter()
                        .position(|(g, v)| *v && (*g - page).abs() * scale < 4.0)
                    {
                        self.guides.remove(i);
                    } else {
                        self.guides.push((page, true));
                    }
                }
                resp.on_hover_text(
                    "Drag onto the page to add a vertical guide (click toggles one)",
                );
            }
            if let Some((_, resp)) = left_strip {
                if resp.drag_started() {
                    self.guide_draft = Some(false);
                }
                if let Some(p) = resp.interact_pointer_pos().filter(|_| resp.clicked()) {
                    let page = ((p.y - origin.y) / scale).max(0.0).round();
                    if let Some(i) = self
                        .guides
                        .iter()
                        .position(|(g, v)| !*v && (*g - page).abs() * scale < 4.0)
                    {
                        self.guides.remove(i);
                    } else {
                        self.guides.push((page, false));
                    }
                }
                resp.on_hover_text(
                    "Drag onto the page to add a horizontal guide (click toggles one)",
                );
            }
        }

        // Arrow keys nudge the selection while the pointer is over the canvas.
        if self.inline_edit.is_none()
            && self.drag.is_none()
            && ui.rect_contains_pointer(area)
            && ui.ctx().memory(|m| m.focused().is_none())
        {
            let step = if ui.input(|i| i.modifiers.shift) {
                10.0
            } else {
                1.0
            };
            let (mut dx, mut dy) = (0.0, 0.0);
            ui.input(|i| {
                if i.key_pressed(egui::Key::ArrowLeft) {
                    dx -= step;
                }
                if i.key_pressed(egui::Key::ArrowRight) {
                    dx += step;
                }
                if i.key_pressed(egui::Key::ArrowUp) {
                    dy -= step;
                }
                if i.key_pressed(egui::Key::ArrowDown) {
                    dy += step;
                }
            });
            if dx != 0.0 || dy != 0.0 {
                self.move_selected_by(dx, dy);
            }
        }

        self.inline_editor(ui);

        // ------------------------------------------------------------- footer
        let (foot, _) = ui.allocate_exact_size(Vec2::new(width, footer_h), Sense::hover());
        let p = ui.painter();
        theme::vgrad(
            p,
            foot,
            Color32::from_rgb(0x30, 0x33, 0x38),
            Color32::from_rgb(0x26, 0x28, 0x2c),
        );
        p.line_segment(
            [foot.left_top(), foot.right_top()],
            Stroke::new(1.0, theme::BORDER),
        );
        p.line_segment(
            [
                Pos2::new(foot.left(), foot.top() + 1.0),
                Pos2::new(foot.right(), foot.top() + 1.0),
            ],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 12)),
        );
        // Two fixed zones: zoom/guides on the left, file readouts on the
        // right. Reserving the right-hand width up front keeps the clusters
        // from drawing over each other, and narrow panes drop the optional
        // guide buttons and readouts instead of wrapping.
        let right_w = if width >= 640.0 {
            188.0
        } else if width >= 470.0 {
            118.0
        } else {
            0.0
        };
        let left_rect = egui::Rect::from_min_max(
            foot.min,
            egui::Pos2::new(foot.right() - right_w, foot.bottom()),
        );
        let mut foot_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(left_rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        foot_ui.set_clip_rect(left_rect);
        foot_ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            ui.spacing_mut().button_padding = Vec2::new(5.0, 1.0);
            if ui.add(egui::Button::new(RichText::new("A-").size(10.0)).frame(false)).clicked() {
                self.set_zoom(self.zoom - 0.25);
            }
            ui.label(
                RichText::new(format!("{:.0}%", self.zoom * 100.0))
                    .size(9.0)
                    .color(theme::TEXT_DIM),
            );
            if ui.add(egui::Button::new(RichText::new("A+").size(10.0)).frame(false)).clicked() {
                self.set_zoom(self.zoom + 0.25);
            }
            ui.add_space(2.0);
            if ui.add(egui::Button::new(RichText::new("Fit").size(9.0)).frame(false)).clicked() {
                self.set_zoom(1.0);
            }
            ui.separator();
            if ui.add(egui::Button::new(RichText::new("Rulers").size(9.0)).frame(self.rulers)).clicked() {
                self.rulers = !self.rulers;
                self.persist_chrome();
            }
            if ui.add(egui::Button::new(RichText::new("Aids").size(9.0)).frame(self.visual_aids))
                .on_hover_text("Dashed outlines around every element")
                .clicked()
            {
                self.visual_aids = !self.visual_aids;
            }
            if ui.add(egui::Button::new(RichText::new("Grid").size(9.0)).frame(self.layout_grid))
                .on_hover_text("8px layout grid")
                .clicked()
            {
                self.layout_grid = !self.layout_grid;
            }
            if ui.add(egui::Button::new(RichText::new("Snap").size(9.0)).frame(self.snap_to_guides))
                .on_hover_text("Snap dragged elements to guides and other elements (hold Shift to disable snapping, Alt to snap to images only)")
                .clicked()
            {
                self.snap_to_guides = !self.snap_to_guides;
            }
            if ui.add(egui::Button::new(RichText::new("10px").size(9.0)).frame(self.snap_grid))
                .on_hover_text("Round canvas moves and resizes to a 10px grid (hold Alt to resize freely)")
                .clicked()
            {
                self.snap_grid = !self.snap_grid;
                self.toast(if self.snap_grid { "10px grid snapping on" } else { "10px grid snapping off" });
            }
            if width >= 560.0
                && ui.add(egui::Button::new(RichText::new("Clear guides").size(9.0)).frame(false)).clicked()
            {
                self.guides.clear();
                self.toast("Guides cleared");
            }
        });
        if right_w > 0.0 {
            let right_rect = egui::Rect::from_min_max(
                egui::Pos2::new(foot.right() - right_w, foot.top()),
                foot.max,
            );
            let mut right_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(right_rect)
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
            );
            right_ui.set_clip_rect(right_rect);
            right_ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                ui.spacing_mut().button_padding = Vec2::new(4.0, 1.0);
                if width >= 640.0 {
                    ui.label(
                        RichText::new(format!(
                            "{:.0} × {:.0}",
                            self.preview_page.0, self.preview_page.1
                        ))
                        .size(8.5)
                        .color(theme::TEXT_FAINT)
                        .monospace(),
                    );
                    let weight_kb =
                        self.tabs.iter().map(|t| t.text.len()).sum::<usize>() as f32 / 1024.0;
                    ui.label(
                        RichText::new(format!("{weight_kb:.1} KB"))
                            .size(8.5)
                            .color(theme::TEXT_FAINT),
                    );
                    ui.label(RichText::new("UTF-8").size(8.5).color(theme::TEXT_FAINT));
                }
                if self.php_page_path().is_some() {
                    let notes = self.php_preview_notices();
                    let (label, color) = if notes.is_empty() {
                        (
                            "PHP preview".to_string(),
                            Color32::from_rgb(0x7f, 0xc0, 0x86),
                        )
                    } else {
                        (
                            format!(
                                "PHP preview · {} note{}",
                                notes.len(),
                                if notes.len() == 1 { "" } else { "s" }
                            ),
                            Color32::from_rgb(0xd8, 0xb0, 0x6a),
                        )
                    };
                    let resp = ui.label(RichText::new(label).size(9.0).color(color));
                    if !notes.is_empty() {
                        resp.on_hover_text(notes.join("\n"));
                    }
                }
                if ui
                    .add(egui::Button::new(RichText::new("Lint").size(9.0)).frame(false))
                    .on_hover_text("Check the markup")
                    .clicked()
                {
                    self.run_lint();
                }
                if ui
                    .add(egui::Button::new(RichText::new("Full").size(9.0)).frame(false))
                    .on_hover_text("Toggle fullscreen design view (F11)")
                    .clicked()
                {
                    self.fullscreen_design = !self.fullscreen_design;
                    if self.fullscreen_design {
                        self.mode = crate::Mode::Design;
                    }
                }
            });
        }
    }

    /// A small editor floating exactly over the element being retyped.
    fn inline_editor(&mut self, ui: &mut Ui) {
        let Some(mut edit) = self.inline_edit.take() else {
            return;
        };
        let first = edit.focus;
        let mut commit = false;
        let mut cancel = false;
        let mut bounds = edit.rect;
        let ctx = ui.ctx().clone();
        let width = edit.rect.width().max(170.0);
        egui::Area::new(Id::new("dw_inline_edit"))
            .fixed_pos(edit.rect.min)
            .order(egui::Order::Foreground)
            .show(&ctx, |ui| {
                egui::Frame::NONE
                    .fill(Color32::WHITE)
                    .stroke(Stroke::new(1.5, theme::ACCENT))
                    .inner_margin(Margin::same(4))
                    .show(ui, |ui| {
                        ui.set_max_width(width);
                        let resp = ui.add(
                            TextEdit::multiline(&mut edit.text)
                                .desired_width(width)
                                .desired_rows(1)
                                .font(FontId::proportional(edit.font))
                                .margin(Margin::same(3)),
                        );
                        bounds = ui.min_rect().expand(6.0);
                        if first {
                            resp.request_focus();
                            edit.focus = false;
                        }
                        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                            cancel = true;
                        }
                        // Enter finishes the edit; Shift+Enter keeps a line
                        // break, the way a paragraph and a soft break behave.
                        if ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift) {
                            commit = true;
                            while edit.text.ends_with('\n') {
                                edit.text.pop();
                            }
                        }
                        if resp.lost_focus() && !first && !cancel && !commit {
                            commit = true;
                        }
                    });
            });
        if !commit && !cancel {
            let clicked_outside = ui.ctx().pointer_interact_pos().map(|p| !bounds.contains(p));
            if clicked_outside == Some(true) && ui.input(|i| i.pointer.any_click()) {
                commit = true;
            }
        }
        if cancel {
            self.inline_edit = None;
        } else if commit {
            self.inline_edit = Some(edit);
            self.commit_inline_edit();
        } else {
            self.inline_edit = Some(edit);
        }
    }

    // ------------------------------------------------------------- inspector

    pub fn right_panel(&mut self, ui: &mut Ui) {
        let width = ui.available_width();
        let height = ui.available_height();
        let full = ui.max_rect();
        theme::vgrad(
            ui.painter(),
            full,
            Color32::from_rgb(0x2a, 0x2c, 0x31),
            Color32::from_rgb(0x24, 0x26, 0x2a),
        );
        ui.painter().line_segment(
            [full.left_top(), full.left_bottom()],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 16)),
        );
        ui.painter().line_segment(
            [
                Pos2::new(full.left() + 1.0, full.top()),
                Pos2::new(full.left() + 1.0, full.bottom()),
            ],
            Stroke::new(1.0, Color32::from_black_alpha(80)),
        );

        let top_h = if self.show_files {
            (height * self.panel_split).clamp(80.0, (height - 50.0).max(80.0))
        } else {
            22.0
        };
        let props_h = if self.show_props {
            if self.selected.is_some() {
                (height * 0.30).clamp(150.0, 300.0)
            } else {
                56.0
            }
        } else {
            22.0
        };
        let bottom_h = if self.show_dom {
            (height - top_h - props_h).max(72.0)
        } else {
            22.0
        };

        ui.allocate_ui_with_layout(
            Vec2::new(width, top_h),
            Layout::top_down(Align::Min),
            |ui| self.top_panel_group(ui),
        );
        // Draggable divider between the top panel group and the inspector below
        // (mirrors the web build's panel splitter).
        if self.show_files {
            let (strip, resp) = ui.allocate_exact_size(Vec2::new(width, 6.0), Sense::drag());
            let p = ui.painter();
            if resp.hovered() || resp.dragged() {
                p.rect_filled(strip, 0, theme::HOVER_ROW);
                p.line_segment(
                    [strip.left_top(), strip.right_top()],
                    Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 20)),
                );
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
            }
            // Three short grip dots in the middle read as a grab handle.
            for k in 0..3 {
                p.circle_filled(
                    Pos2::new(strip.center().x - 8.0 + k as f32 * 8.0, strip.center().y),
                    1.4,
                    if resp.hovered() || resp.dragged() {
                        theme::TEXT
                    } else {
                        Color32::from_rgb(0x55, 0x59, 0x61)
                    },
                );
            }
            p.line_segment(
                [strip.left_bottom(), strip.right_bottom()],
                Stroke::new(1.0, Color32::from_black_alpha(60)),
            );
            if resp.dragged() {
                let dy = ui.input(|i| i.pointer.delta().y);
                self.panel_split = (self.panel_split + dy / height).clamp(0.18, 0.72);
            }
        }
        if self.show_props {
            ui.allocate_ui_with_layout(
                Vec2::new(width, props_h),
                Layout::top_down(Align::Min),
                |ui| self.props_panel(ui),
            );
        }
        ui.allocate_ui_with_layout(
            Vec2::new(width, bottom_h),
            Layout::top_down(Align::Min),
            |ui| self.bottom_panel_group(ui),
        );
    }

    /// Panel id of the tab in its dock group, e.g. "css_designer".
    pub(crate) fn panel_is_floating(&self, id: &str) -> bool {
        self.prefs.floats.iter().any(|f| f.panel == id)
    }

    pub fn float_panel(&mut self, id: &str) {
        if self.panel_is_floating(id) {
            return;
        }
        let n = self.prefs.floats.len() as f32;
        self.prefs.floats.push(crate::FloatEntry {
            panel: id.to_string(),
            x: 90.0 + n * 34.0,
            y: 80.0 + n * 30.0,
            w: 330.0,
            h: 430.0,
        });
        self.persist_chrome();
        self.toast("Panel floats — drag its title bar to move it, dock it from the Window menu");
    }

    pub fn dock_panel(&mut self, id: &str) {
        self.prefs.floats.retain(|f| f.panel != id);
        self.persist_chrome();
    }

    fn tab_bar(
        ui: &mut Ui,
        id: &str,
        ids: &[&str],
        tabs: &[&str],
        hidden: &[bool],
        selected: &mut u8,
        tear_off: &mut Vec<String>,
    ) {
        let rect = ui.max_rect();
        let p = ui.painter().clone();
        theme::vgrad(
            &p,
            rect,
            Color32::from_rgb(0x33, 0x36, 0x3b),
            Color32::from_rgb(0x28, 0x2a, 0x2f),
        );
        p.line_segment(
            [rect.left_top(), rect.right_top()],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 16)),
        );
        p.line_segment(
            [rect.left_bottom(), rect.right_bottom()],
            Stroke::new(1.0, theme::BORDER),
        );
        let visible: Vec<usize> = (0..tabs.len())
            .filter(|i| !hidden.get(*i).copied().unwrap_or(false))
            .collect();
        let seg = rect.width() / visible.len().max(1) as f32;
        for (slot, &i) in visible.iter().enumerate() {
            let r = Rect::from_min_size(
                Pos2::new(rect.left() + slot as f32 * seg, rect.top()),
                Vec2::new(seg, rect.height()),
            );
            let resp = ui.interact(r, Id::new((id, i)), Sense::click_and_drag());
            // Dragging a tab clear of the bar tears the panel off into a
            // floating window (the website's tear-off behaviour).
            if resp.drag_stopped() {
                if let Some(p) = resp.interact_pointer_pos() {
                    if !rect.contains(p) {
                        tear_off.push(ids[i].to_string());
                    }
                }
            }
            let clicked = resp.clicked();
            let resp = resp
                .on_hover_text("Click to show · drag off the bar to tear off as a floating panel");
            if i as u8 == *selected {
                // The selected dock tab stands a little proud: a lighter
                // face with a light upper lip, then the accent underline.
                theme::vgrad(
                    &p,
                    r.shrink2(Vec2::new(1.0, 1.0)),
                    Color32::from_rgb(0x3a, 0x3d, 0x44),
                    Color32::from_rgb(0x2e, 0x31, 0x37),
                );
                p.line_segment(
                    [
                        Pos2::new(r.left() + 2.0, r.top() + 1.0),
                        Pos2::new(r.right() - 2.0, r.top() + 1.0),
                    ],
                    Stroke::new(1.0, Color32::from_rgb(0x66, 0x6d, 0x78)),
                );
                p.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(r.left() + 10.0, r.bottom() - 2.0),
                        Vec2::new(r.width() - 20.0, 2.0),
                    ),
                    0,
                    theme::ACCENT,
                );
            } else if resp.hovered() {
                p.rect_filled(
                    r.shrink2(Vec2::new(1.0, 2.0)),
                    2,
                    Color32::from_rgba_unmultiplied(255, 255, 255, 12),
                );
            }
            let color = if i as u8 == *selected {
                Color32::WHITE
            } else if resp.hovered() {
                theme::TEXT
            } else {
                theme::TEXT_DIM
            };
            p.text(
                r.center(),
                Align2::CENTER_CENTER,
                tabs[i],
                FontId::proportional(10.5),
                color,
            );
            if clicked {
                *selected = i as u8;
            }
        }
    }

    fn top_panel_group(&mut self, ui: &mut Ui) {
        if !self.show_files {
            let head = section_header(ui, "", "", false);
            if head.clicked() {
                self.show_files = true;
            }
            return;
        }
        // Tab strip first, then the panel toolstrip underneath it, as in the
        // captured workspace.
        let hidden = [
            self.panel_is_floating("files"),
            self.panel_is_floating("cc_libraries"),
            self.panel_is_floating("insert"),
            self.panel_is_floating("css_designer"),
        ];
        let mut tear_off: Vec<String> = Vec::new();
        ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), 24.0),
            Layout::top_down(Align::Min),
            |ui| {
                // Without a widget the child reports zero used height and the
                // parent cursor would not advance — allocate the strip explicitly.
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::hover());
                Self::tab_bar(
                    ui,
                    "dw_top_tabs",
                    &["files", "cc_libraries", "insert", "css_designer"],
                    &["Files", "CC Libraries", "Insert", "CSS Designer"],
                    &hidden,
                    &mut self.right_tab,
                    &mut tear_off,
                );
            },
        );
        for id in tear_off {
            self.float_panel(&id);
        }
        // Mini toolbar: All / Current filter (CSS Designer only), refresh,
        // panel options, collapse — the reference's panel toolstrip.
        let css_tab = self.right_tab == 3;
        ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), 21.0),
            Layout::top_down(Align::Min),
            |ui| {
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 21.0), Sense::hover());
                ui.horizontal(|ui| {
                    ui.add_space(if css_tab { 66.0 } else { 4.0 });
                    if css_tab {
                        for (label, current) in [("All", false), ("Current", true)] {
                            let active = self.css_filter_current == current;
                            if ui
                                .add(
                                    egui::Button::new(RichText::new(label).size(8.5).color(
                                        if active {
                                            Color32::WHITE
                                        } else {
                                            theme::TEXT_DIM
                                        },
                                    ))
                                    .fill(if active {
                                        theme::ACCENT
                                    } else {
                                        Color32::TRANSPARENT
                                    })
                                    .min_size(Vec2::new(34.0, 14.0))
                                    .corner_radius(2.0),
                                )
                                .clicked()
                            {
                                self.css_filter_current = current;
                            }
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(4.0);
                        if ui
                            .add(egui::Button::new(RichText::new("×").size(10.0)).frame(false))
                            .on_hover_text("Collapse the panel group")
                            .clicked()
                        {
                            self.show_files = false;
                        }
                        let options = ui.menu_button(RichText::new("···").size(10.0), |ui| {
                            if ui.button("Reset panel filters").clicked() {
                                self.file_filter.clear();
                                self.dom_filter.clear();
                                self.css_filter_current = false;
                                ui.close();
                            }
                            if ui.button("Reset panel layout").clicked() {
                                self.reset_panel_layout();
                                ui.close();
                            }
                        });
                        options.response.on_hover_text("Panel options");
                        if ui
                            .add(egui::Button::new(RichText::new("⟳").size(9.0)).frame(false))
                            .on_hover_text("Refresh panels")
                            .clicked()
                        {
                            self.textures.clear();
                            self.reload();
                        }
                    });
                });
            },
        );
        const TOP_IDS: [&str; 4] = ["files", "cc_libraries", "insert", "css_designer"];
        if self.panel_is_floating(TOP_IDS[(self.right_tab as usize).min(3)]) {
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), 40.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.add_space(12.0);
                    ui.label(
                        RichText::new("This panel is floating.\nDock it from the Window menu.")
                            .size(9.0)
                            .color(theme::TEXT_FAINT),
                    );
                },
            );
            return;
        }
        match self.right_tab {
            1 => self.cc_libraries_panel(ui),
            2 => self.insert_panel(ui),
            3 => self.css_designer_panel(ui),
            _ => self.files_panel_content(ui),
        }
    }

    fn bottom_panel_group(&mut self, ui: &mut Ui) {
        if !self.show_dom {
            let head = section_header(ui, "", "", false);
            if head.clicked() {
                self.show_dom = true;
            }
            return;
        }
        let hidden = [
            self.panel_is_floating("dom"),
            self.panel_is_floating("assets"),
            self.panel_is_floating("snippets"),
        ];
        let mut tear_off: Vec<String> = Vec::new();
        ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), 24.0),
            Layout::top_down(Align::Min),
            |ui| {
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::hover());
                Self::tab_bar(
                    ui,
                    "dw_bottom_tabs",
                    &["dom", "assets", "snippets"],
                    &["DOM", "Assets", "Snippets"],
                    &hidden,
                    &mut self.bottom_tab,
                    &mut tear_off,
                );
            },
        );
        for id in tear_off {
            self.float_panel(&id);
        }
        const BOTTOM_IDS: [&str; 3] = ["dom", "assets", "snippets"];
        if self.panel_is_floating(BOTTOM_IDS[(self.bottom_tab as usize).min(2)]) {
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), 40.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.add_space(12.0);
                    ui.label(
                        RichText::new("This panel is floating.\nDock it from the Window menu.")
                            .size(9.0)
                            .color(theme::TEXT_FAINT),
                    );
                },
            );
            return;
        }
        match self.bottom_tab {
            1 => self.assets_panel(ui),
            2 => self.snippets_panel(ui),
            _ => self.dom_panel_body(ui),
        }
    }

    /// Panels torn off their dock bars, shown as free-floating windows with the
    /// full panel body inside, so everything keeps working while it floats.
    pub fn floating_panels(&mut self, ctx: &Context) {
        let floats = self.prefs.floats.clone();
        if floats.is_empty() {
            return;
        }
        let mut dock: Vec<String> = Vec::new();
        let mut geo: Vec<(usize, Rect)> = Vec::new();
        for (i, entry) in floats.iter().enumerate() {
            let label = crate::FLOAT_PANELS
                .iter()
                .find(|(id, _)| *id == entry.panel)
                .map(|(_, l)| *l)
                .unwrap_or("Panel");
            let win_id = Id::new(("dw_float", &entry.panel));
            let mut open = true;
            egui::Window::new(label)
                .id(win_id)
                .default_pos(Pos2::new(entry.x, entry.y))
                .default_size(Vec2::new(entry.w, entry.h))
                .min_width(240.0)
                .min_height(180.0)
                .resizable(true)
                .collapsible(false)
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    ui.horizontal(|ui| {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("FLOATING PANEL")
                                .size(8.0)
                                .color(theme::TEXT_FAINT),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add_space(2.0);
                            if ui
                                .add(
                                    egui::Button::new(RichText::new("Dock back").size(9.0))
                                        .frame(false),
                                )
                                .on_hover_text("Dock the panel back into the right dock")
                                .clicked()
                            {
                                dock.push(entry.panel.clone());
                            }
                        });
                    });
                    ui.add_space(2.0);
                    match entry.panel.as_str() {
                        "files" => self.files_panel_content(ui),
                        "cc_libraries" => self.cc_libraries_panel(ui),
                        "insert" => self.insert_panel(ui),
                        "css_designer" => self.css_designer_panel(ui),
                        "ap_elements" => self.ap_elements_panel(ui),
                        "dom" => self.dom_panel_body(ui),
                        "remote" => self.remote_server_panel(ui),
                        "assets" => self.assets_panel(ui),
                        "files_bottom" => self.file_tree(ui),
                        "live_built" => self.compare_panel(ui),
                        "snippets" => self.snippets_panel(ui),
                        _ => {}
                    }
                });
            if !open {
                dock.push(entry.panel.clone());
            }
            if let Some(rect) = ctx.memory(|m| m.area_rect(win_id)) {
                geo.push((i, rect));
            }
        }
        for (i, rect) in geo {
            if let Some(entry) = self.prefs.floats.get_mut(i) {
                let moved = (entry.x - rect.left()).abs() > 1.0
                    || (entry.y - rect.top()).abs() > 1.0
                    || (entry.w - rect.width()).abs() > 1.0
                    || (entry.h - rect.height()).abs() > 1.0;
                if moved {
                    entry.x = rect.left();
                    entry.y = rect.top();
                    entry.w = rect.width();
                    entry.h = rect.height();
                }
            }
        }
        if floats.iter().zip(self.prefs.floats.iter()).any(|(a, b)| {
            (a.x - b.x).abs() > 1.0
                || (a.y - b.y).abs() > 1.0
                || (a.w - b.w).abs() > 1.0
                || (a.h - b.h).abs() > 1.0
        }) {
            let now = ctx.input(|i| i.time);
            if now - self.float_persist_at > 1.5 {
                self.float_persist_at = now;
                crate::save_prefs_file(&self.prefs);
            }
        }
        for id in dock {
            self.dock_panel(&id);
        }
    }

    /// FILES tab: the site selector and the local file tree, as in the
    /// reference workspace. Insert tools live in their own tab.
    fn files_panel_content(&mut self, ui: &mut Ui) {
        let width = ui.available_width();
        // Site picker strip.
        ui.allocate_ui_with_layout(
            Vec2::new(width, 30.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.add_space(6.0);
                if ui
                    .add(egui::Button::new(RichText::new("▾").size(9.0)).frame(false))
                    .on_hover_text("Site options")
                    .clicked()
                {
                    self.open_folder_dialog();
                }
                ui.add_space(1.0);
                ui.menu_button(RichText::new(&self.site_name).size(10.0), |ui| {
                    ui.set_min_width(180.0);
                    if ui.button("Open site folder…").clicked() {
                        self.open_folder_dialog();
                        ui.close();
                    }
                    if ui.button("New site…").clicked() {
                        self.show_new_site = true;
                        ui.close();
                    }
                    ui.separator();
                    let root = self.root.clone();
                    if ui.button("Show in Explorer").clicked() {
                        let _ = std::process::Command::new("explorer").arg(&root).spawn();
                        ui.close();
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(5.0);
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Define Servers").size(8.5))
                                .corner_radius(9.0)
                                .min_size(Vec2::new(84.0, 18.0)),
                        )
                        .on_hover_text("Set up a testing or remote server")
                        .clicked()
                    {
                        self.dialog = crate::Dialog::DefineServers;
                    }
                });
            },
        );
        ui.painter().line_segment(
            [
                Pos2::new(ui.max_rect().left(), ui.cursor().top()),
                Pos2::new(ui.max_rect().right(), ui.cursor().top()),
            ],
            Stroke::new(1.0, theme::BORDER),
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            ui.label(
                RichText::new("Local Files")
                    .size(9.5)
                    .color(theme::TEXT_DIM),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(8.0);
                if ui
                    .add(egui::Button::new(RichText::new("↻").size(9.0)).frame(false))
                    .on_hover_text("Refresh the file list")
                    .clicked()
                {
                    self.scan_files();
                }
            });
        });
        ui.add_space(2.0);
        ScrollArea::vertical()
            .id_salt("dw_files_tree_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                self.file_tree(ui);
            });
    }

    /// CC LIBRARIES tab: an empty library shelf, ready for the person's own
    /// components. The reference workspace keeps this tab parked and empty.
    fn cc_libraries_panel(&mut self, ui: &mut Ui) {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            ui.label(RichText::new("Library").size(9.0).color(theme::TEXT_DIM));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(8.0);
                if ui
                    .add(egui::Button::new(RichText::new("+").size(10.0)).frame(false))
                    .on_hover_text("Create a library")
                    .clicked()
                {
                    self.toast("Libraries are stored with the site so they travel with it");
                }
            });
        });
        ui.add_space(20.0);
        ui.vertical_centered(|ui| {
            ui.label(
                RichText::new("No libraries yet")
                    .size(11.0)
                    .color(theme::TEXT),
            );
            ui.add_space(5.0);
            ui.label(
                RichText::new(
                    "Save colours, type styles and components here\nto reuse them across pages.",
                )
                .size(9.0)
                .color(theme::TEXT_FAINT),
            );
            ui.add_space(10.0);
            if ui
                .add(egui::Button::new(
                    RichText::new("Create a library").size(9.5),
                ))
                .clicked()
            {
                self.toast("A library will be created with the next saved asset");
            }
        });
    }

    /// INSERT tab: the common objects grid plus the project colour swatches.
    fn insert_panel(&mut self, ui: &mut Ui) {
        let count = self.files.iter().filter(|f| !f.dir).count();
        ScrollArea::vertical()
            .id_salt("dw_insert_tab_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(3.0);
                let plan_width = (ui.available_width() - 8.0).max(60.0);
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    let clicked = ui
                        .add(
                            egui::Button::new(
                                RichText::new("Website Build Plan…")
                                    .size(9.5)
                                    .color(theme::TEXT),
                            )
                            .min_size(Vec2::new(plan_width, 26.0)),
                        )
                        .on_hover_text(
                            "Every kind of part a website can be made from, added one at a time",
                        )
                        .clicked();
                    if clicked {
                        self.open_build_plan();
                    }
                });
                ui.add_space(3.0);
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    ui.label(RichText::new("Common").size(9.5).color(theme::TEXT_DIM));
                });
                ui.add_space(3.0);
                egui::Grid::new("dw_insert_tab_grid")
                    .num_columns(3)
                    .spacing([5.0, 5.0])
                    .show(ui, |ui| {
                        for label in [
                            "Div",
                            "Heading",
                            "Paragraph",
                            "Image",
                            "Rollover",
                            "Link",
                            "List",
                            "Table",
                            "Comment",
                            "Section",
                            "AP Div",
                            "Form",
                        ] {
                            let clicked = ui
                                .add(
                                    egui::Button::new(RichText::new(label).size(9.0))
                                        .min_size(Vec2::new(78.0, 30.0)),
                                )
                                .clicked();
                            if clicked {
                                if label == "Rollover" {
                                    self.d.roll_normal.clear();
                                    self.d.roll_highlight.clear();
                                    self.d.roll_link.clear();
                                    self.d.roll_alt.clear();
                                    self.dialog = crate::Dialog::RolloverImage;
                                } else if label == "AP Div" {
                                    self.make_ap_div();
                                } else if label == "Table" {
                                    self.open_table_dialog();
                                } else if label == "Form" {
                                    self.open_form_dialog();
                                } else {
                                    self.insert_snippet(label);
                                }
                            }
                            if matches!(label, "Paragraph" | "Link" | "Comment" | "Form") {
                                ui.end_row();
                            }
                        }
                    });
                ui.add_space(6.0);
                self.swatches(ui, count);
            });
    }

    /// Project palette + quick colour application (text vs fill).
    fn swatches(&mut self, ui: &mut Ui, site_count: usize) {
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Swatches & Colours")
                    .size(9.5)
                    .color(theme::TEXT_DIM),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .selectable_label(self.swatch_fill, RichText::new("Fill").size(9.0))
                    .on_hover_text("Apply colours as background colour")
                    .clicked()
                {
                    self.swatch_fill = true;
                }
                if ui
                    .selectable_label(!self.swatch_fill, RichText::new("Text").size(9.0))
                    .on_hover_text("Apply colours to the selected element's text")
                    .clicked()
                {
                    self.swatch_fill = false;
                }
            });
        });
        let _ = site_count;
        let palette = self.project_palette();
        egui::Grid::new("dw_swatches")
            .num_columns(8)
            .spacing([3.0, 3.0])
            .show(ui, |ui| {
                for (i, hex) in palette.iter().enumerate() {
                    let color = parse_hex_color(hex);
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(28.0, 16.0), Sense::click());
                    ui.painter().rect_filled(rect, 2.0, color);
                    ui.painter().rect_stroke(
                        rect,
                        2.0,
                        Stroke::new(1.0, Color32::from_rgb(0x44, 0x44, 0x44)),
                        StrokeKind::Inside,
                    );
                    if resp.hovered() {
                        ui.painter().rect_stroke(
                            rect,
                            2.0,
                            Stroke::new(1.5, Color32::WHITE),
                            StrokeKind::Inside,
                        );
                    }
                    if resp.clicked() {
                        self.apply_color_to_selection(
                            if self.swatch_fill {
                                "background-color"
                            } else {
                                "color"
                            },
                            hex,
                        );
                    }
                    resp.on_hover_text(hex.clone());
                    if i % 8 == 7 {
                        ui.end_row();
                    }
                }
            });
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Advanced:")
                    .size(8.5)
                    .color(theme::TEXT_FAINT),
            );
            let mut c = Color32::from_rgb(0x3f, 0x84, 0xc6);
            if ui.color_edit_button_srgba(&mut c).changed() {
                let hex = format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b());
                self.apply_color_to_selection(
                    if self.swatch_fill {
                        "background-color"
                    } else {
                        "color"
                    },
                    &hex,
                );
            }
        });
    }

    fn project_palette(&self) -> Vec<String> {
        let mut counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        let css = self.composite_css();
        let bytes = css.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'#' {
                let mut j = i + 1;
                while j < bytes.len() && (bytes[j] as char).is_ascii_hexdigit() {
                    j += 1;
                }
                let len = j - i - 1;
                if matches!(len, 3 | 4 | 6 | 8) {
                    *counts.entry(css[i..j].to_ascii_lowercase()).or_insert(0) += 1;
                }
                i = j;
            } else {
                i += 1;
            }
        }
        let mut ranked: Vec<(String, usize)> = counts.into_iter().collect();
        ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        let mut out: Vec<String> = ranked.into_iter().take(12).map(|(k, _)| k).collect();
        for fallback in [
            "#b5573a", "#3d7a5c", "#d8a24a", "#7a4a8c", "#e8e6df", "#2b2b26", "#101418", "#3b3c2d",
            "#384030", "#56603f", "#181812", "#9e8f6e",
        ] {
            if out.len() >= 24 {
                break;
            }
            if !out.iter().any(|c| c == fallback) {
                out.push(fallback.to_string());
            }
        }
        out
    }

    fn apply_color_to_selection(&mut self, prop: &str, hex: &str) {
        let Some(id) = self.selected else {
            self.toast("Select an element first");
            return;
        };
        let html = dw_engine::api_style_set(&self.html_text(), id, prop, hex);
        self.set_html(html);
        self.toast(format!("{prop}: {hex}"));
    }

    /// Write one CSS declaration into the selected element's inline style.
    /// Used by the swatches and by the CSS Designer's Quick insert menu.
    fn apply_inline_style(&mut self, prop: &str, value: &str) {
        let Some(id) = self.selected else {
            self.toast("Select an element first");
            return;
        };
        let html = dw_engine::api_style_set(&self.html_text(), id, prop, value);
        self.set_html(html);
        self.toast(format!("{prop}: {value}"));
    }

    /// Shared tree used by the FILES & INSERT tab and the bottom FILES tab.
    fn file_tree(&mut self, ui: &mut Ui) {
        let filter = self.file_filter.to_lowercase();
        let mut open_file: Option<PathBuf> = None;
        let mut toggle_dir: Option<PathBuf> = None;
        let mut rename: Option<PathBuf> = None;
        let mut delete: Option<PathBuf> = None;
        let mut duplicate: Option<PathBuf> = None;
        let mut mark_template: Option<PathBuf> = None;
        let active_path = self.tabs.get(self.active).map(|t| t.path.clone());
        let templates = self.templates.clone();
        // Pictures in the site get a real preview chip instead of a plain type
        // badge: decode once per file (small, cached) and reuse it every frame.
        let image_rows: Vec<PathBuf> = self
            .files
            .iter()
            .filter(|r| !r.dir && is_picture(&r.name))
            .map(|r| r.path.clone())
            .collect();
        for path in image_rows {
            if !self.thumbnails.contains_key(&path) {
                let tex = load_thumbnail(ui.ctx(), &path);
                self.thumbnails.insert(path, tex);
            }
        }
        // Set by Site › Locate in Site: bring the open page's row into view
        // once, then let normal scrolling take over again.
        let scroll_target = self.file_scroll.clone();

        ui.spacing_mut().item_spacing = Vec2::ZERO;
        for row in &self.files {
            let hidden = self
                .collapsed_dirs
                .iter()
                .any(|d| row.path != *d && row.path.starts_with(d));
            if hidden {
                continue;
            }
            if !filter.is_empty() && !row.name.to_lowercase().contains(&filter) {
                continue;
            }
            let (r, resp) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::click());
            if scroll_target.as_ref() == Some(&row.path) {
                ui.scroll_to_rect(r, Some(Align::Center));
            }
            let p = ui.painter();
            let selected = !row.dir && active_path.as_ref() == Some(&row.path);
            if selected {
                theme::vgrad(
                    p,
                    r,
                    Color32::from_rgb(0x3b, 0x5a, 0x78),
                    Color32::from_rgb(0x2e, 0x49, 0x64),
                );
                p.line_segment(
                    [r.left_top(), r.right_top()],
                    Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 26)),
                );
                p.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(r.left(), r.top() + 3.0),
                        Vec2::new(2.0, r.height() - 6.0),
                    ),
                    1,
                    theme::ACCENT,
                );
            } else if resp.hovered() {
                p.rect_filled(r, 3, Color32::from_rgb(0x3b, 0x3e, 0x44));
            }
            let x = r.left() + 6.0 + (row.depth.saturating_sub(1)) as f32 * 14.0;
            if row.dir {
                let collapsed = self.collapsed_dirs.contains(&row.path);
                // Expander chevron.
                let c = Pos2::new(x + 5.0, r.center().y);
                let tri = if collapsed {
                    vec![
                        Pos2::new(c.x - 2.0, c.y - 4.5),
                        Pos2::new(c.x + 3.5, c.y),
                        Pos2::new(c.x - 2.0, c.y + 4.5),
                    ]
                } else {
                    vec![
                        Pos2::new(c.x - 4.5, c.y - 2.0),
                        Pos2::new(c.x + 4.5, c.y - 2.0),
                        Pos2::new(c.x, c.y + 3.0),
                    ]
                };
                p.add(egui::Shape::convex_polygon(
                    tri,
                    theme::TEXT_DIM,
                    Stroke::NONE,
                ));
                // Folder icon: a warm filled folder with a tab and a darker
                // rim, closed or open depending on the row state.
                let tab = Rect::from_min_size(
                    Pos2::new(x + 13.0, r.center().y - 6.5),
                    Vec2::new(8.0, 4.5),
                );
                let body = Rect::from_min_size(
                    Pos2::new(x + 13.0, r.center().y - 3.5),
                    Vec2::new(17.0, 11.5),
                );
                p.rect_filled(tab, 1.5, Color32::from_rgb(0xC9, 0x9E, 0x4C));
                p.rect_filled(body, 2.0, Color32::from_rgb(0xE2, 0xB5, 0x5C));
                p.rect_stroke(
                    body,
                    2.0,
                    Stroke::new(1.0, Color32::from_rgb(0x8A, 0x67, 0x24)),
                    StrokeKind::Inside,
                );
                if collapsed {
                    // Shut folder: a lid line across the top third.
                    p.line_segment(
                        [
                            Pos2::new(body.left() + 1.0, body.top() + 3.5),
                            Pos2::new(body.right() - 1.0, body.top() + 3.5),
                        ],
                        Stroke::new(1.0, Color32::from_rgb(0x9C, 0x75, 0x2C)),
                    );
                } else {
                    // Open folder: a lighter page peeking out of the top.
                    p.rect_filled(
                        Rect::from_min_size(
                            Pos2::new(body.left() + 2.0, body.top() + 1.5),
                            Vec2::new(body.width() - 4.0, 3.5),
                        ),
                        1.0,
                        Color32::from_rgb(0xF6, 0xE8, 0xC4),
                    );
                }
                p.text(
                    Pos2::new(x + 36.0, r.center().y),
                    Align2::LEFT_CENTER,
                    &row.name,
                    FontId::proportional(11.2),
                    if selected {
                        Color32::WHITE
                    } else {
                        theme::TEXT
                    },
                );
            } else {
                let col = file_tint(&row.name, row.kind);
                // File-type badge: a solid colour chip carrying a short
                // type mark, so a page, stylesheet, script, image and
                // server file read apart at a glance. Rows show the file
                // size, never a count of the live DOM elements.
                let fr = Rect::from_min_size(
                    Pos2::new(x + 13.0, r.center().y - 7.0),
                    Vec2::new(17.0, 15.0),
                );
                // A picture we could decode shows itself in the chip; the
                // coloured type badge is the fallback for everything else
                // (and for files too large or too odd to decode).
                let thumb = if is_picture(&row.name) {
                    self.thumbnails.get(&row.path).and_then(|t| t.clone())
                } else {
                    None
                };
                if let Some(tex) = thumb {
                    p.rect_filled(fr, 2.5, Color32::from_rgb(0x12, 0x14, 0x16));
                    p.image(
                        tex.id(),
                        fr.shrink(0.5),
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                    p.rect_stroke(
                        fr,
                        2.5,
                        Stroke::new(1.0, col.gamma_multiply(0.5)),
                        StrokeKind::Inside,
                    );
                } else {
                    p.rect_filled(fr, 3.0, col);
                    p.rect_stroke(
                        fr,
                        3.0,
                        Stroke::new(1.0, col.gamma_multiply(0.55)),
                        StrokeKind::Inside,
                    );
                    // Soft top highlight gives the chip a little depth without
                    // washing out the letter.
                    p.rect_filled(
                        Rect::from_min_size(
                            Pos2::new(fr.left() + 1.5, fr.top() + 1.5),
                            Vec2::new(fr.width() - 3.0, 2.0),
                        ),
                        1.0,
                        Color32::from_white_alpha(38),
                    );
                    p.text(
                        fr.center(),
                        Align2::CENTER_CENTER,
                        file_mark(&row.name),
                        FontId::monospace(6.6),
                        Color32::from_rgb(0x10, 0x14, 0x19),
                    );
                }
                let template = templates.iter().any(|t| t == &row.path);
                if template {
                    p.circle_filled(
                        Pos2::new(fr.right() - 1.0, fr.bottom() - 1.0),
                        3.0,
                        Color32::from_rgb(0xc7, 0x8b, 0xd8),
                    );
                    p.circle_filled(
                        Pos2::new(fr.right() - 1.0, fr.bottom() - 1.0),
                        1.4,
                        Color32::from_rgb(0x2a, 0x1c, 0x31),
                    );
                }
                p.text(
                    Pos2::new(x + 36.0, r.center().y),
                    Align2::LEFT_CENTER,
                    &row.name,
                    FontId::proportional(11.0),
                    if selected {
                        Color32::WHITE
                    } else {
                        theme::TEXT
                    },
                );
                p.text(
                    Pos2::new(r.right() - 7.0, r.center().y),
                    Align2::RIGHT_CENTER,
                    crate::human_size(row.size),
                    FontId::proportional(8.8),
                    theme::TEXT_FAINT,
                );
            }
            if resp.clicked() {
                if row.dir {
                    toggle_dir = Some(row.path.clone());
                } else {
                    open_file = Some(row.path.clone());
                }
            }
            resp.context_menu(|ui| {
                if ui.button("Open").clicked() {
                    open_file = Some(row.path.clone());
                    ui.close();
                }
                if !row.dir {
                    ui.separator();
                    if ui.button("Duplicate").clicked() {
                        duplicate = Some(row.path.clone());
                        ui.close();
                    }
                    if ui.button("Rename…").clicked() {
                        rename = Some(row.path.clone());
                        ui.close();
                    }
                    if ui.button("Delete").clicked() {
                        delete = Some(row.path.clone());
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Mark as template / unmark").clicked() {
                        mark_template = Some(row.path.clone());
                        ui.close();
                    }
                    if ui.button("Copy path").clicked() {
                        ui.ctx().copy_text(row.path.display().to_string());
                        ui.close();
                    }
                } else {
                    ui.separator();
                    if ui.button("Expand / collapse").clicked() {
                        toggle_dir = Some(row.path.clone());
                        ui.close();
                    }
                    if ui.button("New file…").clicked() {
                        self.d.new_file_name.clear();
                        self.dialog = crate::Dialog::NewFile;
                        ui.close();
                    }
                }
            });
            let hint = if row.dir {
                format!("{}\n{} items", row.path.display(), row.child_count)
            } else {
                let mut hint = format!(
                    "{}\n{} · {}",
                    row.path.display(),
                    crate::human_size(row.size),
                    crate::human_age(
                        std::fs::metadata(&row.path)
                            .and_then(|m| m.modified())
                            .unwrap_or(std::time::SystemTime::now())
                    )
                );
                if !row.title.is_empty() {
                    hint.push_str(&format!("\nTitle: {}", row.title));
                }
                hint
            };
            resp.on_hover_text(hint);
        }
        ui.add_space(8.0);
        if scroll_target.is_some() {
            self.file_scroll = None;
        }

        if let Some(d) = toggle_dir {
            if !self.collapsed_dirs.remove(&d) {
                self.collapsed_dirs.insert(d);
            }
        }
        if let Some(path) = open_file {
            self.open_path(path);
        }
        if let Some(path) = duplicate {
            self.duplicate_path(&path);
        }
        if let Some(path) = rename {
            self.d.rename_buf = path
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            self.d.rename_target = Some(path);
            self.dialog = crate::Dialog::RenameFile;
        }
        if let Some(path) = delete {
            self.delete_path(&path);
        }
        if let Some(path) = mark_template {
            self.toggle_template(&path);
        }
    }

    fn dom_panel_body(&mut self, ui: &mut Ui) {
        let _elements = self.dom.iter().filter(|n| n.kind == 0).count();

        egui::Frame::NONE
            .fill(theme::PANEL_ALT)
            .inner_margin(Margin::symmetric(6, 4))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add(
                        TextEdit::singleline(&mut self.dom_filter)
                            .hint_text("<tag>, #id or .class")
                            .desired_width(f32::INFINITY)
                            .font(FontId::monospace(10.0))
                            .margin(Margin::symmetric(5, 3)),
                    );
                });
            });

        let rows = self.dom_rows();
        let mut select = None;
        let mut toggle = None;
        let selected = self.selected;
        let filter = self.dom_filter.to_lowercase();

        ScrollArea::vertical()
            .id_salt("dw_dom_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                for (id, depth, has_children, collapsed) in rows {
                    let label = self.node_label(id);
                    if !filter.is_empty() && !label.to_lowercase().contains(&filter) {
                        continue;
                    }
                    let (r, resp) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 19.0), Sense::click());
                    let p = ui.painter();
                    if selected == Some(id) {
                        theme::vgrad(
                            p,
                            r,
                            Color32::from_rgb(0x38, 0x55, 0x72),
                            Color32::from_rgb(0x2c, 0x45, 0x5f),
                        );
                        p.line_segment(
                            [r.left_top(), r.right_top()],
                            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 22)),
                        );
                    } else if resp.hovered() {
                        p.rect_filled(r, 2, Color32::from_rgb(0x39, 0x3c, 0x42));
                    }
                    let x = r.left() + 5.0 + depth as f32 * 12.0;
                    if has_children {
                        let c = Pos2::new(x + 4.0, r.center().y);
                        let tri = if collapsed {
                            vec![
                                Pos2::new(c.x - 2.0, c.y - 3.5),
                                Pos2::new(c.x + 2.5, c.y),
                                Pos2::new(c.x - 2.0, c.y + 3.5),
                            ]
                        } else {
                            vec![
                                Pos2::new(c.x - 3.5, c.y - 2.0),
                                Pos2::new(c.x + 3.5, c.y - 2.0),
                                Pos2::new(c.x, c.y + 2.5),
                            ]
                        };
                        p.add(egui::Shape::convex_polygon(
                            tri,
                            theme::TEXT_FAINT,
                            Stroke::NONE,
                        ));
                        let tri_resp = ui.interact(
                            Rect::from_center_size(c, Vec2::splat(13.0)),
                            Id::new(("dw_dom_tri", id)),
                            Sense::click(),
                        );
                        if tri_resp.clicked() {
                            toggle = Some(id);
                        }
                    }
                    let node = &self.dom[id];
                    let color = if node.kind == 0 {
                        theme::SYN_TAG
                    } else {
                        theme::TEXT_FAINT
                    };
                    p.text(
                        Pos2::new(x + 13.0, r.center().y),
                        Align2::LEFT_CENTER,
                        &label,
                        FontId::monospace(10.2),
                        if selected == Some(id) {
                            Color32::WHITE
                        } else {
                            color
                        },
                    );
                    if resp.clicked() {
                        select = Some(id);
                    }
                    resp.context_menu(|ui| {
                        if ui.button("Select in code").clicked() {
                            select = Some(id);
                            ui.close();
                        }
                        if ui.button("Edit text in panel").clicked() {
                            select = Some(id);
                            self.show_props = true;
                            ui.close();
                        }
                        ui.separator();
                        if ui.button("Bold").clicked() {
                            self.select_node(id, false);
                            self.toggle_text_style("bold");
                            ui.close();
                        }
                        if ui.button("Italic").clicked() {
                            self.select_node(id, false);
                            self.toggle_text_style("italic");
                            ui.close();
                        }
                        if ui.button("Duplicate").clicked() {
                            self.select_node(id, false);
                            self.duplicate_selected();
                            ui.close();
                        }
                        if ui.button("Remove tag").clicked() {
                            self.select_node(id, false);
                            self.delete_selected();
                            ui.close();
                        }
                        ui.separator();
                        if ui.button("Copy selector").clicked() {
                            let selector = self
                                .dom
                                .get(id)
                                .and_then(|n| attr(n, "id"))
                                .map(|v| format!("#{v}"))
                                .or_else(|| {
                                    self.dom.get(id).and_then(|n| {
                                        attr(n, "class").and_then(|c| {
                                            c.split_whitespace().next().map(|v| format!(".{v}"))
                                        })
                                    })
                                })
                                .unwrap_or_else(|| {
                                    self.dom.get(id).map(|n| n.tag.clone()).unwrap_or_default()
                                });
                            ui.ctx().copy_text(selector);
                            ui.close();
                        }
                    });
                }
            });

        if let Some(id) = toggle {
            if !self.collapsed_nodes.remove(&id) {
                self.collapsed_nodes.insert(id);
            }
        }
        if let Some(id) = select {
            self.select_node(id, true);
        }
    }

    fn dom_rows(&self) -> Vec<(usize, usize, bool, bool)> {
        let mut rows = Vec::new();
        let mut roots: Vec<usize> = Vec::new();
        for (i, n) in self.dom.iter().enumerate() {
            if n.kind != 0 {
                continue;
            }
            let parent_is_block = n.parent >= 0
                && self
                    .dom
                    .get(n.parent as usize)
                    .map(|p| p.kind == 0)
                    .unwrap_or(false);
            if n.parent < 0 || !parent_is_block {
                roots.push(i);
            }
        }
        let flat = !self.dom_filter.trim().is_empty();
        for root in roots {
            self.walk_dom(root, 0, flat, &mut rows);
        }
        rows
    }

    fn walk_dom(
        &self,
        id: usize,
        depth: usize,
        flat: bool,
        rows: &mut Vec<(usize, usize, bool, bool)>,
    ) {
        let Some(node) = self.dom.get(id) else { return };
        if node.kind != 0 {
            return;
        }
        let kids: Vec<usize> = node
            .children
            .iter()
            .copied()
            .filter(|c| self.dom.get(*c).map(|n| n.kind == 0).unwrap_or(false))
            .collect();
        let collapsed = self.collapsed_nodes.contains(&id);
        rows.push((
            id,
            if flat { 0 } else { depth },
            !kids.is_empty(),
            collapsed,
        ));
        if flat || collapsed {
            if flat {
                for c in kids {
                    self.walk_dom(c, depth + 1, true, rows);
                }
            }
            return;
        }
        for c in kids {
            self.walk_dom(c, depth + 1, false, rows);
        }
    }

    fn props_panel(&mut self, ui: &mut Ui) {
        let title = self
            .selected
            .map(|id| self.node_label(id))
            .unwrap_or_else(|| "no selection".into());
        let head = section_header(ui, "PROPERTIES", &title, self.show_props);
        if head.clicked() {
            self.show_props = !self.show_props;
            return;
        }
        if !self.show_props {
            return;
        }

        let Some(id) = self.selected else {
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                ui.label(
                    RichText::new("Select an element in the page, DOM tree or code.")
                        .size(10.0)
                        .color(theme::TEXT_FAINT),
                );
            });
            return;
        };
        if id >= self.dom.len() {
            return;
        }

        let path = self.node_path(id);
        let tag = self.dom[id].tag.clone();
        let matched = self.css_props_for_selection();
        let has_css = self.tabs.iter().any(|t| t.kind == 1);
        let ap_list = self.ap_cache.clone();
        let mut pick_ap = None;

        ScrollArea::vertical()
            .id_salt("dw_props_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::NONE
                    .fill(theme::PANEL_ALT)
                    .inner_margin(Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(format!("<{tag}>  ·  {path}"))
                                .size(9.5)
                                .color(theme::TEXT_FAINT),
                        );
                        ui.add_space(4.0);
                        egui::Grid::new("dw_props_grid")
                            .num_columns(2)
                            .spacing([6.0, 4.0])
                            .show(ui, |ui| {
                                ui.label(RichText::new("ID").size(9.5).color(theme::TEXT_DIM));
                                ui.add(
                                    TextEdit::singleline(&mut self.id_buf)
                                        .desired_width(210.0)
                                        .font(FontId::monospace(10.2))
                                        .margin(Margin::symmetric(4, 2)),
                                );
                                ui.end_row();
                                ui.label(RichText::new("Class").size(9.5).color(theme::TEXT_DIM));
                                ui.add(
                                    TextEdit::singleline(&mut self.class_buf)
                                        .desired_width(210.0)
                                        .font(FontId::monospace(10.2))
                                        .margin(Margin::symmetric(4, 2)),
                                );
                                ui.end_row();
                            });
                        ui.add_space(3.0);
                        ui.horizontal(|ui| {
                            if ui.button("Apply").clicked() {
                                self.apply_attributes();
                            }
                            if ui.button("Duplicate").clicked() {
                                self.duplicate_selected();
                            }
                            if ui.button("Delete").clicked() {
                                self.delete_selected();
                            }
                            if ui.button("Reveal").clicked() {
                                if let Some(node) = self.dom.get(id) {
                                    self.reveal =
                                        Some((node.start, node.open_end.max(node.start + 1)));
                                    self.scroll_line =
                                        Some(crate::line_of(&self.html_text(), node.start));
                                    self.mode = crate::Mode::Split;
                                }
                            }
                        });

                        ui.add_space(6.0);
                        ui.separator();
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("POSITION").size(9.0).color(theme::TEXT_DIM));
                            if ui
                                .button(RichText::new("Make AP Div").size(9.5))
                                .on_hover_text("Pin this element with absolute coordinates")
                                .clicked()
                            {
                                self.make_ap_div();
                            }
                            if tag.eq_ignore_ascii_case("img")
                                && ui
                                    .button(RichText::new("Replace Image…").size(9.5))
                                    .clicked()
                            {
                                self.replace_selected_image();
                            }
                        });
                        egui::Grid::new("dw_pos_grid")
                            .num_columns(4)
                            .spacing([6.0, 4.0])
                            .show(ui, |ui| {
                                for (label, buf) in
                                    [("X", &mut self.pos_left), ("Y", &mut self.pos_top)]
                                {
                                    ui.label(RichText::new(label).size(9.0).color(theme::TEXT_DIM));
                                    ui.add(
                                        TextEdit::singleline(buf)
                                            .desired_width(78.0)
                                            .font(FontId::monospace(10.0))
                                            .margin(Margin::symmetric(4, 2)),
                                    );
                                }
                                ui.end_row();
                                for (label, buf) in [("W", &mut self.pos_w), ("H", &mut self.pos_h)]
                                {
                                    ui.label(RichText::new(label).size(9.0).color(theme::TEXT_DIM));
                                    ui.add(
                                        TextEdit::singleline(buf)
                                            .desired_width(78.0)
                                            .font(FontId::monospace(10.0))
                                            .margin(Margin::symmetric(4, 2)),
                                    );
                                }
                                ui.end_row();
                                ui.label(RichText::new("Pos").size(9.0).color(theme::TEXT_DIM));
                                ui.add(
                                    TextEdit::singleline(&mut self.pos_position)
                                        .desired_width(78.0)
                                        .font(FontId::monospace(10.0))
                                        .margin(Margin::symmetric(4, 2)),
                                );
                                if ui.button(RichText::new("Apply").size(9.5)).clicked() {
                                    self.apply_position();
                                }
                                ui.end_row();
                            });

                        ui.add_space(6.0);
                        ui.separator();
                        ui.label(
                            RichText::new("TYPE & LINK")
                                .size(9.0)
                                .color(theme::TEXT_DIM),
                        );
                        egui::Grid::new("dw_type_grid")
                            .num_columns(2)
                            .spacing([6.0, 4.0])
                            .show(ui, |ui| {
                                ui.label(RichText::new("Font").size(9.0).color(theme::TEXT_DIM));
                                ui.horizontal(|ui| {
                                    let current = self.bar_font.clone();
                                    let label = crate::property_bar::FONT_STACKS
                                        .iter()
                                        .find(|(value, _)| value == &current.as_str())
                                        .map(|(_, label)| *label)
                                        .unwrap_or("Custom");
                                    let mut font_pick = current.clone();
                                    ComboBox::from_id_salt("dw_props_font")
                                        .width(128.0)
                                        .selected_text(label)
                                        .show_ui(ui, |ui| {
                                            for (value, label) in crate::property_bar::FONT_STACKS {
                                                ui.selectable_value(
                                                    &mut font_pick,
                                                    value.to_string(),
                                                    label,
                                                );
                                            }
                                        });
                                    if font_pick != current {
                                        self.bar_font = font_pick.clone();
                                        self.apply_style_attr("font-family", &font_pick);
                                    }
                                    let size_resp = ui.add(
                                        TextEdit::singleline(&mut self.bar_font_size)
                                            .desired_width(50.0)
                                            .hint_text("13px")
                                            .font(FontId::monospace(9.8))
                                            .margin(Margin::symmetric(4, 2)),
                                    );
                                    if Self::commit(&size_resp, ui) {
                                        let value = self.bar_font_size.clone();
                                        self.apply_style_attr("font-size", &value);
                                    }
                                });
                                ui.end_row();

                                ui.label(RichText::new("Colour").size(9.0).color(theme::TEXT_DIM));
                                ui.horizontal(|ui| {
                                    let mut current =
                                        crate::property_bar::hex_color(&self.bar_color)
                                            .unwrap_or(Color32::from_rgb(0xd2, 0xd2, 0xd2));
                                    if ui.color_edit_button_srgba(&mut current).changed() {
                                        let hex = crate::property_bar::to_hex(current);
                                        self.bar_color = hex.clone();
                                        self.apply_style_attr("color", &hex);
                                    }
                                    let hex_resp = ui.add(
                                        TextEdit::singleline(&mut self.bar_color)
                                            .desired_width(92.0)
                                            .hint_text("#000000")
                                            .font(FontId::monospace(9.8))
                                            .margin(Margin::symmetric(4, 2)),
                                    );
                                    if Self::commit(&hex_resp, ui) {
                                        let value = self.bar_color.clone();
                                        self.apply_style_attr("color", &value);
                                    }
                                });
                                ui.end_row();

                                ui.label(RichText::new("Link").size(9.0).color(theme::TEXT_DIM));
                                let link_resp = ui.add(
                                    TextEdit::singleline(&mut self.bar_href)
                                        .desired_width(210.0)
                                        .hint_text("https:// or page.html")
                                        .font(FontId::monospace(9.8))
                                        .margin(Margin::symmetric(4, 2)),
                                );
                                if Self::commit(&link_resp, ui) {
                                    let value = self.bar_href.clone();
                                    self.apply_html_attr("href", &value);
                                    self.toast("Link updated");
                                }
                                ui.end_row();
                            });

                        ui.add_space(6.0);
                        ui.separator();
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("AP ELEMENTS")
                                    .size(9.0)
                                    .color(theme::TEXT_DIM),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .button(RichText::new("+ AP Div").size(9.5))
                                    .on_hover_text("Add a new absolutely positioned div")
                                    .clicked()
                                {
                                    self.new_ap_div();
                                }
                            });
                        });
                        if ap_list.is_empty() {
                            ui.label(
                                RichText::new("No absolutely positioned elements yet.")
                                    .size(9.2)
                                    .color(theme::TEXT_FAINT),
                            );
                        } else {
                            for (apid, name, left, top) in ap_list.iter().take(8) {
                                let selected_ap = self.selected == Some(*apid);
                                if ui
                                    .selectable_label(
                                        selected_ap,
                                        RichText::new(format!("{name}   {left}, {top}"))
                                            .monospace()
                                            .size(9.2),
                                    )
                                    .clicked()
                                {
                                    pick_ap = Some(*apid);
                                }
                            }
                        }

                        ui.add_space(6.0);
                        ui.separator();
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("FORMAT").size(9.0).color(theme::TEXT_DIM));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .button(RichText::new("Page Properties…").size(9.5))
                                    .clicked()
                                {
                                    self.open_page_properties();
                                }
                                if ui
                                    .button(RichText::new("Clear").size(9.5))
                                    .on_hover_text(
                                        "Reset font-weight, style, decoration and alignment",
                                    )
                                    .clicked()
                                {
                                    self.clear_formatting();
                                }
                            });
                        });
                        ui.horizontal(|ui| {
                            for (label, tip, kind) in [
                                ("B", "Bold (Ctrl+B)", "bold"),
                                ("I", "Italic (Ctrl+I)", "italic"),
                                ("U", "Underline", "underline"),
                                ("S", "Strikethrough", "strike"),
                            ] {
                                if ui
                                    .button(RichText::new(label).strong().size(11.0))
                                    .on_hover_text(tip)
                                    .clicked()
                                {
                                    self.toggle_text_style(kind);
                                }
                            }
                            if ui
                                .button("A-")
                                .on_hover_text("Decrease font size (Ctrl+Shift+<)")
                                .clicked()
                            {
                                self.bump_font_size(-2);
                            }
                            if ui
                                .button("A+")
                                .on_hover_text("Increase font size (Ctrl+Shift+>)")
                                .clicked()
                            {
                                self.bump_font_size(2);
                            }
                        });

                        ui.label(
                            RichText::new("TEXT CONTENT")
                                .size(9.0)
                                .color(theme::TEXT_DIM),
                        );
                        ui.add(
                            TextEdit::multiline(&mut self.text_buf)
                                .desired_rows(3)
                                .desired_width(f32::INFINITY)
                                .font(FontId::monospace(10.0))
                                .margin(Margin::symmetric(4, 3)),
                        );
                        ui.horizontal(|ui| {
                            if ui.button("Apply text").clicked() {
                                self.apply_text();
                            }
                        });

                        ui.add_space(6.0);
                        ui.separator();
                        ui.label(RichText::new("ATTRIBUTE").size(9.0).color(theme::TEXT_DIM));
                        ui.horizontal(|ui| {
                            ui.add(
                                TextEdit::singleline(&mut self.attr_name)
                                    .hint_text("name")
                                    .desired_width(72.0)
                                    .font(FontId::monospace(9.8))
                                    .margin(Margin::symmetric(4, 2)),
                            );
                            ui.add(
                                TextEdit::singleline(&mut self.attr_value)
                                    .hint_text("value")
                                    .desired_width(108.0)
                                    .font(FontId::monospace(9.8))
                                    .margin(Margin::symmetric(4, 2)),
                            );
                            if ui.button("Add").clicked() {
                                self.add_attribute();
                            }
                        });

                        ui.add_space(6.0);
                        ui.separator();
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("CSS RULE").size(9.0).color(theme::TEXT_DIM));
                            if has_css {
                                ui.label(
                                    RichText::new("writes to the winning rule (or the element)")
                                        .size(8.5)
                                        .color(theme::TEXT_FAINT),
                                );
                            }
                        });
                        egui::Grid::new("dw_css_grid")
                            .num_columns(2)
                            .spacing([6.0, 4.0])
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new("Selector").size(9.0).color(theme::TEXT_DIM),
                                );
                                ui.add(
                                    TextEdit::singleline(&mut self.css_sel)
                                        .desired_width(210.0)
                                        .font(FontId::monospace(10.0))
                                        .margin(Margin::symmetric(4, 2)),
                                );
                                ui.end_row();
                                ui.label(
                                    RichText::new("Property").size(9.0).color(theme::TEXT_DIM),
                                );
                                ui.add(
                                    TextEdit::singleline(&mut self.css_prop)
                                        .desired_width(210.0)
                                        .font(FontId::monospace(10.0))
                                        .margin(Margin::symmetric(4, 2)),
                                );
                                ui.end_row();
                                ui.label(RichText::new("Value").size(9.0).color(theme::TEXT_DIM));
                                ui.add(
                                    TextEdit::singleline(&mut self.css_value)
                                        .desired_width(210.0)
                                        .font(FontId::monospace(10.0))
                                        .margin(Margin::symmetric(4, 2)),
                                );
                                ui.end_row();
                            });
                        if ui.button("Apply CSS").clicked() {
                            self.apply_css();
                        }

                        if !matched.is_empty() {
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new("MATCHED DECLARATIONS")
                                    .size(8.8)
                                    .color(theme::TEXT_DIM),
                            );
                            for (prop, value) in matched.iter().take(8) {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!("{prop}:"))
                                            .monospace()
                                            .size(9.2)
                                            .color(theme::SYN_PROP),
                                    );
                                    ui.label(
                                        RichText::new(value)
                                            .monospace()
                                            .size(9.2)
                                            .color(theme::SYN_VALUE),
                                    );
                                });
                            }
                        }
                        ui.add_space(10.0);
                    });
            });

        if let Some(id) = pick_ap {
            self.select_node(id, true);
        }
    }

    // ---------------------------------------------------------- CSS designer

    fn css_designer_panel(&mut self, ui: &mut Ui) {
        ScrollArea::vertical()
            .id_salt("dw_css_designer_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let composite = self.composite_css();
                let all_rules = dw_engine::api_css_rules_all(&composite);
                let breakpoints = dw_engine::api_css_media_list(&composite);
                css_group_header(ui, "Sources");
                let sources: Vec<(PathBuf, String)> = self
                    .files
                    .iter()
                    .filter(|f| !f.dir && f.kind == 1)
                    .map(|f| (f.path.clone(), f.name.clone()))
                    .collect();
                if sources.is_empty() {
                    ui.horizontal(|ui| {
                        ui.add_space(12.0);
                        ui.label(
                            RichText::new("No stylesheet attached to this document.")
                                .size(8.5)
                                .color(theme::TEXT_FAINT),
                        );
                    });
                } else {
                    for (_, name) in &sources {
                        ui.horizontal(|ui| {
                            ui.add_space(10.0);
                            ui.label(
                                RichText::new(format!("▤  {name}"))
                                    .size(9.0)
                                    .monospace()
                                    .color(theme::TEXT),
                            );
                        });
                    }
                }
                ui.add_space(6.0);
                ui.vertical_centered(|ui| {
                    if ui
                        .add(
                            egui::Button::new(RichText::new("+ Add a new CSS source").size(8.5))
                                .min_size(Vec2::new(
                                    (ui.available_width() - 30.0).max(120.0),
                                    24.0,
                                )),
                        )
                        .clicked()
                    {
                        self.d = crate::DialogBufs::default();
                        self.d.new_doc_kind = 2;
                        self.d.new_doc_name = "styles.css".into();
                        self.d.new_doc_title = "Stylesheet".into();
                        self.dialog = crate::Dialog::NewDocument;
                    }
                });

                css_group_header(ui, "@Media");
                ui.horizontal(|ui| {
                    ui.add_space(10.0);
                    let total: usize = breakpoints.iter().map(|(_, n)| n).sum();
                    let active = self.css_media_filter.is_none();
                    if ui
                        .selectable_label(
                            active,
                            RichText::new(format!("All media ({total})")).size(8.8),
                        )
                        .on_hover_text("Show rules from every breakpoint")
                        .clicked()
                    {
                        self.css_media_filter = None;
                    }
                });
                for (cond, count) in &breakpoints {
                    let active = self.css_media_filter.as_deref() == Some(cond.as_str());
                    ui.horizontal(|ui| {
                        ui.add_space(6.0);
                        if ui
                            .selectable_label(
                                active,
                                RichText::new(format!("◫  @media {cond}"))
                                    .monospace()
                                    .size(8.6),
                            )
                            .on_hover_text("Show only the rules inside this breakpoint")
                            .clicked()
                        {
                            self.css_media_filter = if active { None } else { Some(cond.clone()) };
                        }
                        ui.label(
                            RichText::new(format!("({count})"))
                                .size(8.2)
                                .color(theme::TEXT_FAINT),
                        );
                    });
                }
                ui.horizontal(|ui| {
                    ui.add_space(10.0);
                    if ui
                        .small_button(RichText::new("+ Media").size(8.2))
                        .on_hover_text("Choose a breakpoint to write new rules into")
                        .clicked()
                    {
                        self.css_media_input_open = !self.css_media_input_open;
                    }
                    if breakpoints.is_empty() && !self.css_media_input_open {
                        ui.label(
                            RichText::new("No breakpoints yet — add one, then Apply CSS.")
                                .size(8.2)
                                .color(theme::TEXT_FAINT),
                        );
                    }
                });
                if self.css_media_input_open {
                    ui.horizontal(|ui| {
                        ui.add_space(10.0);
                        let width = (ui.available_width() - 58.0).max(90.0);
                        ui.add(
                            TextEdit::singleline(&mut self.css_media_input)
                                .hint_text("max-width: 720px")
                                .desired_width(width)
                                .font(FontId::monospace(8.6))
                                .margin(Margin::symmetric(4, 2)),
                        );
                        if ui.small_button(RichText::new("Use").size(8.2)).clicked() {
                            let cond = self.css_media_input.trim().trim_start_matches('@').to_string();
                            let cond = cond
                                .strip_prefix("media")
                                .map(str::trim)
                                .unwrap_or(&cond)
                                .to_string();
                            if cond.is_empty() {
                                self.toast("Type a condition, such as max-width: 720px");
                            } else {
                                self.css_media_target = cond.clone();
                                self.css_media_filter = Some(cond.clone());
                                self.css_media_input_open = false;
                                self.toast(format!("Apply CSS now writes into @media {cond}"));
                            }
                        }
                    });
                }

                css_group_header(ui, "Selectors");
                ui.horizontal(|ui| {
                    ui.add_space(6.0);
                    let search = egui::TextEdit::singleline(&mut self.css_filter)
                        .hint_text("Filter CSS Rules")
                        .desired_width((ui.available_width() - 78.0).max(80.0))
                        .font(FontId::proportional(9.0))
                        .margin(Margin::symmetric(5, 3));
                    ui.add(search);
                    if ui.button(RichText::new("+ Rule").size(8.5)).clicked() {
                        let sel = self.css_sel.trim().to_string();
                        self.d.rule_sel = sel;
                        self.d.rule_prop = "color".into();
                        self.d.rule_value = "#e8e6df".into();
                        self.dialog = crate::Dialog::NewCssRule;
                    }
                });
                let rules = dw_engine::api_css_rules(&self.composite_css());
                let selection = self.selected;
                let show_all = !self.css_filter_current;
                let dom_len = self.dom.len();
                let needle = self.css_filter.trim().to_lowercase();
                let filtered: Vec<usize> = rules
                    .iter()
                    .enumerate()
                    .filter(|(_, rule)| {
                        if show_all {
                            return true;
                        }
                        match selection {
                            Some(id) if id < dom_len => {
                                preview::selector_matches(&self.dom, id, &rule.selector)
                            }
                            _ => true,
                        }
                    })
                    .filter(|(_, rule)| {
                        needle.is_empty() || rule.selector.to_lowercase().contains(&needle)
                    })
                    .map(|(i, _)| i)
                    .collect();
                ScrollArea::vertical()
                    .id_salt("dw_rules_scroll")
                    .max_height(110.0)
                    .show(ui, |ui| {
                        if filtered.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                ui.add_space(12.0);
                                ui.label(
                                    RichText::new("No selectors match the current filter.")
                                        .size(8.5)
                                        .color(theme::TEXT_FAINT),
                                );
                            });
                        }
                        for i in filtered {
                            let rule = &rules[i];
                            let sel = rule.selector.trim().to_string();
                            let count = rule.decls.len();
                            let active = self.css_rule_sel == Some(i);
                            let label = RichText::new(format!("{sel}   ({count})"))
                                .monospace()
                                .size(9.0);
                            if ui.selectable_label(active, label).clicked() {
                                self.css_rule_sel = if active { None } else { Some(i) };
                            }
                        }
                    });

                css_group_header(ui, "Properties");
                let summary = self.resolved_selection_styles();
                if summary.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        ui.add_space(12.0);
                        ui.label(
                            RichText::new("All Mode: Lists rules for entire document")
                                .size(8.5)
                                .color(theme::TEXT_FAINT),
                        );
                    });
                } else {
                    ui.horizontal(|ui| {
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new("Summary for selection")
                                .size(8.5)
                                .color(theme::TEXT_DIM),
                        );
                    });
                    egui::Grid::new("dw_summary_grid")
                        .num_columns(2)
                        .spacing([8.0, 2.0])
                        .show(ui, |ui| {
                            for key in [
                                "color",
                                "background-color",
                                "font-family",
                                "font-size",
                                "line-height",
                                "margin",
                                "padding",
                            ] {
                                if let Some(v) = summary.get(key) {
                                    ui.label(
                                        RichText::new(key)
                                            .size(8.3)
                                            .color(theme::SYN_PROP)
                                            .monospace(),
                                    );
                                    ui.label(
                                        RichText::new(v).size(8.3).color(theme::TEXT).monospace(),
                                    );
                                    ui.end_row();
                                }
                            }
                        });
                }
                if let Some(i) = self.css_rule_sel {
                    if let Some(rule) = rules.get(i) {
                        ui.add_space(3.0);
                        ui.horizontal(|ui| {
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new(format!("Properties for {}", rule.selector.trim()))
                                    .size(8.5)
                                    .color(theme::TEXT_DIM),
                            );
                        });
                        for (prop, value) in &rule.decls {
                            ui.horizontal(|ui| {
                                ui.add_space(10.0);
                                ui.label(
                                    RichText::new(prop)
                                        .monospace()
                                        .size(8.3)
                                        .color(theme::SYN_PROP),
                                );
                                ui.label(
                                    RichText::new(value)
                                        .monospace()
                                        .size(8.3)
                                        .color(theme::SYN_VALUE),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui.small_button("Edit").clicked() {
                                        self.d.rule_sel = rule.selector.trim().to_string();
                                        self.d.rule_prop = prop.clone();
                                        self.d.rule_value = value.clone();
                                        self.dialog = crate::Dialog::NewCssRule;
                                    }
                                });
                            });
                        }
                    }
                }
                // Visual layout inspector: display, flex and grid controls that
                // write the same inline declarations the sheet's mock-up shows.
                ui.add_space(4.0);
                css_group_header(ui, "Layout — Display");
                let display_now = summary.get("display").cloned().unwrap_or_default();
                ui.horizontal_wrapped(|ui| {
                    ui.add_space(8.0);
                    for (label, value) in [
                        ("block", "block"),
                        ("inline", "inline"),
                        ("flex", "flex"),
                        ("grid", "grid"),
                        ("none", "none"),
                    ] {
                        let active = display_now.eq_ignore_ascii_case(value);
                        if ui
                            .selectable_label(active, RichText::new(label).size(8.4))
                            .clicked()
                        {
                            self.apply_inline_style("display", value);
                        }
                    }
                });
                if display_now.contains("flex") {
                    ui.horizontal_wrapped(|ui| {
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new("Direction")
                                .size(8.2)
                                .color(theme::TEXT_FAINT),
                        );
                        for (label, value) in [
                            ("row", "row"),
                            ("row-rev", "row-reverse"),
                            ("column", "column"),
                            ("col-rev", "column-reverse"),
                        ] {
                            let active = summary
                                .get("flex-direction")
                                .map(|v| v.eq_ignore_ascii_case(value))
                                .unwrap_or(false);
                            if ui
                                .selectable_label(active, RichText::new(label).size(8.2))
                                .clicked()
                            {
                                self.apply_inline_style("flex-direction", value);
                            }
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.add_space(8.0);
                        ui.label(RichText::new("Wrap").size(8.2).color(theme::TEXT_FAINT));
                        for (label, value) in [("nowrap", "nowrap"), ("wrap", "wrap")] {
                            let active = summary
                                .get("flex-wrap")
                                .map(|v| v.eq_ignore_ascii_case(value))
                                .unwrap_or(false);
                            if ui
                                .selectable_label(active, RichText::new(label).size(8.2))
                                .clicked()
                            {
                                self.apply_inline_style("flex-wrap", value);
                            }
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.add_space(8.0);
                        ui.label(RichText::new("Justify").size(8.2).color(theme::TEXT_FAINT));
                        for (label, value) in [
                            ("start", "flex-start"),
                            ("centre", "center"),
                            ("end", "flex-end"),
                            ("between", "space-between"),
                            ("around", "space-around"),
                        ] {
                            let active = summary
                                .get("justify-content")
                                .map(|v| v.eq_ignore_ascii_case(value))
                                .unwrap_or(false);
                            if ui
                                .selectable_label(active, RichText::new(label).size(8.2))
                                .clicked()
                            {
                                self.apply_inline_style("justify-content", value);
                            }
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.add_space(8.0);
                        ui.label(RichText::new("Align").size(8.2).color(theme::TEXT_FAINT));
                        for (label, value) in [
                            ("start", "flex-start"),
                            ("centre", "center"),
                            ("end", "flex-end"),
                            ("stretch", "stretch"),
                        ] {
                            let active = summary
                                .get("align-items")
                                .map(|v| v.eq_ignore_ascii_case(value))
                                .unwrap_or(false);
                            if ui
                                .selectable_label(active, RichText::new(label).size(8.2))
                                .clicked()
                            {
                                self.apply_inline_style("align-items", value);
                            }
                        }
                    });
                }
                if display_now.contains("grid") {
                    ui.horizontal_wrapped(|ui| {
                        ui.add_space(8.0);
                        ui.label(RichText::new("Columns").size(8.2).color(theme::TEXT_FAINT));
                        for (label, value) in [
                            ("1", "1fr"),
                            ("2", "repeat(2, 1fr)"),
                            ("3", "repeat(3, 1fr)"),
                            ("4", "repeat(4, 1fr)"),
                            ("auto-fit", "repeat(auto-fit, minmax(220px, 1fr))"),
                        ] {
                            let active = summary
                                .get("grid-template-columns")
                                .map(|v| v.eq_ignore_ascii_case(value))
                                .unwrap_or(false);
                            if ui
                                .selectable_label(active, RichText::new(label).size(8.2))
                                .clicked()
                            {
                                self.apply_inline_style("grid-template-columns", value);
                            }
                        }
                    });
                }
                ui.horizontal_wrapped(|ui| {
                    ui.add_space(8.0);
                    ui.label(RichText::new("Gap").size(8.2).color(theme::TEXT_FAINT));
                    for value in ["0", "8px", "12px", "16px", "24px", "32px"] {
                        let active = summary
                            .get("gap")
                            .map(|v| v.eq_ignore_ascii_case(value))
                            .unwrap_or(false);
                        if ui
                            .selectable_label(active, RichText::new(value).size(8.2))
                            .clicked()
                        {
                            self.apply_inline_style("gap", value);
                        }
                    }
                });

                css_group_header(ui, "Type & Effects");
                ui.horizontal_wrapped(|ui| {
                    ui.add_space(8.0);
                    ui.label(RichText::new("Size").size(8.2).color(theme::TEXT_FAINT));
                    for value in ["12px", "14px", "16px", "18px", "24px", "32px"] {
                        let active = summary
                            .get("font-size")
                            .map(|v| v.eq_ignore_ascii_case(value))
                            .unwrap_or(false);
                        if ui
                            .selectable_label(
                                active,
                                RichText::new(value.trim_end_matches("px")).size(8.2),
                            )
                            .clicked()
                        {
                            self.apply_inline_style("font-size", value);
                        }
                    }
                    ui.add_space(4.0);
                    ui.label(RichText::new("Weight").size(8.2).color(theme::TEXT_FAINT));
                    for value in ["400", "600", "700"] {
                        let active = summary
                            .get("font-weight")
                            .map(|v| v == value)
                            .unwrap_or(false);
                        if ui
                            .selectable_label(active, RichText::new(value).size(8.2))
                            .clicked()
                        {
                            self.apply_inline_style("font-weight", value);
                        }
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("Line height")
                            .size(8.2)
                            .color(theme::TEXT_FAINT),
                    );
                    for value in ["1.2", "1.5", "1.8"] {
                        let active = summary
                            .get("line-height")
                            .map(|v| v == value)
                            .unwrap_or(false);
                        if ui
                            .selectable_label(active, RichText::new(value).size(8.2))
                            .clicked()
                        {
                            self.apply_inline_style("line-height", value);
                        }
                    }
                    ui.add_space(4.0);
                    ui.label(RichText::new("Align").size(8.2).color(theme::TEXT_FAINT));
                    for (label, value) in
                        [("left", "left"), ("centre", "center"), ("right", "right")]
                    {
                        let active = summary
                            .get("text-align")
                            .map(|v| v.eq_ignore_ascii_case(value))
                            .unwrap_or(false);
                        if ui
                            .selectable_label(active, RichText::new(label).size(8.2))
                            .clicked()
                        {
                            self.apply_inline_style("text-align", value);
                        }
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.add_space(8.0);
                    ui.label(RichText::new("Corners").size(8.2).color(theme::TEXT_FAINT));
                    for value in ["0", "4px", "8px", "14px", "24px"] {
                        let active = summary
                            .get("border-radius")
                            .map(|v| v.eq_ignore_ascii_case(value))
                            .unwrap_or(false);
                        if ui
                            .selectable_label(
                                active,
                                RichText::new(value.trim_end_matches("px")).size(8.2),
                            )
                            .clicked()
                        {
                            self.apply_inline_style("border-radius", value);
                        }
                    }
                    ui.add_space(4.0);
                    ui.label(RichText::new("Shadow").size(8.2).color(theme::TEXT_FAINT));
                    for (label, value) in [
                        ("none", "none"),
                        ("soft", "0 6px 18px rgba(0,0,0,0.12)"),
                        ("lifted", "0 12px 32px rgba(0,0,0,0.22)"),
                    ] {
                        let active = summary
                            .get("box-shadow")
                            .map(|v| v.eq_ignore_ascii_case(value))
                            .unwrap_or(false);
                        if ui
                            .selectable_label(active, RichText::new(label).size(8.2))
                            .clicked()
                        {
                            self.apply_inline_style("box-shadow", value);
                        }
                    }
                });
                ui.add_space(4.0);
                ui.separator();
                // Quick insert: the handful of declarations a hand-built page
                // reaches for most often, written straight into the selected
                // element's inline style through the same sync path as the
                // inspector, so the canvas and the source stay in step.
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    ui.menu_button(RichText::new("Quick insert ▾").size(8.5), |ui| {
                        ui.set_min_width(210.0);
                        const QUICK: [(&str, &str, &str); 9] = [
                            ("Display flex", "display", "flex"),
                            ("Centre horizontally", "justify-content", "center"),
                            ("Centre vertically", "align-items", "center"),
                            ("Gap 16px", "gap", "16px"),
                            ("Padding 24px", "padding", "24px"),
                            ("Centre the box", "margin", "0 auto"),
                            ("Rounded corners", "border-radius", "8px"),
                            ("Soft shadow", "box-shadow", "0 8px 24px rgba(0,0,0,0.18)"),
                            ("No underline", "text-decoration", "none"),
                        ];
                        for (label, prop, value) in QUICK {
                            if ui
                                .button(format!("{label}"))
                                .on_hover_text(format!("{prop}: {value}"))
                                .clicked()
                            {
                                self.apply_inline_style(prop, value);
                                ui.close();
                            }
                        }
                    })
                    .response
                    .on_hover_text("Insert a common CSS declaration into the selected element");
                    ui.label(
                        RichText::new("writes an inline style on the selection")
                            .size(8.0)
                            .color(theme::TEXT_FAINT),
                    );
                });
                ui.add_space(3.0);
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    ui.label(RichText::new("CSS RULE").size(8.5).color(theme::TEXT_DIM));
                });
                egui::Grid::new("dw_css_grid")
                    .num_columns(2)
                    .spacing([6.0, 4.0])
                    .show(ui, |ui| {
                        ui.label(RichText::new("Selector").size(8.5).color(theme::TEXT_DIM));
                        ui.add(
                            TextEdit::singleline(&mut self.css_sel)
                                .desired_width(190.0)
                                .font(FontId::monospace(9.5))
                                .margin(Margin::symmetric(4, 2)),
                        );
                        ui.end_row();
                        ui.label(RichText::new("Property").size(8.5).color(theme::TEXT_DIM));
                        ui.add(
                            TextEdit::singleline(&mut self.css_prop)
                                .desired_width(190.0)
                                .font(FontId::monospace(9.5))
                                .margin(Margin::symmetric(4, 2)),
                        );
                        ui.end_row();
                        ui.label(RichText::new("Value").size(8.5).color(theme::TEXT_DIM));
                        ui.add(
                            TextEdit::singleline(&mut self.css_value)
                                .desired_width(190.0)
                                .font(FontId::monospace(9.5))
                                .margin(Margin::symmetric(4, 2)),
                        );
                        ui.end_row();
                    });
                if ui.button(RichText::new("Apply CSS").size(8.5)).clicked() {
                    self.apply_css();
                }
                ui.add_space(3.0);
                ui.horizontal_wrapped(|ui| {
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("MOBILE-FIRST")
                            .size(8.0)
                            .color(theme::TEXT_DIM),
                    );
                    for (label, min) in [("≥640", "640px"), ("≥768", "768px"), ("≥1024", "1024px")]
                    {
                        if ui
                            .small_button(RichText::new(label).size(8.0))
                            .on_hover_text(
                                "Add this property inside a min-width media query (mobile-first)",
                            )
                            .clicked()
                        {
                            self.apply_css_media(min);
                        }
                    }
                });
                ui.add_space(8.0);
            });
    }

    fn resolved_selection_styles(&self) -> std::collections::HashMap<String, String> {
        use std::collections::HashMap;
        let mut out: HashMap<String, String> = HashMap::new();
        let Some(id) = self.selected else {
            return out;
        };
        let Some(node) = self.dom.get(id) else {
            return out;
        };
        let css = self.composite_css();
        let mut all: Vec<(String, String)> = Vec::new();
        all.extend(dw_engine::api_css_props(&css, &node.tag));
        for class in attr(node, "class").unwrap_or_default().split_whitespace() {
            all.extend(dw_engine::api_css_props(&css, &format!(".{class}")));
        }
        if let Some(v) = attr(node, "id") {
            all.extend(dw_engine::api_css_props(&css, &format!("#{v}")));
        }
        all.extend(dw_engine::api_inline_style(node));
        for (prop, value) in all {
            out.insert(prop.to_ascii_lowercase(), value);
        }
        out
    }

    // ---------------------------------------------------------- snippets

    /// SNIPPETS tab: reusable blocks that insert straight into the current
    /// document at the caret.
    fn snippets_panel(&mut self, ui: &mut Ui) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.label(RichText::new("Snippets").size(9.5).color(theme::TEXT_DIM));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(8.0);
                if ui
                    .add(egui::Button::new(RichText::new("+ New").size(8.5)).frame(false))
                    .on_hover_text("Save the selection as a snippet")
                    .clicked()
                {
                    self.open_snippet_dialog(None);
                }
            });
        });
        ui.add_space(3.0);
        // Column captions, matching the reference snippet library: the name on
        // the left and the Trigger Key on the right.
        ui.horizontal(|ui| {
            ui.add_space(9.0);
            ui.label(RichText::new("Name").size(8.0).color(theme::TEXT_FAINT));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(8.0);
                ui.label(
                    RichText::new("Trigger Key")
                        .size(8.0)
                        .color(theme::TEXT_FAINT),
                );
            });
        });
        let (line, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
        ui.painter().rect_filled(line, 0, theme::BORDER);
        ui.add_space(2.0);
        let saved: Vec<(String, String, String)> = self
            .snippets
            .items
            .iter()
            .map(|s| (s.name.clone(), s.trigger.clone(), s.summary()))
            .collect();
        ScrollArea::vertical()
            .id_salt("dw_snippets_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(9.0);
                    ui.label(
                        RichText::new("MY SNIPPETS")
                            .size(8.0)
                            .color(theme::TEXT_FAINT),
                    );
                });
                if saved.is_empty() {
                    ui.horizontal(|ui| {
                        ui.add_space(9.0);
                        ui.label(
                            RichText::new("Select code in the page, then choose + New.")
                                .size(8.5)
                                .color(theme::TEXT_FAINT),
                        );
                    });
                }
                for (i, (name, trigger, summary)) in saved.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.add_space(6.0);
                        let row = ui
                            .add(
                                egui::Button::new(RichText::new(name).size(9.0))
                                    .frame(false)
                                    .min_size(Vec2::new(104.0, 18.0)),
                            )
                            .on_hover_text(format!("{summary}\nClick to insert"));
                        if row.clicked() {
                            self.insert_user_snippet(i);
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add_space(6.0);
                            if ui
                                .add(
                                    egui::Button::new(RichText::new("Edit").size(8.0))
                                        .frame(false),
                                )
                                .on_hover_text("Rename or change the code")
                                .clicked()
                            {
                                self.open_snippet_dialog(Some(i));
                            }
                            if !trigger.trim().is_empty() {
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new(trigger.trim())
                                        .monospace()
                                        .size(8.5)
                                        .color(theme::TEXT_FAINT),
                                );
                            }
                        });
                    });
                }
                ui.add_space(6.0);
                for (group, items) in [
                    (
                        "HTML",
                        &[
                            "Header",
                            "Navigation",
                            "Section",
                            "Article",
                            "Aside",
                            "Footer",
                        ][..],
                    ),
                    (
                        "TEXT",
                        &["Heading", "Paragraph", "List", "Link", "Comment"][..],
                    ),
                    ("MEDIA", &["Image", "Figure"][..]),
                    ("FORMS", &["Form", "Input", "Button", "Select"][..]),
                ] {
                    ui.horizontal(|ui| {
                        ui.add_space(9.0);
                        ui.label(
                            RichText::new(format!("{}_SNIPPETS", group))
                                .size(8.0)
                                .color(theme::TEXT_FAINT),
                        );
                    });
                    egui::Grid::new(("dw_snippet_grid", group))
                        .num_columns(2)
                        .spacing([4.0, 4.0])
                        .show(ui, |ui| {
                            for (i, label) in items.iter().enumerate() {
                                if ui
                                    .add(
                                        egui::Button::new(RichText::new(*label).size(8.8))
                                            .min_size(Vec2::new(90.0, 22.0)),
                                    )
                                    .on_hover_text("Insert at the caret")
                                    .clicked()
                                {
                                    self.insert_snippet(label);
                                }
                                if i % 2 == 1 {
                                    ui.end_row();
                                }
                            }
                        });
                    ui.add_space(6.0);
                }
            });
    }

    // ---------------------------------------------------------- AP elements

    fn ap_elements_panel(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Absolutely Positioned Elements")
                    .size(9.5)
                    .color(theme::TEXT_DIM),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button(RichText::new("+ AP Div").size(9.0)).clicked() {
                    self.new_ap_div();
                }
            });
        });
        let ap_list = self.ap_cache.clone();
        if ap_list.is_empty() {
            ui.add_space(10.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new("No absolutely positioned elements yet.")
                        .size(10.0)
                        .color(theme::TEXT_FAINT),
                );
                ui.add_space(4.0);
                if ui
                    .add(
                        egui::Button::new(RichText::new("Create the first AP Div").size(10.0))
                            .min_size(Vec2::new(170.0, 24.0)),
                    )
                    .clicked()
                {
                    self.new_ap_div();
                }
            });
            return;
        }
        ScrollArea::vertical()
            .id_salt("dw_ap_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (id, name, left, top) in ap_list.iter() {
                    let id = *id;
                    let selected_ap = self.selected == Some(id);
                    ui.horizontal(|ui| {
                        // Visibility eye toggle.
                        let inline = self
                            .dom
                            .get(id)
                            .map(dw_engine::api_inline_style)
                            .unwrap_or_default();
                        let hidden = inline
                            .iter()
                            .find(|(p, _)| p.eq_ignore_ascii_case("visibility"))
                            .map(|(_, v)| v.eq_ignore_ascii_case("hidden"))
                            .unwrap_or(false);
                        let (eye_rect, eye_resp) =
                            ui.allocate_exact_size(Vec2::new(18.0, 16.0), Sense::click());
                        let p = ui.painter();
                        p.circle_stroke(
                            eye_rect.center(),
                            5.0,
                            Stroke::new(
                                1.0,
                                if hidden {
                                    theme::TEXT_FAINT
                                } else {
                                    theme::TEXT
                                },
                            ),
                        );
                        p.circle_filled(
                            eye_rect.center(),
                            1.8,
                            if hidden {
                                theme::TEXT_FAINT
                            } else {
                                theme::TEXT
                            },
                        );
                        if hidden {
                            p.line_segment(
                                [
                                    eye_rect.min + Vec2::new(3.0, 3.0),
                                    eye_rect.max - Vec2::new(3.0, 3.0),
                                ],
                                Stroke::new(1.2, theme::TEXT_FAINT),
                            );
                        }
                        if eye_resp.clicked() {
                            let next = if hidden { "visible" } else { "hidden" };
                            let html =
                                dw_engine::api_style_set(&self.html_text(), id, "visibility", next);
                            self.set_html(html);
                            self.toast(if hidden {
                                "Element visible"
                            } else {
                                "Element hidden"
                            });
                            return;
                        }
                        if ui
                            .selectable_label(
                                selected_ap,
                                RichText::new(name).monospace().size(10.0),
                            )
                            .clicked()
                        {
                            self.select_node(id, true);
                        }
                        ui.label(
                            RichText::new(format!("{left}, {top}"))
                                .size(8.5)
                                .color(theme::TEXT_FAINT)
                                .monospace(),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let z = inline
                                .iter()
                                .find(|(p, _)| p.eq_ignore_ascii_case("z-index"))
                                .and_then(|(_, v)| v.trim().parse::<i32>().ok())
                                .unwrap_or(1);
                            if ui
                                .small_button("+")
                                .on_hover_text("Bring forward (z-index +1)")
                                .clicked()
                            {
                                let html = dw_engine::api_style_set(
                                    &self.html_text(),
                                    id,
                                    "z-index",
                                    &(z + 1).to_string(),
                                );
                                self.set_html(html);
                            }
                            ui.label(RichText::new(z.to_string()).monospace().size(9.0));
                            if ui
                                .small_button("-")
                                .on_hover_text("Send backward (z-index -1)")
                                .clicked()
                            {
                                let html = dw_engine::api_style_set(
                                    &self.html_text(),
                                    id,
                                    "z-index",
                                    &(z - 1).to_string(),
                                );
                                self.set_html(html);
                            }
                        });
                    });
                }
            });
    }

    // ---------------------------------------------------------- remote server

    fn remote_server_panel(&mut self, ui: &mut Ui) {
        let srv = self.ftp.active().clone();
        if !self.ftp.connected {
            ui.add_space(6.0);
            ui.label(
                RichText::new(format!("Server: {} ({})", srv.name, srv.protocol))
                    .size(9.5)
                    .color(theme::TEXT_DIM),
            );
            ui.label(
                RichText::new(format!("{} — not connected", srv.host))
                    .size(8.5)
                    .color(theme::TEXT_FAINT)
                    .monospace(),
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui
                    .button(RichText::new("Connect to Server…").size(9.5))
                    .clicked()
                {
                    self.dialog = crate::Dialog::ConnectServer;
                }
                if ui
                    .button(RichText::new("Define Servers…").size(9.5))
                    .clicked()
                {
                    self.dialog = crate::Dialog::DefineServers;
                }
            });
            if ui
                .button(RichText::new("Export site as ZIP…").size(9.0))
                .on_hover_text("Write a real archive of every page and asset")
                .clicked()
            {
                self.export_site_zip();
            }
            ui.add_space(4.0);
            ui.label(
                RichText::new("The connection is simulated — nothing leaves this computer.")
                    .size(8.0)
                    .color(theme::TEXT_FAINT),
            );
        } else {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("Connected to {}", srv.host))
                        .size(9.5)
                        .color(Color32::from_rgb(0x63, 0xc2, 0x55)),
                );
            });
            ScrollArea::vertical()
                .id_salt("dw_remote_mini")
                .max_height(120.0)
                .show(ui, |ui| {
                    if let Some(tree) = &self.ftp.remote_tree {
                        for (path, depth, node) in crate::dialogs::remote_rows(tree, "") {
                            let selected = self.ftp.selected_remote.contains(&path);
                            let icon = if node.dir { "/" } else { "-" };
                            ui.horizontal(|ui| {
                                ui.add_space(depth as f32 * 12.0);
                                if ui
                                    .selectable_label(
                                        selected,
                                        RichText::new(format!("{icon} {}", node.name))
                                            .monospace()
                                            .size(9.0),
                                    )
                                    .clicked()
                                {
                                    if selected {
                                        self.ftp.selected_remote.remove(&path);
                                    } else {
                                        self.ftp.selected_remote.insert(path);
                                    }
                                }
                            });
                        }
                    }
                });
            ui.horizontal(|ui| {
                if ui
                    .button(RichText::new("Open transfer window").size(9.0))
                    .clicked()
                {
                    self.dialog = crate::Dialog::ConnectServer;
                }
                if ui.button(RichText::new("Disconnect").size(9.0)).clicked() {
                    self.ftp.disconnect();
                }
            });
            if ui
                .button(RichText::new("Export site as ZIP…").size(9.0))
                .on_hover_text("Write a real archive of every page and asset")
                .clicked()
            {
                self.export_site_zip();
            }
        }
    }

    // ---------------------------------------------------------- assets

    fn assets_panel(&mut self, ui: &mut Ui) {
        let images: Vec<(PathBuf, String)> = self
            .files
            .iter()
            .filter(|f| !f.dir && f.kind == 4)
            .map(|f| (f.path.clone(), f.name.clone()))
            .collect();
        if images.is_empty() {
            ui.add_space(6.0);
            ui.label(
                RichText::new("No images in the site yet. Drop one in, or use an image insert.")
                    .size(9.0)
                    .color(theme::TEXT_FAINT),
            );
            return;
        }
        ScrollArea::vertical()
            .id_salt("dw_assets_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Grid::new("dw_assets_grid")
                    .num_columns(2)
                    .spacing([6.0, 6.0])
                    .show(ui, |ui| {
                        for (path, name) in &images {
                            ui.group(|ui| {
                                ui.vertical_centered(|ui| {
                                    let stem = path
                                        .file_stem()
                                        .map(|s| s.to_string_lossy().to_string())
                                        .unwrap_or_else(|| name.clone());
                                    let tex = self.assets_texture(ui.ctx(), path);
                                    if let Some(tex) = tex {
                                        ui.add(egui::Image::new(egui::ImageSource::Texture(
                                            egui::load::SizedTexture::new(
                                                tex.id(),
                                                vec2(96.0, 56.0),
                                            ),
                                        )));
                                    } else {
                                        let (rect, _) = ui.allocate_exact_size(
                                            Vec2::new(96.0, 56.0),
                                            Sense::hover(),
                                        );
                                        ui.painter().rect_filled(
                                            rect,
                                            2.0,
                                            Color32::from_rgb(0x33, 0x33, 0x33),
                                        );
                                        ui.painter().text(
                                            rect.center(),
                                            Align2::CENTER_CENTER,
                                            "image",
                                            FontId::proportional(10.0),
                                            theme::TEXT_FAINT,
                                        );
                                    }
                                    let label: String = name.chars().take(22).collect();
                                    ui.label(RichText::new(label).size(8.0).color(theme::TEXT_DIM));
                                    if ui.small_button("+ Insert").clicked() {
                                        let rel = pathdiff(path, &self.root)
                                            .unwrap_or_else(|| name.clone());
                                        let snippet = format!("<img src=\"{rel}\" alt=\"{stem}\">");
                                        self.insert_html(&snippet);
                                    }
                                });
                            });
                            ui.end_row();
                        }
                    });
            });
    }

    fn assets_texture(
        &mut self,
        ctx: &egui::Context,
        path: &std::path::Path,
    ) -> Option<egui::TextureHandle> {
        let key = path.display().to_string();
        if let Some(entry) = self.textures.get(&key) {
            return entry.clone();
        }
        let img = image::load_from_memory(&std::fs::read(path).ok()?).ok()?;
        let rgba = img.to_rgba8();
        let size = [rgba.width() as usize, rgba.height() as usize];
        let color = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
        let handle = ctx.load_texture(key.clone(), color, egui::TextureOptions::LINEAR);
        self.textures.insert(key, Some(handle.clone()));
        Some(handle)
    }

    // ---------------------------------------------------------- live / built

    fn compare_panel(&mut self, ui: &mut Ui) {
        let active = self.tabs.get(self.active).map(|t| (t.path.clone(), t.kind));
        let Some((path, kind)) = active else {
            ui.add_space(6.0);
            ui.label(
                RichText::new("Open an HTML page to compare its live and saved states.")
                    .size(9.0)
                    .color(theme::TEXT_FAINT),
            );
            return;
        };
        if kind != 0 {
            ui.add_space(6.0);
            ui.label(
                RichText::new("Open an HTML page to compare live vs built.")
                    .size(9.0)
                    .color(theme::TEXT_FAINT),
            );
            return;
        }
        let mtime = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        let saved = match &self.saved_html_cache {
            Some((p, text)) if p == &path && mtime.is_some() => Some(text.clone()),
            _ => std::fs::read_to_string(&path).ok(),
        };
        self.saved_html_cache = saved.map(|text| (path.clone(), text));
        let saved_html = self
            .saved_html_cache
            .as_ref()
            .map(|(_, t)| t.clone())
            .unwrap_or_default();
        let built_html = self
            .tabs
            .get(self.active)
            .map(|t| t.text.clone())
            .unwrap_or_default();
        let css = self.composite_css();

        ui.horizontal(|ui| {
            ui.label(
                RichText::new("LIVE (saved)")
                    .size(8.5)
                    .color(Color32::from_rgb(0x63, 0xc2, 0x55)),
            );
            ui.label(
                RichText::new("BEING BUILT (unsaved)")
                    .size(8.5)
                    .color(theme::ACCENT),
            );
        });
        let area = ui.available_rect_before_wrap();
        let half_w = (area.width() - 18.0) / 2.0;
        let mut textures = std::mem::take(&mut self.textures);
        let doc_path = Some(path.as_path());
        for (i, html) in [&saved_html, &built_html].iter().enumerate() {
            let rect = Rect::from_min_size(
                Pos2::new(area.min.x + i as f32 * (half_w + 9.0), area.min.y),
                Vec2::new(half_w, area.height().max(80.0)),
            );
            let mut no_drag = None;
            let mut no_resize = None;
            let _ = preview::show(
                ui,
                rect,
                html,
                &css,
                None,
                &mut no_drag,
                &mut no_resize,
                true,
                &self.root,
                doc_path,
                &mut textures,
                preview::PreviewOpts {
                    guides: &[],
                    user_zoom: 1.0,
                    viewport_w: None,
                    visual_aids: false,
                    layout_grid: false,
                    interactive: false,
                    live_mode: true,
                    snap_guides: false,
                    snap_grid: false,
                    guides_visible: false,
                    linked_generation: 0,
                },
            );
        }
        self.textures = textures;
    }
}

fn ruler_step(scale: f32) -> f32 {
    const STEPS: [f32; 12] = [
        1.0, 2.0, 5.0, 10.0, 25.0, 50.0, 100.0, 250.0, 500.0, 1000.0, 2500.0, 5000.0,
    ];
    for step in STEPS {
        if step * scale >= 42.0 {
            return step;
        }
    }
    10_000.0
}

fn parse_hex_color(s: &str) -> Color32 {
    let t = s.trim().trim_start_matches('#');
    let v = u32::from_str_radix(t, 16).unwrap_or(0x333333);
    match t.len() {
        3 => {
            let r = ((v >> 8) & 0xf) as u8;
            let g = ((v >> 4) & 0xf) as u8;
            let b = (v & 0xf) as u8;
            Color32::from_rgb((r << 4) | r, (g << 4) | g, (b << 4) | b)
        }
        6 => Color32::from_rgb(
            ((v >> 16) & 0xff) as u8,
            ((v >> 8) & 0xff) as u8,
            (v & 0xff) as u8,
        ),
        _ => Color32::from_rgb(
            ((v >> 24) & 0xff) as u8,
            ((v >> 16) & 0xff) as u8,
            ((v >> 8) & 0xff) as u8,
        ),
    }
}

fn pathdiff(path: &std::path::Path, root: &std::path::Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok()?;
    Some(rel.to_string_lossy().replace('\\', "/"))
}

fn section_header(ui: &mut Ui, title: &str, right: &str, open: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::click());
    let p = ui.painter();
    theme::vgrad(
        p,
        r,
        Color32::from_rgb(0x32, 0x35, 0x3a),
        Color32::from_rgb(0x28, 0x2a, 0x2f),
    );
    p.line_segment(
        [r.left_top(), r.right_top()],
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 14)),
    );
    p.line_segment(
        [r.left_bottom(), r.right_bottom()],
        Stroke::new(1.0, theme::BORDER),
    );
    if resp.hovered() {
        p.rect_filled(r, 0, Color32::from_rgba_unmultiplied(255, 255, 255, 10));
    }
    let c = Pos2::new(r.left() + 10.0, r.center().y);
    let tri = if open {
        vec![
            Pos2::new(c.x - 3.5, c.y - 2.0),
            Pos2::new(c.x + 3.5, c.y - 2.0),
            Pos2::new(c.x, c.y + 2.5),
        ]
    } else {
        vec![
            Pos2::new(c.x - 2.0, c.y - 3.5),
            Pos2::new(c.x + 2.5, c.y),
            Pos2::new(c.x - 2.0, c.y + 3.5),
        ]
    };
    p.add(egui::Shape::convex_polygon(
        tri,
        theme::TEXT_FAINT,
        Stroke::NONE,
    ));
    p.text(
        Pos2::new(r.left() + 20.0, r.center().y),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(9.5),
        theme::TEXT_DIM,
    );
    p.text(
        Pos2::new(r.right() - 10.0, r.center().y),
        Align2::RIGHT_CENTER,
        right,
        FontId::proportional(9.0),
        theme::TEXT_FAINT,
    );
    resp
}

/// A CSS Designer accordion heading: a minus sign and the group name on a
/// slightly raised 30px strip.
fn css_group_header(ui: &mut Ui, title: &str) {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::click());
    let p = ui.painter();
    theme::vgrad(
        p,
        r,
        Color32::from_rgb(0x34, 0x37, 0x3d),
        Color32::from_rgb(0x29, 0x2b, 0x30),
    );
    p.line_segment(
        [r.left_top(), r.right_top()],
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 16)),
    );
    p.line_segment(
        [r.left_bottom(), r.right_bottom()],
        Stroke::new(1.0, theme::BORDER),
    );
    if resp.hovered() {
        p.rect_filled(r, 0, Color32::from_rgba_unmultiplied(255, 255, 255, 10));
    }
    let c = Pos2::new(r.left() + 13.0, r.center().y);
    p.line_segment(
        [Pos2::new(c.x - 4.0, c.y), Pos2::new(c.x + 4.0, c.y)],
        Stroke::new(1.2, theme::TEXT_FAINT),
    );
    p.line_segment(
        [Pos2::new(c.x, c.y - 4.0), Pos2::new(c.x, c.y + 4.0)],
        Stroke::new(1.2, theme::TEXT_FAINT),
    );
    p.text(
        Pos2::new(r.left() + 30.0, r.center().y),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(10.0),
        theme::TEXT,
    );
}

fn file_color(kind: u8) -> Color32 {
    match kind {
        0 => Color32::from_rgb(0x7F, 0xB2, 0xC9),
        1 => Color32::from_rgb(0x4E, 0x8F, 0xE0),
        2 => Color32::from_rgb(0xD9, 0xB8, 0x3C),
        3 => theme::TEXT_FAINT,
        4 => Color32::from_rgb(0x6F, 0xC2, 0x8F),
        _ => Color32::from_rgb(0x9a, 0xc9, 0x8e),
    }
}

/// Badge colour chosen from the file extension first, so pages, styles,
/// scripts and server files each keep one recognisable hue.
fn file_tint(name: &str, kind: u8) -> Color32 {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "html" | "htm" | "xhtml" | "shtml" => Color32::from_rgb(0xE0, 0x7A, 0x45),
        "css" | "scss" | "less" => Color32::from_rgb(0x4E, 0x8F, 0xE0),
        "js" | "mjs" | "cjs" => Color32::from_rgb(0xD9, 0xB8, 0x3C),
        "php" | "php3" | "php4" | "php5" | "phtml" | "asp" | "aspx" | "jsp" | "cfm" => {
            Color32::from_rgb(0xA0, 0x7C, 0xD8)
        }
        "xml" | "json" | "txt" | "md" => Color32::from_rgb(0x8F, 0xB8, 0xA8),
        _ => file_color(kind),
    }
}

/// True for files the Files panel can show as a picture. SVG is included in
/// the type badge but not decoded here: it is a text format, so it keeps the
/// chip unless the raster loader understands it.
fn is_picture(name: &str) -> bool {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico"
    )
}

/// Decode one picture into a small texture for the Files panel. Files bigger
/// than a few megabytes keep the type badge so a huge photo never stalls a
/// frame, and a failed decode is remembered as `None` so it is not retried.
fn load_thumbnail(ctx: &Context, path: &std::path::Path) -> Option<egui::TextureHandle> {
    const MAX_BYTES: u64 = 6 * 1024 * 1024;
    let len = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    if len == 0 || len > MAX_BYTES {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let img = image::load_from_memory(&bytes).ok()?;
    let small = img.thumbnail(64, 64).to_rgba8();
    let size = [small.width() as usize, small.height() as usize];
    if size[0] == 0 || size[1] == 0 {
        return None;
    }
    let color = egui::ColorImage::from_rgba_unmultiplied(size, small.as_raw());
    Some(ctx.load_texture(
        format!("dw-thumb-{}", path.display()),
        color,
        egui::TextureOptions::LINEAR,
    ))
}

/// Short mark painted inside a Files-panel file glyph.
fn file_mark(name: &str) -> &'static str {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "html" | "htm" | "xhtml" => "</>",
        "css" => "#",
        "js" | "mjs" => "JS",
        "php" | "php3" | "php4" | "php5" | "phtml" => "PHP",
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "ico" | "svg" => "IMG",
        "json" => "{}",
        "txt" | "md" => "TXT",
        _ => "DOC",
    }
}
