//! The launch screen: a dark project hub for creating, importing and resuming
//! sites. It mirrors the browser workspace's welcome page, painted natively.
//!
//! Everything is drawn by egui so the window keeps the same dark chrome as the
//! editor. A click on a recent row opens that document in the editor; the three
//! large actions start a site, bring in a folder, or open a single file.

use std::path::PathBuf;

use eframe::egui::{
    self, Align, Align2, Color32, FontId, Id, Layout, Margin, Pos2, Rect, Response, RichText,
    ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2,
};

use crate::{App, Screen, Starter, WelcomeTab, theme};

const TEXT: Color32 = Color32::from_rgb(0xdc, 0xdc, 0xdc);
const TEXT_SOFT: Color32 = Color32::from_rgb(0xa7, 0xa7, 0xa7);
const TEXT_FAINT: Color32 = Color32::from_rgb(0x7c, 0x7c, 0x7c);
const CARD: Color32 = Color32::from_rgb(0x26, 0x26, 0x26);
const LINE: Color32 = Color32::from_rgb(0x38, 0x38, 0x38);
const ACTIVE_ROW: Color32 = Color32::from_rgb(0x2c, 0x2c, 0x2c);
const MAGENTA: Color32 = Color32::from_rgb(0xb4, 0x3a, 0x8c);

/// Column start positions for the Recent table, measured from the row's right
/// edge. Wide panes keep the reference spacing; narrow panes squeeze the
/// columns proportionally so the date never lands on top of a file name.
fn recent_columns(rect: Rect) -> (f32, f32, f32) {
    let w = rect.width();
    if w >= 820.0 {
        (
            rect.right() - 556.0,
            rect.right() - 296.0,
            rect.right() - 157.0,
        )
    } else {
        (
            rect.right() - (w * 0.46).max(150.0),
            rect.right() - (w * 0.24).max(86.0),
            rect.right() - (w * 0.10).max(40.0),
        )
    }
}

/// Shorten a label with an ellipsis so it stays inside its column.
fn fit_label(ui: &Ui, text: &str, size: f32, max_w: f32) -> String {
    let measure = |s: &str| -> f32 {
        ui.fonts_mut(|f| {
            f.layout_no_wrap(s.to_string(), FontId::proportional(size), Color32::WHITE)
                .size()
                .x
        })
    };
    if measure(text) <= max_w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let keep = chars.len().min(64);
    for cut in (1..keep).rev() {
        let mut candidate: String = chars[..cut].iter().collect();
        candidate.push('…');
        if measure(&candidate) <= max_w {
            return candidate;
        }
    }
    "…".to_string()
}

impl App {
    pub fn welcome_screen(&mut self, ui: &mut Ui) {
        self.welcome_main(ui);
    }

    /// The wide brand strip that sits above the home page: the green stag
    /// badge on the left and the recent-files search on the right.
    pub fn welcome_header(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect();
        let p = ui.painter().clone();
        theme::vgrad(
            &p,
            rect,
            Color32::from_rgb(0x23, 0x25, 0x2a),
            theme::WELCOME_BG,
        );
        p.line_segment(
            [rect.left_bottom(), rect.right_bottom()],
            Stroke::new(1.0, Color32::from_rgb(0x2c, 0x2f, 0x35)),
        );
        p.line_segment(
            [
                Pos2::new(rect.left(), rect.bottom() + 1.0),
                Pos2::new(rect.right(), rect.bottom() + 1.0),
            ],
            Stroke::new(1.0, Color32::from_black_alpha(70)),
        );
        // A tight halo behind the brand mark. A wide, faint pool read as an
        // empty card in the header, so it now hugs the badge instead.
        let glow = Pos2::new(rect.left() + 30.0, rect.top() + 70.0);
        p.circle_filled(
            glow,
            30.0,
            Color32::from_rgba_unmultiplied(0x4b, 0x8f, 0xce, 6),
        );
        p.circle_filled(
            glow,
            22.0,
            Color32::from_rgba_unmultiplied(0x63, 0xa6, 0x74, 7),
        );

        let mark = Rect::from_min_size(
            Pos2::new(rect.left() + 12.0, rect.top() + 52.0),
            Vec2::splat(36.0),
        );
        theme::brand_mark(&p, mark, 7.0, 19.0, self.logo.as_ref());
        let mark_resp = ui.interact(mark, Id::new("wc_home_mark"), Sense::click());
        if mark_resp.clicked() {
            self.screen = Screen::Welcome;
            self.welcome_tab = WelcomeTab::Recent;
        }
        mark_resp.on_hover_text("WebCraft home");

        // Search glyph at the far right of the strip.
        let srect = Rect::from_center_size(
            Pos2::new(rect.right() - 34.0, rect.top() + 66.0),
            Vec2::splat(22.0),
        );
        let sr = ui.interact(srect, Id::new("wc_home_search"), Sense::click());
        if sr.hovered() {
            p.rect_filled(srect, 3, Color32::from_gray(0x29));
        }
        let c = srect.center();
        p.circle_stroke(
            Pos2::new(c.x - 1.5, c.y - 1.5),
            6.0,
            Stroke::new(1.3, TEXT_SOFT),
        );
        p.line_segment(
            [
                Pos2::new(c.x + 3.0, c.y + 3.0),
                Pos2::new(c.x + 8.0, c.y + 8.0),
            ],
            Stroke::new(1.3, TEXT_SOFT),
        );
        if sr.clicked() {
            self.welcome_tab = WelcomeTab::Recent;
        }
        sr.on_hover_text("Search recent files");
    }

    pub fn welcome_sidebar(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect();
        theme::vgrad(
            ui.painter(),
            rect,
            Color32::from_rgb(0x1c, 0x1e, 0x22),
            theme::WELCOME_SIDE,
        );
        ui.painter().line_segment(
            [rect.right_top(), rect.right_bottom()],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 18)),
        );
        ui.painter().line_segment(
            [
                Pos2::new(rect.right() + 1.0, rect.top()),
                Pos2::new(rect.right() + 1.0, rect.bottom()),
            ],
            Stroke::new(1.0, Color32::from_black_alpha(80)),
        );

        // Collapse handle at the top of the rail, as in the reference.
        ui.painter().text(
            Pos2::new(rect.right() - 16.0, rect.top() + 18.0),
            Align2::CENTER_CENTER,
            "‹",
            FontId::proportional(13.0),
            TEXT_FAINT,
        );

        let pad = 14.0;
        let width = rect.width() - pad * 2.0;
        let mut y = rect.top() + 35.0;
        let mut go: Option<WelcomeTab> = None;

        let row = |ui: &mut Ui, y: &mut f32, label: &str, active: bool| -> Response {
            let r = Rect::from_min_size(Pos2::new(rect.left() + pad, *y), Vec2::new(width, 30.0));
            let resp = ui.interact(r, Id::new(("wc_side", label, *y as i32)), Sense::click());
            if active {
                theme::raised(
                    ui.painter(),
                    r,
                    5,
                    Color32::from_rgb(0x2a, 0x2d, 0x32),
                    Color32::from_rgb(0x13, 0x15, 0x18),
                    60,
                );
                ui.painter().rect_filled(
                    Rect::from_min_size(
                        Pos2::new(r.left(), r.top() + 6.0),
                        Vec2::new(2.0, r.height() - 12.0),
                    ),
                    1,
                    Color32::from_rgb(0x69, 0x74, 0x84),
                );
            } else if resp.hovered() {
                theme::raised(
                    ui.painter(),
                    r,
                    5,
                    Color32::from_rgb(0x22, 0x24, 0x28),
                    Color32::from_rgb(0x13, 0x15, 0x18),
                    40,
                );
            }
            ui.painter().text(
                Pos2::new(r.left() + 11.0, r.center().y),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(12.0),
                if active { Color32::WHITE } else { TEXT },
            );
            *y += 33.0;
            resp
        };

        if row(ui, &mut y, "Home", self.welcome_tab == WelcomeTab::Recent).clicked() {
            self.welcome_tab = WelcomeTab::Recent;
        }
        y += 22.0;
        ui.painter().text(
            Pos2::new(rect.left() + pad + 1.0, y),
            Align2::LEFT_TOP,
            "YOUR WORK",
            FontId::proportional(9.0),
            TEXT_FAINT,
        );
        y += 36.0;
        if row(
            ui,
            &mut y,
            "Quick Start",
            self.welcome_tab == WelcomeTab::QuickStart,
        )
        .clicked()
        {
            go = Some(WelcomeTab::QuickStart);
        }
        if row(
            ui,
            &mut y,
            "Starter Templates",
            self.welcome_tab == WelcomeTab::Templates,
        )
        .clicked()
        {
            go = Some(WelcomeTab::Templates);
        }
        if let Some(tab) = go {
            self.welcome_tab = tab;
        }

        y += 26.0;
        let pill = |ui: &mut Ui, y: &mut f32, label: &str| -> Response {
            let r = Rect::from_min_size(Pos2::new(rect.left() + pad, *y), Vec2::new(101.0, 29.0));
            let resp = ui.interact(r, Id::new(("wc_pill", label)), Sense::click());
            let border = if resp.hovered() {
                Color32::from_gray(0xf0)
            } else {
                Color32::from_gray(0xb8)
            };
            theme::raised(
                ui.painter(),
                r,
                15,
                if resp.hovered() {
                    Color32::from_rgb(0x2c, 0x2f, 0x35)
                } else {
                    Color32::from_rgb(0x22, 0x24, 0x29)
                },
                Color32::from_rgb(0x12, 0x14, 0x17),
                100,
            );
            ui.painter()
                .rect_stroke(r, 15, Stroke::new(1.2, border), StrokeKind::Inside);
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(11.5),
                Color32::WHITE,
            );
            *y += 38.0;
            resp
        };

        if pill(ui, &mut y, "Create New…").clicked() {
            self.d = crate::DialogBufs::default();
            self.d.new_doc_kind = 0;
            self.dialog = crate::Dialog::NewDocument;
        }
        let open = pill(ui, &mut y, "Open…");
        if open.clicked() {
            self.open_folder_dialog();
        }
        open.on_hover_text("Open a site folder (Ctrl+O); use File ▸ Open File… for one document");
    }

    fn welcome_main(&mut self, ui: &mut Ui) {
        let rect = ui.available_rect_before_wrap();
        ui.painter().rect_filled(rect, 0, theme::WELCOME_BG);

        egui::Frame::NONE
            .inner_margin(Margin {
                left: 50,
                right: 62,
                top: 0,
                bottom: 0,
            })
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if matches!(self.welcome_tab, WelcomeTab::Recent | WelcomeTab::Sites) {
                            ui.add_space(46.0);
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    RichText::new("Hello again. Have a great day.")
                                        .size(25.0)
                                        .color(TEXT),
                                );
                            });
                            ui.add_space(24.0);
                        } else {
                            ui.add_space(40.0);
                        }

                        match self.welcome_tab {
                            WelcomeTab::Recent => self.welcome_recent(ui),
                            WelcomeTab::QuickStart => self.welcome_quickstart(ui),
                            WelcomeTab::Sites => self.welcome_sites(ui),
                            WelcomeTab::Templates => self.welcome_templates(ui),
                        }
                        ui.add_space(30.0);
                    });
            });
    }

    fn welcome_quickstart(&mut self, ui: &mut Ui) {
        let width = ui.available_width();
        let gap = 32.0;
        let cols = 6usize;
        let tw = ((width - gap * (cols as f32 - 1.0)) / cols as f32).max(92.0);
        let row_h = tw + 30.0;
        let labels = [
            "Bootstrap",
            "CSS Document",
            "HTML Document",
            "JS Document",
            "LESS Document",
            "PHP Document",
            "Sass Document",
            "SCSS Document",
            "Site Setup",
            "SVG Document",
            "XML Document",
        ];

        let mut clicked: Option<usize> = None;
        let mut start = 0usize;
        while start < labels.len() {
            let end = (start + cols).min(labels.len());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (i, label) in labels.iter().enumerate().take(end).skip(start) {
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(tw, row_h), Sense::click());
                    let tile = Rect::from_min_size(r.min, Vec2::splat(tw));
                    theme::raised(
                        ui.painter(),
                        tile,
                        5,
                        if resp.hovered() {
                            Color32::from_rgb(0x32, 0x35, 0x3b)
                        } else {
                            Color32::from_rgb(0x27, 0x29, 0x2e)
                        },
                        Color32::from_rgb(0x15, 0x17, 0x1a),
                        if resp.hovered() { 110 } else { 55 },
                    );
                    quickstart_icon(ui.painter(), tile, i);
                    ui.painter().text(
                        Pos2::new(tile.left(), tile.bottom() + 17.0),
                        Align2::LEFT_CENTER,
                        *label,
                        FontId::proportional(12.5),
                        TEXT,
                    );
                    if resp.clicked() {
                        clicked = Some(i);
                    }
                }
            });
            ui.add_space(12.0);
            start += cols;
        }

        let Some(i) = clicked else { return };
        match i {
            0 => self.quick_create(
                "bootstrap.html",
                "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n  <meta charset=\"utf-8\">\n  <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n  <title>Bootstrap page</title>\n  <link rel=\"stylesheet\" href=\"styles.css\">\n</head>\n<body>\n  <div class=\"container\">\n    <h1>Hello, world!</h1>\n    <p>Start laying out a responsive grid.</p>\n  </div>\n</body>\n</html>\n",
            ),
            1 => {
                self.d = crate::DialogBufs::default();
                self.d.new_doc_kind = 2;
                self.d.new_doc_name = "styles.css".into();
                self.d.new_doc_title = "Stylesheet".into();
                self.dialog = crate::Dialog::NewDocument;
            }
            2 => {
                self.d = crate::DialogBufs::default();
                self.d.new_doc_kind = 0;
                self.d.new_doc_name = "untitled.html".into();
                self.d.new_doc_title = "Untitled Document".into();
                self.dialog = crate::Dialog::NewDocument;
            }
            3 => {
                self.d = crate::DialogBufs::default();
                self.d.new_doc_kind = 3;
                self.d.new_doc_name = "script.js".into();
                self.d.new_doc_title = "Script".into();
                self.dialog = crate::Dialog::NewDocument;
            }
            4 => self.quick_create(
                "styles.less",
                "// New LESS stylesheet\n@brand: #2f6f4f;\n\nbody {\n  margin: 0;\n  color: @brand;\n  font-family: Georgia, serif;\n}\n",
            ),
            5 => self.quick_create(
                "index.php",
                "<?php\n// New PHP page\n$title = 'Untitled';\n?>\n<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n  <meta charset=\"utf-8\">\n  <title><?php echo $title; ?></title>\n</head>\n<body>\n  <h1><?php echo $title; ?></h1>\n</body>\n</html>\n",
            ),
            6 => self.quick_create(
                "styles.sass",
                "// New Sass stylesheet\n$brand: #2f6f4f\n\nbody\n  margin: 0\n  color: $brand\n  font-family: Georgia, serif\n",
            ),
            7 => self.quick_create(
                "styles.scss",
                "// New SCSS stylesheet\n$brand: #2f6f4f;\n\nbody {\n  margin: 0;\n  color: $brand;\n  font-family: Georgia, serif;\n}\n",
            ),
            8 => self.show_new_site = true,
            9 => self.quick_create(
                "drawing.svg",
                "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"240\" height=\"180\" viewBox=\"0 0 240 180\">\n  <rect x=\"20\" y=\"20\" width=\"200\" height=\"140\" fill=\"#e8e3d9\" stroke=\"#23201c\"/>\n  <circle cx=\"120\" cy=\"90\" r=\"38\" fill=\"#2f6f4f\"/>\n</svg>\n",
            ),
            _ => self.quick_create(
                "data.xml",
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<page>\n  <title>Untitled</title>\n  <body>Start writing here.</body>\n</page>\n",
            ),
        }
    }

    fn quick_create(&mut self, name: &str, content: &str) {
        let path = Self::unique_path(&self.root, name);
        if std::fs::write(&path, content).is_err() {
            self.toast("Could not create the file");
            return;
        }
        self.scan_files();
        self.open_path(path.clone());
        self.push_recent(&path);
        self.screen = Screen::Editor;
        self.toast(format!(
            "Created {}",
            path.file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default()
        ));
    }

    fn welcome_recent(&mut self, ui: &mut Ui) {
        ui.label(RichText::new("Recent").size(15.0).color(TEXT));
        // The reference leaves a narrow gap before the filter row, then a
        // wider one before the table headings.
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let edit = egui::TextEdit::singleline(&mut self.recent_filter)
                    .hint_text("Filter Recent Files")
                    .frame(egui::Frame::NONE)
                    .desired_width(190.0)
                    .font(FontId::proportional(10.5));
                let resp = ui.add(edit);
                let r = resp.rect;
                ui.painter().line_segment(
                    [
                        Pos2::new(r.left(), r.bottom() + 1.0),
                        Pos2::new(r.right(), r.bottom() + 1.0),
                    ],
                    Stroke::new(1.0, Color32::from_gray(0x55)),
                );
                ui.add_space(6.0);
                ui.label(RichText::new("Filter").size(10.0).color(TEXT_SOFT));
            });
        });
        ui.add_space(30.0);

        let rows = self.recent_rows();
        let needle = self.recent_filter.trim().to_lowercase();
        let rows: Vec<_> = rows
            .into_iter()
            .filter(|r| needle.is_empty() || r.label.to_lowercase().contains(&needle))
            .collect();

        // The project rows live in their own bounded vertical scroll area. No
        // matter how many recent documents a site collects, the Home actions
        // and the status readouts below stay where they are.
        let list_h = (ui.ctx().content_rect().height() * 0.46).clamp(180.0, 460.0);
        let mut open: Option<PathBuf> = None;
        let mut remove: Option<PathBuf> = None;

        ScrollArea::vertical()
            .id_salt("wc_home_projects")
            .max_height(list_h)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let width = ui.available_width();
                let p = ui.painter().clone();

                // Column headings. They are measured from the right edge and
                // scaled with the pane, so a long path can never sit
                // underneath the date.
                let (head, _) = ui.allocate_exact_size(Vec2::new(width, 24.0), Sense::hover());
                p.text(
                    Pos2::new(head.left() + 2.0, head.center().y),
                    Align2::LEFT_CENTER,
                    "NAME",
                    FontId::proportional(9.0),
                    TEXT_FAINT,
                );
                let cols = recent_columns(head);
                for (label, x) in [("LAST OPENED", cols.0), ("SIZE", cols.1), ("KIND", cols.2)] {
                    p.text(
                        Pos2::new(x, head.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        FontId::proportional(9.0),
                        TEXT_FAINT,
                    );
                }
                // The reference marks the sorted column with a tiny caret after
                // KIND. Draw it as a shape: the bundled font has no arrow
                // glyph, so the character used earlier came out as a stray "1".
                let kind_w = ui.fonts_mut(|f| {
                    f.layout_no_wrap("KIND".to_string(), FontId::proportional(9.0), TEXT_FAINT)
                        .size()
                        .x
                });
                let ax = cols.2 + kind_w + 7.0;
                let ay = head.center().y;
                let caret = vec![
                    Pos2::new(ax, ay + 2.5),
                    Pos2::new(ax + 3.0, ay - 2.5),
                    Pos2::new(ax + 6.0, ay + 2.5),
                ];
                p.add(egui::Shape::convex_polygon(caret, TEXT_FAINT, Stroke::NONE));
                p.line_segment(
                    [head.left_bottom(), head.right_bottom()],
                    Stroke::new(1.0, LINE),
                );

                if rows.is_empty() {
                    ui.add_space(17.0);
                    ui.label(
                        RichText::new("No files match that filter yet.")
                            .size(11.0)
                            .color(TEXT_FAINT),
                    );
                    ui.add_space(17.0);
                }
                ui.spacing_mut().item_spacing.y = 0.0;
                for row in rows.iter() {
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(width, 50.0), Sense::click());
                    if resp.hovered() {
                        theme::raised(
                            &p,
                            r.shrink2(Vec2::new(0.0, 2.0)),
                            4,
                            Color32::from_rgb(0x28, 0x2b, 0x30),
                            Color32::from_rgb(0x15, 0x17, 0x1a),
                            70,
                        );
                    }
                    p.line_segment(
                        [r.left_bottom(), r.right_bottom()],
                        Stroke::new(1.0, Color32::from_rgb(0x2b, 0x2e, 0x34)),
                    );
                    p.line_segment(
                        [
                            Pos2::new(r.left(), r.bottom() + 1.0),
                            Pos2::new(r.right(), r.bottom() + 1.0),
                        ],
                        Stroke::new(1.0, Color32::from_black_alpha(45)),
                    );
                    let cols = recent_columns(r);
                    let name_max = (cols.0 - r.left() - 30.0).max(48.0);

                    p.text(
                        Pos2::new(r.left() + 2.0, r.center().y),
                        Align2::LEFT_CENTER,
                        fit_label(ui, &row.label, 12.5, name_max),
                        FontId::proportional(12.5),
                        TEXT,
                    );
                    p.text(
                        Pos2::new(cols.0, r.center().y),
                        Align2::LEFT_CENTER,
                        &row.age,
                        FontId::proportional(11.5),
                        TEXT_SOFT,
                    );
                    p.text(
                        Pos2::new(cols.1, r.center().y),
                        Align2::LEFT_CENTER,
                        &row.size,
                        FontId::proportional(11.5),
                        TEXT_SOFT,
                    );
                    p.text(
                        Pos2::new(cols.2, r.center().y),
                        Align2::LEFT_CENTER,
                        &row.kind,
                        FontId::proportional(11.5),
                        TEXT_SOFT,
                    );

                    // Remove this entry from the Home list only. The document
                    // itself stays exactly where it is on disk.
                    let del_rect = Rect::from_center_size(
                        Pos2::new(r.right() - 15.0, r.center().y),
                        Vec2::splat(20.0),
                    );
                    let del = ui
                        .interact(
                            del_rect,
                            Id::new(("wc_home_remove", row.path.clone())),
                            Sense::click(),
                        )
                        .on_hover_text("Remove from this list (the file stays on disk)");
                    if del.hovered() {
                        p.rect_filled(del_rect, 3, Color32::from_gray(0x3c));
                    }
                    let ink = if del.hovered() {
                        Color32::from_rgb(0xe6, 0x9a, 0x9a)
                    } else {
                        TEXT_FAINT
                    };
                    let c = del_rect.center();
                    p.line_segment(
                        [
                            Pos2::new(c.x - 3.5, c.y - 3.5),
                            Pos2::new(c.x + 3.5, c.y + 3.5),
                        ],
                        Stroke::new(1.2, ink),
                    );
                    p.line_segment(
                        [
                            Pos2::new(c.x + 3.5, c.y - 3.5),
                            Pos2::new(c.x - 3.5, c.y + 3.5),
                        ],
                        Stroke::new(1.2, ink),
                    );

                    if del.clicked() {
                        remove = Some(row.path.clone());
                    } else if resp.clicked() {
                        open = Some(row.path.clone());
                    }
                }
            });

        ui.add_space(18.0);
        self.welcome_tip(ui);

        if let Some(path) = remove {
            self.recents.retain(|p| p != &path);
            self.hidden_recents.insert(path);
            self.save_recents();
            self.toast("Removed from Home; the file is still on disk");
        }
        if let Some(path) = open {
            self.open_document_in_site(path);
        }
    }

    fn welcome_sites(&mut self, ui: &mut Ui) {
        ui.label(RichText::new("Sites").size(15.0).color(TEXT));
        ui.add_space(3.0);
        ui.label(
            RichText::new("Folders WebCraft can edit. Choose one to jump back into its files.")
                .size(11.0)
                .color(TEXT_SOFT),
        );
        ui.add_space(16.0);

        let width = ui.available_width();
        let (r, resp) = ui.allocate_exact_size(Vec2::new(width, 58.0), Sense::click());
        theme::raised(ui.painter(), r, 5, CARD, LINE, 70);
        if resp.hovered() {
            ui.painter().rect_stroke(
                r,
                5,
                Stroke::new(1.0, Color32::from_rgb(0x59, 0x5e, 0x67)),
                StrokeKind::Inside,
            );
        }
        let c = Pos2::new(r.left() + 28.0, r.center().y);
        let folder = Rect::from_center_size(c, Vec2::new(20.0, 14.0));
        ui.painter().rect_stroke(
            folder,
            2,
            Stroke::new(1.0, Color32::from_rgb(0xc9, 0xa2, 0x6a)),
            StrokeKind::Inside,
        );
        ui.painter().text(
            Pos2::new(r.left() + 52.0, r.top() + 20.0),
            Align2::LEFT_CENTER,
            &self.site_name,
            FontId::proportional(12.0),
            TEXT,
        );
        ui.painter().text(
            Pos2::new(r.left() + 52.0, r.top() + 38.0),
            Align2::LEFT_CENTER,
            self.root.display().to_string(),
            FontId::proportional(9.5),
            TEXT_FAINT,
        );
        if resp.clicked() {
            if let Some(path) = self.tabs.get(self.active).map(|t| t.path.clone()) {
                self.reveal_in_files(&path);
            }
            self.screen = Screen::Editor;
        }

        ui.add_space(12.0);
        if ui.button("Open another folder…").clicked() {
            self.open_folder_dialog();
        }
        ui.add_space(12.0);
        if ui.button("Start a new site…").clicked() {
            self.show_new_site = true;
        }
    }

    fn welcome_templates(&mut self, ui: &mut Ui) {
        let width = ui.available_width();
        let gap = 32.0;
        let cols = 6usize;
        let tw = ((width - gap * (cols as f32 - 1.0)) / cols as f32).max(92.0);
        let row_h = tw + 34.0;
        let names = [
            "Basic - Multi column",
            "Basic - Simple grid",
            "Basic - Single page",
            "Bootstrap - Agency",
            "Bootstrap - eCommerce",
            "Bootstrap - Portfolio",
            "Bootstrap - Product",
            "Bootstrap - Real Estate",
            "Bootstrap - Resume",
            "Email - Basic",
            "Email - Fluid",
            "Email - Hybrid",
            "Email - Responsive",
            "Responsive - About page",
            "Responsive - Blog post",
            "Responsive - eCommerce",
        ];

        let mut clicked: Option<usize> = None;
        let mut start = 0usize;
        while start < names.len() {
            let end = (start + cols).min(names.len());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (i, name) in names.iter().enumerate().take(end).skip(start) {
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(tw, row_h), Sense::click());
                    let tile = Rect::from_min_size(r.min, Vec2::splat(tw));
                    theme::raised(
                        ui.painter(),
                        tile,
                        5,
                        if resp.hovered() {
                            Color32::from_rgb(0x35, 0x38, 0x3e)
                        } else {
                            Color32::from_rgb(0x28, 0x2a, 0x2f)
                        },
                        Color32::from_rgb(0x15, 0x17, 0x1a),
                        if resp.hovered() { 110 } else { 55 },
                    );
                    template_thumb(ui.painter(), tile.shrink(tw * 0.07), i);
                    ui.painter().text(
                        Pos2::new(tile.left(), tile.bottom() + 17.0),
                        Align2::LEFT_CENTER,
                        fit_label(ui, name, 12.5, tw),
                        FontId::proportional(12.5),
                        TEXT,
                    );
                    if resp.clicked() {
                        clicked = Some(i);
                    }
                }
            });
            ui.add_space(12.0);
            start += cols;
        }

        if let Some(i) = clicked {
            self.new_starter = match i % 3 {
                0 => Starter::Blank,
                1 => Starter::Portfolio,
                _ => Starter::Shop,
            };
            self.show_new_site = true;
        }
    }

    fn welcome_tip(&mut self, ui: &mut Ui) {
        let width = ui.available_width();
        let (r, _) = ui.allocate_exact_size(Vec2::new(width, 34.0), Sense::hover());
        theme::raised(
            ui.painter(),
            r,
            4,
            Color32::from_rgb(0x20, 0x22, 0x26),
            Color32::from_rgb(0x2e, 0x31, 0x37),
            30,
        );
        ui.painter().text(
            Pos2::new(r.left() + 13.0, r.center().y),
            Align2::LEFT_CENTER,
            "✦",
            FontId::proportional(11.0),
            MAGENTA,
        );
        ui.painter().text(
            Pos2::new(r.left() + 30.0, r.center().y),
            Align2::LEFT_CENTER,
            "Tip: Ctrl+O opens a site folder, and you can drop a folder anywhere on this page.",
            FontId::proportional(9.5),
            TEXT_FAINT,
        );
    }

    // ----------------------------------------------------- right-hand panel

    pub fn welcome_files_panel(&mut self, ui: &mut Ui) {
        let full = ui.max_rect();
        let p = ui.painter().clone();
        // The dock starts below the empty document-toolbar band, exactly as
        // the reference window leaves that strip above its panel tabs.
        theme::vgrad(
            &p,
            full,
            Color32::from_rgb(0x33, 0x35, 0x3a),
            theme::CHROME_DARK,
        );
        let rect = Rect::from_min_max(Pos2::new(full.left(), full.top() + 40.0), full.max);
        theme::vgrad(
            &p,
            rect,
            Color32::from_rgb(0x24, 0x26, 0x2b),
            theme::WELCOME_PANEL,
        );
        p.line_segment(
            [rect.left_top(), rect.left_bottom()],
            Stroke::new(1.0, theme::BORDER),
        );
        p.line_segment(
            [
                Pos2::new(rect.left() + 1.0, rect.top()),
                Pos2::new(rect.left() + 1.0, rect.bottom()),
            ],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 14)),
        );

        // Panel tabs along the top; the four entries mirror the reference
        // workspace, with the CSS Designer open by default.
        let tab_row = Rect::from_min_size(rect.left_top(), Vec2::new(rect.width(), 30.0));
        theme::vgrad(
            &p,
            tab_row,
            Color32::from_rgb(0x27, 0x29, 0x2e),
            Color32::from_rgb(0x1f, 0x21, 0x25),
        );
        p.line_segment(
            [tab_row.left_bottom(), tab_row.right_bottom()],
            Stroke::new(1.0, theme::BORDER),
        );
        let tabs = ["Files", "CC Libraries", "Insert", "CSS Designer"];
        let widths = [42.0, 80.0, 44.0, 88.0];
        let mut x = tab_row.left() + 4.0;
        for (i, label) in tabs.iter().enumerate() {
            let r = Rect::from_min_size(
                Pos2::new(x, tab_row.top()),
                Vec2::new(widths[i], tab_row.height()),
            );
            let active = self.welcome_top_tab == i as u8;
            let resp = ui.interact(r, Id::new(("dw_welcome_tab", i)), Sense::click());
            if active {
                theme::vgrad(
                    &p,
                    r,
                    Color32::from_rgb(0x3b, 0x3e, 0x45),
                    Color32::from_rgb(0x2e, 0x31, 0x37),
                );
                p.line_segment(
                    [
                        Pos2::new(r.left() + 4.0, r.top() + 1.0),
                        Pos2::new(r.right() - 4.0, r.top() + 1.0),
                    ],
                    Stroke::new(1.0, Color32::from_rgb(0x66, 0x6d, 0x78)),
                );
                p.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(r.left() + 6.0, r.bottom() - 2.0),
                        Vec2::new(r.width() - 12.0, 2.0),
                    ),
                    0,
                    theme::ACCENT,
                );
            }
            p.text(
                r.center(),
                Align2::CENTER_CENTER,
                *label,
                FontId::proportional(11.0),
                if active || resp.hovered() {
                    Color32::WHITE
                } else {
                    Color32::from_gray(0x94)
                },
            );
            if resp.clicked() {
                self.welcome_top_tab = i as u8;
            }
            x += widths[i];
        }
        let hx = tab_row.right() - 16.0;
        for dy in [-4.0f32, 0.0, 4.0] {
            p.line_segment(
                [
                    Pos2::new(hx - 5.0, tab_row.center().y + dy),
                    Pos2::new(hx + 5.0, tab_row.center().y + dy),
                ],
                Stroke::new(1.0, Color32::from_gray(0x96)),
            );
        }

        let bottom_h = (rect.height() * 0.5).clamp(190.0, 560.0);
        let bottom_top = rect.bottom() - bottom_h;

        if self.welcome_top_tab == 0 {
            // Tool row: site picker and its define-servers button.
            let tools = Rect::from_min_size(tab_row.left_bottom(), Vec2::new(rect.width(), 32.0));
            theme::vgrad(
                &p,
                tools,
                Color32::from_rgb(0x2d, 0x30, 0x35),
                Color32::from_rgb(0x25, 0x27, 0x2c),
            );
            p.line_segment(
                [tools.left_top(), tools.right_top()],
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 12)),
            );
            p.line_segment(
                [tools.left_bottom(), tools.right_bottom()],
                Stroke::new(1.0, theme::BORDER),
            );
            let folder = Rect::from_center_size(
                Pos2::new(tools.left() + 15.0, tools.center().y),
                Vec2::new(11.0, 8.0),
            );
            p.rect_stroke(folder, 1, Stroke::new(1.0, TEXT_SOFT), StrokeKind::Inside);
            p.text(
                Pos2::new(tools.left() + 26.0, tools.center().y),
                Align2::LEFT_CENTER,
                &self.site_name,
                FontId::proportional(10.5),
                TEXT,
            );
            let servers = Rect::from_min_size(
                Pos2::new(tools.right() - 92.0, tools.top() + 7.0),
                Vec2::new(84.0, 18.0),
            );
            let servers_resp = ui.interact(
                servers,
                Id::new("dw_welcome_define_servers"),
                Sense::click(),
            );
            theme::raised(
                &p,
                servers,
                9,
                if servers_resp.hovered() {
                    Color32::from_rgb(0x36, 0x3a, 0x40)
                } else {
                    Color32::from_rgb(0x2a, 0x2d, 0x32)
                },
                Color32::from_rgb(0x16, 0x18, 0x1b),
                50,
            );
            p.rect_stroke(
                servers,
                9,
                Stroke::new(1.0, Color32::from_rgb(0x4b, 0x51, 0x5a)),
                StrokeKind::Inside,
            );
            p.text(
                servers.center(),
                Align2::CENTER_CENTER,
                "Define Servers",
                FontId::proportional(8.5),
                TEXT_SOFT,
            );
            if servers_resp.clicked() {
                self.dialog = crate::Dialog::ConnectServer;
            }
            servers_resp.on_hover_text("Open the transfer window and connect to a server");

            let local_y = tools.bottom() + 8.0;
            p.text(
                Pos2::new(rect.left() + 11.0, local_y),
                Align2::LEFT_TOP,
                "Local Files",
                FontId::proportional(9.5),
                TEXT_FAINT,
            );

            let tree_rect = Rect::from_min_max(
                Pos2::new(rect.left(), local_y + 16.0),
                Pos2::new(rect.right(), bottom_top),
            );
            theme::sunken(&p, tree_rect, 0, Color32::from_rgb(0x22, 0x24, 0x28));
            p.line_segment(
                [tree_rect.left_top(), tree_rect.right_top()],
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 10)),
            );

            let mut open: Option<PathBuf> = None;
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(tree_rect.shrink2(Vec2::new(0.0, 3.0)))
                    .layout(Layout::top_down(Align::Min)),
            );
            child.spacing_mut().item_spacing = Vec2::ZERO;
            ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(&mut child, |ui| {
                    let (r, resp) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 22.0), Sense::click());
                    ui.painter().text(
                        Pos2::new(r.left() + 8.0, r.center().y),
                        Align2::LEFT_CENTER,
                        "▾",
                        FontId::proportional(9.0),
                        TEXT_FAINT,
                    );
                    ui.painter().text(
                        Pos2::new(r.left() + 20.0, r.center().y),
                        Align2::LEFT_CENTER,
                        &self.site_name,
                        FontId::proportional(10.5),
                        TEXT,
                    );
                    let count = self.files.iter().filter(|f| !f.dir).count();
                    ui.painter().text(
                        Pos2::new(r.right() - 10.0, r.center().y),
                        Align2::RIGHT_CENTER,
                        format!("{count}"),
                        FontId::proportional(9.5),
                        TEXT_FAINT,
                    );
                    if resp.clicked() {
                        self.screen = Screen::Editor;
                    }

                    let files = self.files.clone();
                    for f in files.iter().filter(|f| f.depth <= 3) {
                        let (r, resp) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 21.0),
                            Sense::click(),
                        );
                        if resp.hovered() {
                            ui.painter()
                                .rect_filled(r, 2, Color32::from_rgb(0x35, 0x39, 0x40));
                            ui.painter().line_segment(
                                [r.left_top(), r.right_top()],
                                Stroke::new(
                                    1.0,
                                    Color32::from_rgba_unmultiplied(255, 255, 255, 18),
                                ),
                            );
                        }
                        let indent = 12.0 + (f.depth.saturating_sub(1) as f32) * 12.0;
                        let col = if f.dir {
                            Color32::from_rgb(0xc9, 0xa2, 0x6a)
                        } else {
                            match f.kind {
                                1 => Color32::from_rgb(0x74, 0xa9, 0xdc),
                                2 => Color32::from_rgb(0xd8, 0xbd, 0x82),
                                _ => Color32::from_rgb(0x9a, 0xc9, 0x8e),
                            }
                        };
                        if f.dir {
                            let boxr = Rect::from_center_size(
                                Pos2::new(r.left() + indent + 5.0, r.center().y),
                                Vec2::new(10.0, 8.0),
                            );
                            ui.painter().rect_stroke(
                                boxr,
                                1,
                                Stroke::new(1.0, col),
                                StrokeKind::Inside,
                            );
                        } else {
                            let doc = Rect::from_center_size(
                                Pos2::new(r.left() + indent + 5.0, r.center().y),
                                Vec2::new(7.0, 9.0),
                            );
                            ui.painter().rect_stroke(
                                doc,
                                1,
                                Stroke::new(1.0, col),
                                StrokeKind::Inside,
                            );
                        }
                        ui.painter().text(
                            Pos2::new(r.left() + indent + 16.0, r.center().y),
                            Align2::LEFT_CENTER,
                            &f.name,
                            FontId::proportional(10.0),
                            if f.dir { TEXT_SOFT } else { TEXT },
                        );
                        if !f.dir && resp.clicked() {
                            open = Some(f.path.clone());
                        }
                    }
                });
            if let Some(path) = open {
                self.open_document_in_site(path);
            }
        } else {
            let area =
                Rect::from_min_max(tab_row.left_bottom(), Pos2::new(rect.right(), bottom_top));
            match self.welcome_top_tab {
                1 => {
                    theme::vgrad(
                        &p,
                        area,
                        Color32::from_rgb(0x28, 0x2a, 0x2f),
                        Color32::from_rgb(0x21, 0x23, 0x27),
                    );
                    self.welcome_libraries_tab(ui, area);
                }
                2 => {
                    theme::vgrad(
                        &p,
                        area,
                        Color32::from_rgb(0x28, 0x2a, 0x2f),
                        Color32::from_rgb(0x21, 0x23, 0x27),
                    );
                    self.welcome_insert_tab(ui, area);
                }
                _ => self.welcome_css_designer(ui, area),
            }
        }

        self.welcome_bottom_panel(
            ui,
            Rect::from_min_max(Pos2::new(rect.left(), bottom_top), rect.right_bottom()),
        );
    }

    // ------------------------------------------------------------ welcome tabs

    fn welcome_child(&self, ui: &mut Ui, area: Rect) -> egui::Ui {
        ui.new_child(
            egui::UiBuilder::new()
                .max_rect(area.shrink(2.0))
                .layout(Layout::top_down(Align::Min)),
        )
    }

    fn welcome_libraries_tab(&mut self, ui: &mut Ui, area: Rect) {
        let images: Vec<String> = self
            .files
            .iter()
            .filter(|f| !f.dir && f.kind == 4)
            .map(|f| f.name.clone())
            .collect();
        let mut child = self.welcome_child(ui, area);
        child.label(
            RichText::new("Cloud libraries are not part of this clean-room build —")
                .size(9.5)
                .color(TEXT_SOFT),
        );
        child.label(
            RichText::new("use the Assets folder and the Assets tab below instead.")
                .size(9.0)
                .color(TEXT_FAINT),
        );
        child.add_space(6.0);
        if images.is_empty() {
            child.label(
                RichText::new("No images in this site yet.")
                    .size(9.0)
                    .color(TEXT_FAINT),
            );
            return;
        }
        child.label(
            RichText::new("Images in this site")
                .size(9.0)
                .color(TEXT_FAINT),
        );
        child.add_space(2.0);
        for name in images.into_iter().take(14) {
            if child
                .button(RichText::new(name).monospace().size(9.5))
                .clicked()
            {
                self.insert_snippet("Image");
                self.screen = Screen::Editor;
            }
        }
    }

    fn welcome_insert_tab(&mut self, ui: &mut Ui, area: Rect) {
        let mut child = self.welcome_child(ui, area);
        child.label(
            RichText::new("Click one to drop it into the page.")
                .size(9.0)
                .color(TEXT_FAINT),
        );
        child.add_space(4.0);
        egui::Grid::new("dw_welcome_insert")
            .num_columns(3)
            .spacing([4.0, 4.0])
            .show(&mut child, |ui| {
                for label in [
                    "Div",
                    "Heading",
                    "Paragraph",
                    "Image",
                    "Link",
                    "List",
                    "Table",
                    "Comment",
                    "Section",
                ] {
                    if ui
                        .button(RichText::new(label).size(10.0).strong())
                        .clicked()
                    {
                        self.insert_snippet(label);
                        self.screen = Screen::Editor;
                    }
                }
            });
        child.add_space(4.0);
        if child
            .button(RichText::new("AP Div").size(10.0).strong())
            .clicked()
        {
            self.new_ap_div();
            self.screen = Screen::Editor;
        }
    }

    fn welcome_css_designer(&mut self, ui: &mut Ui, area: Rect) {
        let p = ui.painter().clone();
        theme::vgrad(
            &p,
            area,
            Color32::from_rgb(0x28, 0x2a, 0x2f),
            Color32::from_rgb(0x21, 0x23, 0x27),
        );

        // All / Current scope switch.
        let sub = Rect::from_min_size(area.left_top(), Vec2::new(area.width(), 24.0));
        p.line_segment(
            [sub.left_bottom(), sub.right_bottom()],
            Stroke::new(1.0, theme::BORDER),
        );
        let half = sub.width() * 0.5;
        for (i, label) in ["All", "Current"].iter().enumerate() {
            let r = Rect::from_min_size(
                Pos2::new(sub.left() + i as f32 * half, sub.top()),
                Vec2::new(half, sub.height()),
            );
            p.text(
                r.center(),
                Align2::CENTER_CENTER,
                *label,
                FontId::proportional(9.5),
                Color32::from_gray(0x5e),
            );
        }

        let h = area.height();
        let fixed = 4.0 * 34.0 + 26.0 + 20.0;
        let flex = (h - 24.0 - fixed).max(90.0);
        let sources_h = flex * 0.34;
        let media_h = flex * 0.43;
        let selectors_h = flex - sources_h - media_h;

        let mut y = sub.bottom();
        css_section_header(
            &p,
            Rect::from_min_size(Pos2::new(area.left(), y), Vec2::new(area.width(), 34.0)),
            "Sources",
        );
        let add = Rect::from_center_size(
            Pos2::new(area.center().x, y + 34.0 + sources_h * 0.5),
            Vec2::new((area.width() - 52.0).max(140.0), 30.0),
        );
        p.rect_stroke(
            add,
            0.0,
            Stroke::new(1.0, Color32::from_gray(0x48)),
            StrokeKind::Inside,
        );
        p.text(
            add.center(),
            Align2::CENTER_CENTER,
            "+ Add a new CSS source",
            FontId::proportional(9.5),
            Color32::from_gray(0x7c),
        );
        y += 34.0 + sources_h;

        css_section_header(
            &p,
            Rect::from_min_size(Pos2::new(area.left(), y), Vec2::new(area.width(), 34.0)),
            "@Media",
        );
        for (i, line) in [
            "Select a CSS source and click on the + sign to add a",
            "media query.",
        ]
        .iter()
        .enumerate()
        {
            p.text(
                Pos2::new(area.left() + 14.0, y + 42.0 + i as f32 * 13.0),
                Align2::LEFT_TOP,
                *line,
                FontId::proportional(8.5),
                Color32::from_gray(0x62),
            );
        }
        y += 34.0 + media_h;

        css_section_header(
            &p,
            Rect::from_min_size(Pos2::new(area.left(), y), Vec2::new(area.width(), 34.0)),
            "Selectors",
        );
        let filter = Rect::from_min_size(
            Pos2::new(area.left(), y + 34.0),
            Vec2::new(area.width(), 26.0),
        );
        p.line_segment(
            [filter.left_bottom(), filter.right_bottom()],
            Stroke::new(1.0, theme::BORDER),
        );
        p.circle_stroke(
            Pos2::new(filter.left() + 16.0, filter.center().y - 1.0),
            4.0,
            Stroke::new(1.0, Color32::from_gray(0x60)),
        );
        p.line_segment(
            [
                Pos2::new(filter.left() + 19.0, filter.center().y + 2.0),
                Pos2::new(filter.left() + 22.0, filter.center().y + 5.0),
            ],
            Stroke::new(1.0, Color32::from_gray(0x60)),
        );
        p.text(
            Pos2::new(filter.left() + 28.0, filter.center().y),
            Align2::LEFT_CENTER,
            "Filter CSS Rules",
            FontId::proportional(9.0),
            Color32::from_gray(0x60),
        );
        for (i, line) in [
            "Select a CSS source and click on the + sign to add a",
            "selector.",
        ]
        .iter()
        .enumerate()
        {
            p.text(
                Pos2::new(area.left() + 14.0, y + 68.0 + i as f32 * 13.0),
                Align2::LEFT_TOP,
                *line,
                FontId::proportional(8.5),
                Color32::from_gray(0x62),
            );
        }
        y += 34.0 + 26.0 + selectors_h;

        css_section_header(
            &p,
            Rect::from_min_size(Pos2::new(area.left(), y), Vec2::new(area.width(), 34.0)),
            "Properties",
        );
        p.text(
            Pos2::new(area.left() + 14.0, y + 44.0),
            Align2::LEFT_TOP,
            "All Mode: Lists rules for entire document",
            FontId::proportional(8.5),
            Color32::from_gray(0x60),
        );
    }

    fn welcome_bottom_panel(&mut self, ui: &mut Ui, area: Rect) {
        let p = ui.painter().clone();
        p.rect_filled(area, 0, Color32::from_rgb(0x22, 0x24, 0x28));
        p.line_segment(
            [area.left_top(), area.right_top()],
            Stroke::new(1.0, theme::BORDER),
        );
        p.line_segment(
            [area.left_top(), area.right_top()],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 12)),
        );
        let tabs = Rect::from_min_size(area.left_top(), Vec2::new(area.width(), 26.0));
        theme::vgrad(
            &p,
            tabs,
            Color32::from_rgb(0x28, 0x2a, 0x2f),
            Color32::from_rgb(0x1f, 0x21, 0x25),
        );
        p.line_segment(
            [tabs.left_bottom(), tabs.right_bottom()],
            Stroke::new(1.0, theme::BORDER),
        );
        let widths = [40.0, 52.0, 58.0];
        let mut x = tabs.left() + 4.0;
        for (i, label) in ["DOM", "Assets", "Snippets"].iter().enumerate() {
            let r = Rect::from_min_size(
                Pos2::new(x, tabs.top()),
                Vec2::new(widths[i], tabs.height()),
            );
            let active = self.welcome_bottom_tab == i as u8;
            let resp = ui.interact(r, Id::new(("dw_welcome_btab", i)), Sense::click());
            if active {
                theme::vgrad(
                    &p,
                    r,
                    Color32::from_rgb(0x3a, 0x3d, 0x44),
                    Color32::from_rgb(0x2d, 0x30, 0x36),
                );
                p.line_segment(
                    [
                        Pos2::new(r.left() + 3.0, r.top() + 1.0),
                        Pos2::new(r.right() - 3.0, r.top() + 1.0),
                    ],
                    Stroke::new(1.0, Color32::from_rgb(0x64, 0x6a, 0x75)),
                );
                p.line_segment(
                    [
                        Pos2::new(r.left() + 3.0, r.bottom() - 1.0),
                        Pos2::new(r.right() - 3.0, r.bottom() - 1.0),
                    ],
                    Stroke::new(1.0, theme::ACCENT),
                );
            }
            p.text(
                r.center(),
                Align2::CENTER_CENTER,
                *label,
                FontId::proportional(9.5),
                if active {
                    Color32::WHITE
                } else {
                    Color32::from_gray(0x8c)
                },
            );
            if resp.clicked() {
                self.welcome_bottom_tab = i as u8;
            }
            x += widths[i];
        }
        let hx = tabs.right() - 14.0;
        for dy in [-4.0f32, 0.0, 4.0] {
            p.line_segment(
                [
                    Pos2::new(hx - 4.5, tabs.center().y + dy),
                    Pos2::new(hx + 4.5, tabs.center().y + dy),
                ],
                Stroke::new(1.0, Color32::from_gray(0x8c)),
            );
        }

        let body = Rect::from_min_max(tabs.left_bottom(), area.right_bottom());
        match self.welcome_bottom_tab {
            0 => self.welcome_dom_tab(ui, body),
            2 => self.welcome_snippets_tab(ui, body),
            _ => self.welcome_library_tab(ui, body),
        }
    }

    fn welcome_library_tab(&mut self, ui: &mut Ui, body: Rect) {
        let p = ui.painter().clone();
        theme::vgrad(
            &p,
            body,
            Color32::from_rgb(0x28, 0x2a, 0x2f),
            Color32::from_rgb(0x21, 0x23, 0x27),
        );

        let strip_w = 28.0;
        let strip = Rect::from_min_size(body.min, Vec2::new(strip_w, body.height()));
        theme::vgrad(
            &p,
            strip,
            Color32::from_rgb(0x26, 0x28, 0x2d),
            Color32::from_rgb(0x1e, 0x20, 0x24),
        );
        p.line_segment(
            [
                Pos2::new(strip.right(), strip.top()),
                Pos2::new(strip.right(), strip.bottom()),
            ],
            Stroke::new(1.0, Color32::from_gray(0x30)),
        );
        for i in 0..7 {
            let c = Pos2::new(strip.center().x, strip.top() + 22.0 + i as f32 * 26.0);
            library_icon(&p, c, i);
        }

        p.text(
            Pos2::new(body.center().x, body.top() + 12.0),
            Align2::CENTER_CENTER,
            "Library",
            FontId::proportional(11.0),
            Color32::from_gray(0xb0),
        );

        let hdr = Rect::from_min_size(
            Pos2::new(body.left() + strip_w, body.top() + 26.0),
            Vec2::new(body.width() - strip_w, 24.0),
        );
        p.line_segment(
            [hdr.left_top(), hdr.right_top()],
            Stroke::new(1.0, Color32::from_gray(0x33)),
        );
        p.line_segment(
            [hdr.left_bottom(), hdr.right_bottom()],
            Stroke::new(1.0, Color32::from_gray(0x33)),
        );
        p.text(
            Pos2::new(hdr.left() + 8.0, hdr.center().y),
            Align2::LEFT_CENTER,
            "Name  ↑",
            FontId::proportional(9.0),
            TEXT_SOFT,
        );
        p.text(
            Pos2::new(hdr.right() - 94.0, hdr.center().y),
            Align2::LEFT_CENTER,
            "Size",
            FontId::proportional(9.0),
            TEXT_SOFT,
        );
        p.text(
            Pos2::new(hdr.right() - 8.0, hdr.center().y),
            Align2::RIGHT_CENTER,
            "Full ...",
            FontId::proportional(9.0),
            TEXT_SOFT,
        );

        let mut ry = hdr.bottom() + 18.0;
        while ry < body.bottom() - 34.0 {
            p.line_segment(
                [Pos2::new(hdr.left(), ry), Pos2::new(hdr.right(), ry)],
                Stroke::new(1.0, Color32::from_gray(0x2c)),
            );
            ry += 22.0;
        }
        p.line_segment(
            [
                Pos2::new(hdr.right() - 106.0, hdr.bottom()),
                Pos2::new(hdr.right() - 106.0, body.bottom() - 26.0),
            ],
            Stroke::new(1.0, Color32::from_gray(0x2c)),
        );
        p.line_segment(
            [
                Pos2::new(hdr.right() - 34.0, hdr.bottom()),
                Pos2::new(hdr.right() - 34.0, body.bottom() - 26.0),
            ],
            Stroke::new(1.0, Color32::from_gray(0x2c)),
        );

        let foot = Rect::from_min_size(
            Pos2::new(body.left(), body.bottom() - 26.0),
            Vec2::new(body.width(), 26.0),
        );
        p.line_segment(
            [foot.left_top(), foot.right_top()],
            Stroke::new(1.0, Color32::from_gray(0x33)),
        );
        let insert = Rect::from_min_size(
            Pos2::new(foot.left() + 10.0, foot.top() + 5.0),
            Vec2::new(76.0, 16.0),
        );
        p.rect_filled(insert, 9, Color32::from_gray(0x2e));
        p.text(
            insert.center(),
            Align2::CENTER_CENTER,
            "Insert",
            FontId::proportional(8.5),
            Color32::from_gray(0x66),
        );
        for (i, kind) in ["refresh", "plus", "copy", "trash"].iter().enumerate() {
            let c = Pos2::new(foot.right() - 16.0 - (3 - i) as f32 * 20.0, foot.center().y);
            library_tool_icon(&p, c, kind);
        }
    }

    fn welcome_dom_tab(&mut self, ui: &mut Ui, body: Rect) {
        // No document is open on the home screen, so the inspector shows its
        // idle explanation rather than the last page's tree.
        let p = ui.painter().clone();
        theme::vgrad(
            &p,
            body,
            Color32::from_rgb(0x28, 0x2a, 0x2f),
            Color32::from_rgb(0x21, 0x23, 0x27),
        );
        p.text(
            Pos2::new(body.center().x, body.center().y - 16.0),
            Align2::CENTER_CENTER,
            "This panel will display the DOM structure of HTML\n\
             documents.",
            FontId::proportional(8.5),
            Color32::from_gray(0x58),
        );
    }

    fn welcome_snippets_tab(&mut self, ui: &mut Ui, body: Rect) {
        let mut child = self.welcome_child(ui, body);
        egui::Grid::new("dw_welcome_snippets")
            .num_columns(4)
            .spacing([4.0, 3.0])
            .show(&mut child, |ui| {
                for label in [
                    "Div",
                    "Heading",
                    "Paragraph",
                    "Image",
                    "Link",
                    "List",
                    "Table",
                    "Comment",
                ] {
                    if ui.button(RichText::new(label).size(9.0)).clicked() {
                        self.insert_snippet(label);
                        self.screen = Screen::Editor;
                    }
                }
            });
    }

    // -------------------------------------------------------- new site modal

    pub fn new_site_window(&mut self, ctx: &egui::Context) {
        if !self.show_new_site {
            return;
        }
        let mut open = true;
        egui::Window::new("New site")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(470.0)
            .show(ctx, |ui| {
                ui.add_space(2.0);
                ui.label(
                    RichText::new(
                        "Give the site a name, choose a starter, then pick where it lives.",
                    )
                    .size(11.0)
                    .color(TEXT_SOFT),
                );
                ui.add_space(12.0);

                ui.horizontal(|ui| {
                    ui.label(RichText::new("Site name").size(11.0).color(TEXT));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_name)
                            .desired_width(300.0)
                            .hint_text("my-first-site"),
                    );
                });
                ui.add_space(8.0);

                ui.label(RichText::new("Starter").size(9.5).color(TEXT_FAINT));
                ui.horizontal(|ui| {
                    ui.radio_value(&mut self.new_starter, Starter::Blank, "Blank page");
                    ui.radio_value(&mut self.new_starter, Starter::Portfolio, "Portfolio");
                    ui.radio_value(&mut self.new_starter, Starter::Shop, "Small shop");
                });
                ui.add_space(8.0);

                ui.label(RichText::new("Folder").size(9.5).color(TEXT_FAINT));
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(self.new_location.display().to_string())
                            .size(10.0)
                            .color(TEXT_SOFT),
                    );
                    if ui.button("Choose…").clicked() {
                        if let Some(dir) = rfd::FileDialog::new()
                            .set_directory(&self.new_location)
                            .pick_folder()
                        {
                            self.new_location = dir;
                        }
                    }
                });
                ui.add_space(12.0);
                ui.separator();
                ui.add_space(8.0);

                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Create site").size(11.5))
                                .min_size(Vec2::new(104.0, 26.0)),
                        )
                        .clicked()
                    {
                        self.create_site();
                    }
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Cancel").size(11.5))
                                .min_size(Vec2::new(70.0, 26.0)),
                        )
                        .clicked()
                    {
                        self.show_new_site = false;
                    }
                });
            });
        if !open {
            self.show_new_site = false;
        }
    }
}

/// Line-art folder/file glyphs used by the Quick Start tiles. They are drawn
/// from simple geometry so the grid keeps the same weight at any window size.
fn quickstart_icon(p: &egui::Painter, tile: Rect, kind: usize) {
    let c = tile.center();
    let line = Stroke::new(1.2, Color32::from_gray(0xb4));
    let faint = Stroke::new(1.0, Color32::from_gray(0x8a));
    let ink = Color32::from_gray(0xc4);

    if kind == 0 {
        // Bootstrap: a browser frame with a header and a small layout grid.
        let f = Rect::from_center_size(c, Vec2::new(76.0, 58.0));
        p.rect_stroke(f, 0.0, line, StrokeKind::Inside);
        p.line_segment(
            [
                Pos2::new(f.left(), f.top() + 14.0),
                Pos2::new(f.right(), f.top() + 14.0),
            ],
            line,
        );
        p.rect_filled(
            Rect::from_min_size(
                Pos2::new(f.left() + 8.0, f.top() + 21.0),
                Vec2::new(26.0, 4.0),
            ),
            0,
            ink,
        );
        p.rect_stroke(
            Rect::from_min_size(
                Pos2::new(f.left() + 8.0, f.top() + 31.0),
                Vec2::new(60.0, 16.0),
            ),
            0,
            faint,
            StrokeKind::Inside,
        );
        for i in 0..3 {
            let x = f.left() + 8.0 + i as f32 * 21.0;
            p.rect_stroke(
                Rect::from_min_size(Pos2::new(x, f.top() + 31.0), Vec2::new(18.0, 16.0)),
                0,
                faint,
                StrokeKind::Inside,
            );
        }
        return;
    }

    if kind == 8 {
        // Site Setup: a small sitemap.
        let top = Rect::from_center_size(Pos2::new(c.x, c.y - 28.0), Vec2::new(32.0, 16.0));
        p.rect_stroke(top, 0.0, line, StrokeKind::Inside);
        let stem = c.y - 6.0;
        p.line_segment([Pos2::new(c.x, top.bottom()), Pos2::new(c.x, stem)], line);
        p.line_segment(
            [Pos2::new(c.x - 38.0, stem), Pos2::new(c.x + 38.0, stem)],
            line,
        );
        for dx in [-38.0f32, 0.0, 38.0] {
            p.line_segment(
                [Pos2::new(c.x + dx, stem), Pos2::new(c.x + dx, stem + 12.0)],
                line,
            );
            p.rect_stroke(
                Rect::from_min_size(
                    Pos2::new(c.x + dx - 15.0, stem + 12.0),
                    Vec2::new(30.0, 15.0),
                ),
                0.0,
                line,
                StrokeKind::Inside,
            );
        }
        return;
    }

    if kind == 9 {
        // SVG: bezier nodes joined by a curve.
        let a = Pos2::new(c.x - 34.0, c.y - 22.0);
        let b = Pos2::new(c.x + 30.0, c.y + 18.0);
        p.add(egui::Shape::CubicBezier(
            egui::epaint::CubicBezierShape::from_points_stroke(
                [
                    a,
                    Pos2::new(c.x - 6.0, c.y - 50.0),
                    Pos2::new(c.x + 4.0, c.y + 44.0),
                    b,
                ],
                false,
                Color32::TRANSPARENT,
                line,
            ),
        ));
        p.rect_stroke(
            Rect::from_center_size(a, Vec2::splat(11.0)),
            1.0,
            line,
            StrokeKind::Inside,
        );
        p.rect_stroke(
            Rect::from_center_size(b, Vec2::splat(11.0)),
            1.0,
            line,
            StrokeKind::Inside,
        );
        p.circle_filled(Pos2::new(c.x - 18.0, c.y - 4.0), 4.0, ink);
        p.circle_filled(Pos2::new(c.x + 16.0, c.y + 2.0), 4.0, ink);
        return;
    }

    let doc = Rect::from_center_size(c, Vec2::new(54.0, 66.0));
    let fold = 13.0;
    p.add(egui::Shape::closed_line(
        vec![
            Pos2::new(doc.left(), doc.top()),
            Pos2::new(doc.right() - fold, doc.top()),
            Pos2::new(doc.right(), doc.top() + fold),
            Pos2::new(doc.right(), doc.bottom()),
            Pos2::new(doc.left(), doc.bottom()),
        ],
        line,
    ));
    p.line_segment(
        [
            Pos2::new(doc.right() - fold, doc.top()),
            Pos2::new(doc.right() - fold, doc.top() + fold),
        ],
        line,
    );
    p.line_segment(
        [
            Pos2::new(doc.right() - fold, doc.top() + fold),
            Pos2::new(doc.right(), doc.top() + fold),
        ],
        line,
    );

    let (glyph, size) = match kind {
        1 => ("{}", 19.0),
        2 => ("</>", 15.0),
        3 => ("JS", 15.0),
        5 => ("<?>", 13.0),
        10 => ("</>", 15.0),
        _ => ("#", 20.0),
    };
    p.text(
        Pos2::new(c.x, c.y + 9.0),
        Align2::CENTER_CENTER,
        glyph,
        FontId::monospace(size),
        ink,
    );
}

/// A small mock page for a starter template tile: a pale sheet with a header,
/// a couple of text lines and one of four generic content layouts.
fn template_thumb(p: &egui::Painter, r: Rect, i: usize) {
    let g = |v: u8| Color32::from_gray(v);
    p.rect_filled(r, 1, g(0xd8));
    let page = r.shrink2(Vec2::new(r.width() * 0.10, r.height() * 0.07));
    p.rect_filled(page, 0, g(0xf1));
    let accent = match i {
        0..=2 => Color32::from_rgb(0x4b, 0x9c, 0xb4),
        3..=8 => Color32::from_rgb(0x6d, 0x86, 0x96),
        9..=11 => Color32::from_rgb(0x8d, 0x90, 0x94),
        _ => Color32::from_rgb(0x6f, 0x8f, 0x6a),
    };
    let cw = page.width();
    let ch = page.height();

    if i <= 2 || i == 4 || i == 8 || i == 12 {
        p.rect_filled(
            Rect::from_min_size(page.min, Vec2::new(cw, ch * 0.12)),
            0,
            accent,
        );
    } else {
        p.rect_filled(
            Rect::from_min_size(
                Pos2::new(page.left(), page.top() + 6.0),
                Vec2::new(cw * 0.5, 3.0),
            ),
            0,
            g(0x8a),
        );
    }

    let mut y = page.top() + ch * 0.16;
    p.rect_filled(
        Rect::from_min_size(
            Pos2::new(page.left() + cw * 0.12, y),
            Vec2::new(cw * 0.55, 3.0),
        ),
        0,
        g(0x70),
    );
    y += 7.0;
    p.rect_filled(
        Rect::from_min_size(
            Pos2::new(page.left() + cw * 0.12, y),
            Vec2::new(cw * 0.72, 2.0),
        ),
        0,
        g(0xa8),
    );
    y += 10.0;

    match i % 4 {
        0 => {
            for k in 0..3 {
                let x = page.left() + cw * 0.10 + k as f32 * cw * 0.27;
                let card = Rect::from_min_size(Pos2::new(x, y), Vec2::new(cw * 0.22, ch * 0.30));
                p.rect_filled(card, 0, g(0xc9));
                p.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(card.left(), card.bottom() + 4.0),
                        Vec2::new(card.width() * 0.8, 2.0),
                    ),
                    0,
                    g(0x9a),
                );
            }
        }
        1 => {
            p.rect_filled(
                Rect::from_min_size(
                    Pos2::new(page.left() + cw * 0.10, y),
                    Vec2::new(cw * 0.8, ch * 0.22),
                ),
                0,
                g(0xbf),
            );
            let y2 = y + ch * 0.26;
            for k in 0..2 {
                let x = page.left() + cw * 0.10 + k as f32 * cw * 0.42;
                p.rect_filled(
                    Rect::from_min_size(Pos2::new(x, y2), Vec2::new(cw * 0.38, 2.0)),
                    0,
                    g(0x9a),
                );
                p.rect_filled(
                    Rect::from_min_size(Pos2::new(x, y2 + 5.0), Vec2::new(cw * 0.30, 2.0)),
                    0,
                    g(0xb8),
                );
            }
        }
        2 => {
            let cx = page.center().x;
            p.rect_filled(
                Rect::from_min_size(Pos2::new(cx - cw * 0.25, y), Vec2::new(cw * 0.5, 4.0)),
                0,
                g(0x86),
            );
            p.rect_filled(
                Rect::from_min_size(Pos2::new(cx - cw * 0.20, y + 8.0), Vec2::new(cw * 0.4, 2.0)),
                0,
                g(0xac),
            );
            p.rect_filled(
                Rect::from_min_size(
                    Pos2::new(cx - cw * 0.12, y + 16.0),
                    Vec2::new(cw * 0.24, 8.0),
                ),
                0,
                accent,
            );
            p.rect_filled(
                Rect::from_min_size(
                    Pos2::new(page.left() + cw * 0.10, y + 34.0),
                    Vec2::new(cw * 0.8, ch * 0.16),
                ),
                0,
                g(0xc9),
            );
        }
        _ => {
            for k in 0..6 {
                let col = k % 3;
                let row = k / 3;
                let x = page.left() + cw * 0.10 + col as f32 * cw * 0.27;
                let yy = y + row as f32 * ch * 0.18;
                let cell = Rect::from_min_size(Pos2::new(x, yy), Vec2::new(cw * 0.22, ch * 0.12));
                p.rect_filled(cell, 0, g(0xcf));
                p.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(x, yy + cell.height() + 2.0),
                        Vec2::new(cw * 0.18, 2.0),
                    ),
                    0,
                    accent,
                );
            }
        }
    }

    p.rect_filled(
        Rect::from_min_size(
            Pos2::new(page.left(), page.bottom() - ch * 0.10),
            Vec2::new(cw, ch * 0.10),
        ),
        0,
        g(0xc0),
    );
}

/// One accordion heading in the CSS Designer: a dim plus/minus pair and the
/// section name, separated from the block below by a hairline.
fn css_section_header(p: &egui::Painter, r: Rect, title: &str) {
    theme::vgrad(
        p,
        r,
        Color32::from_rgb(0x2e, 0x31, 0x37),
        Color32::from_rgb(0x25, 0x27, 0x2c),
    );
    p.line_segment(
        [r.left_top(), r.right_top()],
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 14)),
    );
    p.line_segment(
        [r.left_bottom(), r.right_bottom()],
        Stroke::new(1.0, Color32::from_rgb(0x18, 0x1a, 0x1d)),
    );
    p.text(
        Pos2::new(r.left() + 18.0, r.center().y),
        Align2::CENTER_CENTER,
        "+",
        FontId::proportional(14.0),
        Color32::from_gray(0x66),
    );
    p.text(
        Pos2::new(r.left() + 34.0, r.center().y),
        Align2::CENTER_CENTER,
        "—",
        FontId::proportional(9.0),
        Color32::from_gray(0x66),
    );
    p.text(
        Pos2::new(r.left() + 46.0, r.center().y),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(12.0),
        Color32::from_gray(0xb4),
    );
}

/// Asset-category glyphs down the left edge of the Library view.
fn library_icon(p: &egui::Painter, c: Pos2, kind: usize) {
    let s = Stroke::new(1.0, Color32::from_gray(0x9a));
    match kind {
        0 => {
            let r = Rect::from_center_size(c, Vec2::new(12.0, 10.0));
            p.rect_stroke(r, 1.0, s, StrokeKind::Inside);
            p.circle_filled(
                Pos2::new(r.left() + 3.5, r.top() + 3.0),
                1.2,
                Color32::from_gray(0x9a),
            );
            p.line_segment(
                [
                    Pos2::new(r.left() + 1.5, r.bottom() - 1.5),
                    Pos2::new(r.center().x, r.top() + 4.0),
                ],
                s,
            );
            p.line_segment(
                [
                    Pos2::new(r.center().x, r.top() + 4.0),
                    Pos2::new(r.right() - 1.5, r.bottom() - 1.5),
                ],
                s,
            );
        }
        1 => {
            let r = Rect::from_center_size(c, Vec2::new(12.0, 10.0));
            p.rect_stroke(r, 0.0, s, StrokeKind::Inside);
            for i in 1..3 {
                let fx = r.left() + r.width() * i as f32 / 3.0;
                p.line_segment([Pos2::new(fx, r.top()), Pos2::new(fx, r.bottom())], s);
                let fy = r.top() + r.height() * i as f32 / 3.0;
                p.line_segment([Pos2::new(r.left(), fy), Pos2::new(r.right(), fy)], s);
            }
        }
        2 => {
            p.circle_stroke(Pos2::new(c.x - 3.0, c.y), 3.0, s);
            p.circle_stroke(Pos2::new(c.x + 3.0, c.y), 3.0, s);
        }
        3 => {
            let r = Rect::from_center_size(c, Vec2::new(9.0, 12.0));
            p.rect_stroke(r, 1.0, s, StrokeKind::Inside);
            for i in 1..4 {
                let y = r.top() + i as f32 * 2.8;
                p.line_segment(
                    [Pos2::new(r.left() + 2.0, y), Pos2::new(r.right() - 2.0, y)],
                    s,
                );
            }
        }
        4 => {
            let r = Rect::from_center_size(c, Vec2::new(13.0, 9.0));
            p.rect_stroke(r, 1.0, s, StrokeKind::Inside);
            p.line_segment(
                [
                    Pos2::new(r.left() + 3.0, r.top() - 2.0),
                    Pos2::new(r.left() + 7.0, r.top() - 2.0),
                ],
                s,
            );
        }
        5 => {
            let r = Rect::from_center_size(c, Vec2::new(10.0, 12.0));
            p.rect_stroke(r, 1.0, s, StrokeKind::Inside);
            for i in 0..3 {
                let y = r.top() + 3.0 + i as f32 * 3.0;
                p.line_segment(
                    [Pos2::new(r.left() + 1.0, y), Pos2::new(r.right() - 1.0, y)],
                    s,
                );
            }
        }
        _ => {
            let r = Rect::from_center_size(c, Vec2::new(11.0, 11.0));
            p.rect_stroke(r, 1.0, s, StrokeKind::Inside);
            p.line_segment(
                [
                    Pos2::new(r.left() + 3.0, r.top()),
                    Pos2::new(r.left() + 3.0, r.bottom()),
                ],
                s,
            );
        }
    }
}

/// Tiny toolbar glyphs at the foot of the Library table.
fn library_tool_icon(p: &egui::Painter, c: Pos2, kind: &str) {
    let s = Stroke::new(1.0, Color32::from_gray(0x9a));
    match kind {
        "refresh" => {
            p.circle_stroke(c, 4.5, s);
            p.line_segment(
                [
                    Pos2::new(c.x + 3.0, c.y - 4.0),
                    Pos2::new(c.x + 5.0, c.y - 4.0),
                ],
                s,
            );
            p.line_segment(
                [
                    Pos2::new(c.x + 5.0, c.y - 4.0),
                    Pos2::new(c.x + 5.0, c.y - 2.0),
                ],
                s,
            );
        }
        "plus" => {
            p.line_segment([Pos2::new(c.x - 4.0, c.y), Pos2::new(c.x + 4.0, c.y)], s);
            p.line_segment([Pos2::new(c.x, c.y - 4.0), Pos2::new(c.x, c.y + 4.0)], s);
        }
        "copy" => {
            let a = Rect::from_center_size(Pos2::new(c.x - 1.5, c.y - 1.5), Vec2::new(7.0, 8.0));
            p.rect_stroke(a, 1.0, s, StrokeKind::Inside);
            let b = Rect::from_center_size(Pos2::new(c.x + 1.5, c.y + 1.5), Vec2::new(7.0, 8.0));
            p.rect_stroke(b, 1.0, s, StrokeKind::Inside);
        }
        _ => {
            p.line_segment(
                [
                    Pos2::new(c.x - 4.0, c.y - 3.0),
                    Pos2::new(c.x + 4.0, c.y - 3.0),
                ],
                s,
            );
            let r = Rect::from_center_size(Pos2::new(c.x, c.y + 1.0), Vec2::new(6.0, 7.0));
            p.rect_stroke(r, 0.0, s, StrokeKind::Inside);
            p.line_segment(
                [
                    Pos2::new(c.x - 2.0, c.y + 3.5),
                    Pos2::new(c.x + 2.0, c.y + 3.5),
                ],
                s,
            );
        }
    }
}

/// Neutral starter pages for the native New Site flow. They are deliberately

/// plain so every tag and rule is easy to find in the editor.
pub fn starter_files(name: &str, starter: Starter) -> (String, String, String) {
    let safe = name
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let title = match starter {
        Starter::Blank => "Blank page",
        Starter::Portfolio => "Portfolio",
        Starter::Shop => "Small shop",
    };

    let body = match starter {
        Starter::Blank => {
            r##"<header class="site-header">
  <a class="logo" href="index.html">SITE NAME</a>
  <nav class="site-nav">
    <a href="#work">Work</a>
    <a href="#about">About</a>
    <a href="#contact">Contact</a>
  </nav>
</header>
<main>
  <section class="hero">
    <p class="eyebrow">START HERE</p>
    <h1>Make something clear, calm and useful.</h1>
    <p class="lede">A small page to grow into a whole site. Change the words, the colours and the layout in the editor.</p>
    <a class="button" href="#work">See the work</a>
  </section>
  <section id="work" class="section">
    <h2>Work</h2>
    <p>Replace this paragraph with a short description of what you do.</p>
  </section>
  <section id="about" class="section">
    <h2>About</h2>
    <p>Two or three sentences about the person or studio behind the site.</p>
  </section>
</main>
<footer id="contact" class="site-footer">
  <p>SITE NAME — built with WebCraft.</p>
</footer>"##
        }
        Starter::Portfolio => {
            r##"<header class="site-header">
  <a class="logo" href="index.html">SITE NAME</a>
  <nav class="site-nav">
    <a href="#work">Work</a>
    <a href="#about">About</a>
    <a href="#contact">Contact</a>
  </nav>
</header>
<main>
  <section class="hero">
    <p class="eyebrow">PORTFOLIO</p>
    <h1>Selected work, quietly presented.</h1>
    <p class="lede">Use this space for a one-line introduction, then let the work speak.</p>
  </section>
  <section id="work" class="section">
    <h2>Selected work</h2>
    <div class="cards">
      <article class="card"><h3>Project one</h3><p>Brand, layout and build.</p></article>
      <article class="card"><h3>Project two</h3><p>Editorial design for the web.</p></article>
      <article class="card"><h3>Project three</h3><p>A small site with a long life.</p></article>
    </div>
  </section>
  <section id="about" class="section">
    <h2>About</h2>
    <p>Independent designer and developer. Available for considered projects.</p>
  </section>
</main>
<footer id="contact" class="site-footer">
  <p>SITE NAME — hello@example.com</p>
</footer>"##
        }
        Starter::Shop => {
            r##"<header class="site-header">
  <a class="logo" href="index.html">SITE NAME</a>
  <nav class="site-nav">
    <a href="#shop">Shop</a>
    <a href="#about">About</a>
    <a href="#contact">Contact</a>
  </nav>
</header>
<main>
  <section class="hero">
    <p class="eyebrow">NEW SEASON</p>
    <h1>A few good things.</h1>
    <p class="lede">A compact shop starter with room for a feature and a product grid.</p>
    <a class="button" href="#shop">Browse the shop</a>
  </section>
  <section id="shop" class="section">
    <h2>In the shop</h2>
    <div class="cards">
      <article class="card"><h3>Item one</h3><p>£24.00</p></article>
      <article class="card"><h3>Item two</h3><p>£38.00</p></article>
      <article class="card"><h3>Item three</h3><p>£16.00</p></article>
    </div>
  </section>
  <section id="about" class="section">
    <h2>About</h2>
    <p>Small-batch goods, packed and posted from one place.</p>
  </section>
</main>
<footer id="contact" class="site-footer">
  <p>SITE NAME — orders@example.com</p>
</footer>"##
        }
    };

    let html = format!(
        r##"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8" />
<title>{safe}</title>
<meta name="viewport" content="width=device-width, initial-scale=1" />
<link href="styles.css" rel="stylesheet" />
</head>
<body>
{body}
</body>
</html>
"##
    );

    let css = r##"* { box-sizing: border-box; }
body {
  margin: 0;
  background-color: #f2efe9;
  color: #23201c;
  font-family: Georgia, serif;
  font-size: 16px;
  line-height: 1.55;
}
.site-header {
  display: flex;
  justify-content: space-between;
  align-items: center;
  padding: 22px 40px;
  border-bottom: 1px solid #d8d2c7;
}
.logo {
  color: #23201c;
  font-size: 13px;
  letter-spacing: 2px;
  text-decoration: none;
}
.site-nav a {
  margin-left: 22px;
  color: #4a453d;
  font-size: 13px;
  text-decoration: none;
}
.hero {
  max-width: 760px;
  padding: 76px 40px 64px;
}
.eyebrow {
  margin: 0 0 14px;
  font-size: 10px;
  letter-spacing: 2px;
  color: #8a6b45;
}
h1 {
  margin: 0 0 18px;
  font-size: 44px;
  line-height: 1.08;
  font-weight: normal;
}
.lede {
  max-width: 520px;
  margin: 0 0 26px;
  color: #5d574d;
}
.button {
  display: inline-block;
  padding: 10px 18px;
  border: 1px solid #23201c;
  color: #23201c;
  font-size: 12px;
  letter-spacing: 1px;
  text-decoration: none;
}
.section {
  max-width: 900px;
  padding: 34px 40px;
  border-top: 1px solid #d8d2c7;
}
h2 {
  margin: 0 0 12px;
  font-size: 24px;
  font-weight: normal;
}
.cards {
  display: flex;
  gap: 16px;
}
.card {
  flex: 1;
  padding: 18px;
  background-color: #e8e3d9;
  border: 1px solid #d8d2c7;
}
.card h3 {
  margin: 0 0 6px;
  font-size: 16px;
  font-weight: normal;
}
.card p {
  margin: 0;
  color: #6a6358;
  font-size: 13px;
}
.site-footer {
  padding: 26px 40px;
  border-top: 1px solid #d8d2c7;
  color: #7a7367;
  font-size: 11px;
}
"##;
    (html, css.to_string(), title.to_string())
}
