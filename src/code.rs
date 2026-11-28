//! Code view: tokenised, editable source with a line-number gutter and the
//! same byte spans the live preview uses.

use dw_engine::NToken;
use egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat};
use egui::{
    Align, Align2, Color32, FontId, Frame, Margin, Pos2, Rect, ScrollArea, Sense, Stroke, TextEdit,
    Ui, Vec2,
};
use egui::text_edit::TextEditState;
use ropey::Rope;

use crate::theme;

pub struct EditorInfo {
    pub changed: bool,
    pub clicked: bool,
    pub caret: usize,
    pub line: usize,
    pub col: usize,
}

fn color_for(kind: &str) -> Color32 {
    match kind {
        "tag" => theme::SYN_TAG,
        "attr" => theme::SYN_ATTR,
        "value" => theme::SYN_VALUE,
        "comment" => theme::SYN_COMMENT,
        "doctype" => theme::SYN_DOCTYPE,
        "sel" => theme::SYN_SEL,
        "prop" => theme::SYN_PROP,
        "atrule" => theme::SYN_ATRULE,
        "number" => theme::SYN_NUMBER,
        "php" => theme::SYN_PHP,
        "punct" => theme::SYN_PUNCT,
        _ => theme::SYN_TEXT,
    }
}

fn build_job(
    text: &str,
    tokens: &[NToken],
    wrap: f32,
    line_height: f32,
    php_syntax: bool,
) -> LayoutJob {
    let font = FontId::monospace(theme::code_size());
    let mut job = LayoutJob {
        wrap: egui::text::TextWrapping {
            max_width: wrap,
            ..Default::default()
        },
        ..Default::default()
    };

    let fmt = |color: Color32| TextFormat {
        font_id: font.clone(),
        color,
        line_height: Some(line_height),
        ..Default::default()
    };

    let mut last = 0usize;
    let mut push = |from: usize, to: usize, color: Color32, job: &mut LayoutJob| {
        if to <= from {
            return;
        }
        if let Some(slice) = text.get(from..to) {
            if !slice.is_empty() {
                job.append(slice, 0.0, fmt(color));
            }
        }
    };

    for tok in tokens {
        if tok.start < last || tok.end > text.len() || tok.start >= tok.end {
            continue;
        }
        push(last, tok.start, theme::SYN_TEXT, &mut job);
        let kind = if !php_syntax && tok.kind == "php" { "text" } else { tok.kind.as_str() };
        push(tok.start, tok.end, color_for(kind), &mut job);
        last = tok.end;
    }
    push(last, text.len(), theme::SYN_TEXT, &mut job);

    if job.sections.is_empty() {
        job.append("", 0.0, fmt(theme::SYN_TEXT));
    }
    job
}

/// Byte offset → character index. The rope keeps this O(log n) on big pages.
fn char_index(rope: &Rope, byte: usize) -> usize {
    rope.byte_to_char(byte.min(rope.len_bytes()))
}

/// Draw the source view. Returns editing/caret info for the status bar.
pub fn code_editor(
    ui: &mut Ui,
    text: &mut String,
    tokens: &[NToken],
    reveal: Option<(usize, usize)>,
    scroll_to_line: Option<usize>,
    php_syntax: bool,
) -> EditorInfo {
    let font = FontId::monospace(theme::code_size());
    let row_h = ui.fonts_mut(|f| f.row_height(&font));
    let line_h = row_h + ui.spacing().extra_text_line_spacing;
    let char_w = ui
        .fonts_mut(|f| {
            f.layout_no_wrap(
                "MMMMMMMMMM".to_string(),
                font.clone(),
                Color32::WHITE,
            )
            .size()
            .x
                / 10.0
        })
        .max(5.0);

    // One rope per frame backs the line gutter and the caret read-out: line
    // counts and byte↔char lookups stay cheap even for long PHP pages.
    let rope = Rope::from_str(text);
    let lines = rope.len_lines();
    let longest = rope
        .lines()
        .map(|line| {
            let n = line.len_chars();
            if n > 0 && line.char(n - 1) == '\n' {
                n - 1
            } else {
                n
            }
        })
        .max()
        .unwrap_or(0);
    let digits = lines.to_string().len().max(2);
    let gutter_w = (digits as f32 * char_w + 18.0).max(38.0);

    let id = ui.make_persistent_id("dw_code_editor");

    if let Some((start, end)) = reveal {
        let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
        let cs = char_index(&rope, start);
        let ce = char_index(&rope, end);
        state
            .cursor
            .set_char_range(Some(CCursorRange::two(CCursor::new(cs), CCursor::new(ce))));
        state.store(ui.ctx(), id);
    }

    let avail_w = ui.available_width().max(120.0);
    let editor_w = (longest as f32 * char_w + 28.0).max(avail_w - gutter_w);

    let mut area = ScrollArea::both()
        .id_salt("dw_code_scroll")
        .auto_shrink([false, false])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded);

    if let Some(line) = scroll_to_line {
        let y = ((line.saturating_sub(1)) as f32 * line_h - 40.0).max(0.0);
        area = area.vertical_scroll_offset(y);
    }

    let mut info = EditorInfo {
        changed: false,
        clicked: false,
        caret: 0,
        line: 1,
        col: 1,
    };

    area.show(ui, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        // A small top inset keeps line 1 clear of the document-tab divider,
        // the way the source view sits in the reference.
        ui.add_space(8.0);
        ui.horizontal_top(|ui| {
            let total_h = (lines as f32 * line_h + 10.0).max(ui.available_height());
            let (gutter, _) = ui.allocate_exact_size(Vec2::new(gutter_w, total_h), Sense::hover());
            let painter = ui.painter();
            painter.rect_filled(gutter, 0.0, theme::gutter_bg());
            painter.line_segment(
                [gutter.right_top(), gutter.right_bottom()],
                Stroke::new(1.0, theme::BORDER),
            );
            for i in 0..lines {
                let y = gutter.top() + 5.0 + i as f32 * line_h;
                if y > gutter.bottom() {
                    break;
                }
                let is_tens = (i + 1) % 10 == 0;
                let color = if is_tens {
                    Color32::from_rgb(0x9a, 0x9a, 0x9a)
                } else {
                    theme::TEXT_FAINT
                };
                painter.text(
                    Pos2::new(gutter.right() - 7.0, y),
                    Align2::RIGHT_TOP,
                    (i + 1).to_string(),
                    FontId::monospace(11.0),
                    color,
                );
            }

            let token_copy = tokens.to_vec();
            let mut layouter = |ui: &Ui, buf: &dyn egui::TextBuffer, wrap: f32| {
                let job = build_job(buf.as_str(), &token_copy, wrap, line_h, php_syntax);
                ui.fonts_mut(|f| f.layout_job(job))
            };

            let out = TextEdit::multiline(text)
                .id_salt("dw_code_editor")
                .font(font.clone())
                .code_editor()
                .frame(Frame::NONE)
                .margin(Margin::ZERO)
                .desired_width(editor_w)
                .desired_rows(1)
                .layouter(&mut layouter)
                .show(ui);

            info.changed = out.response.response.changed();
            info.clicked = out.response.response.clicked();

            let caret = out.cursor_range.map(|r| r.primary.index.0).unwrap_or(0);
            let clamped = caret.min(rope.len_chars());
            info.caret = clamped;
            let caret_byte = rope.char_to_byte(clamped);
            let caret_line = rope.byte_to_line(caret_byte);
            info.line = caret_line + 1;
            info.col = rope
                .byte_slice(rope.line_to_byte(caret_line)..caret_byte)
                .len_chars()
                + 1;

            if info.changed {
                ui.ctx().request_repaint();
            }
        });
    });

    info
}

/// Small utility used by panels to draw an empty gutter rectangle.
pub fn fill(ui: &Ui, rect: Rect, color: Color32) {
    ui.painter().rect_filled(rect, 0.0, color);
}

/// Align helper shared by status/toolbar drawing.
pub fn centered_text(ui: &Ui, rect: Rect, text: &str, size: f32, color: Color32, align: Align) {
    let pos = match align {
        Align::Min => Pos2::new(rect.left(), rect.center().y),
        Align::Center => rect.center(),
        Align::Max => Pos2::new(rect.right(), rect.center().y),
    };
    let anchor = match align {
        Align::Min => Align2::LEFT_CENTER,
        Align::Center => Align2::CENTER_CENTER,
        Align::Max => Align2::RIGHT_CENTER,
    };
    ui.painter()
        .text(pos, anchor, text, FontId::proportional(size), color);
}
