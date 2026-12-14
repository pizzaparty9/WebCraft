//! Live view for the native app.
//!
//! This is a small CSS box-model painter: it parses the document with the same
//! Rust engine as the code view, resolves the CSS cascade, computes boxes, and
//! paints them with egui. Every painted box remembers its source node, which is
//! what makes "click the page to select the code" work.

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use dw_engine::{NNode, NRule, api_css_rules, api_dom};
use egui::{
    Align2, Color32, FontFamily, FontId, Key, Pos2, Rect, Sense, Stroke, StrokeKind, TextureHandle,
    TextureOptions, Ui, Vec2, vec2,
};

use crate::dom::DomTree;
use crate::theme;

#[derive(Clone, Debug, Default)]
pub struct Style {
    map: HashMap<String, String>,
}

impl Style {
    fn get(&self, key: &str) -> Option<&str> {
        self.map.get(key).map(|s| s.as_str())
    }
    fn set(&mut self, key: &str, value: &str) {
        // `!important` is a cascade hint, not part of the value. Dropping it
        // here keeps lengths, colours and background URLs parseable; the
        // static preview applies the winning declaration in source order.
        let value = value.trim();
        let value = value
            .strip_suffix("!important")
            .or_else(|| value.strip_suffix("!IMPORTANT"))
            .unwrap_or(value)
            .trim();
        self.map.insert(key.to_string(), value.to_string());
    }
}

#[derive(Clone)]
pub struct HitBox {
    pub node: usize,
    /// Screen-space rectangle, already clipped to the preview pane.
    pub rect: Rect,
    /// The same rectangle in page coordinates (before zoom).
    pub page_rect: Rect,
    pub label: String,
    pub depth: usize,
    /// Resolved CSS `position` value for this box.
    pub position: String,
    /// True when the box is an image (an <img> or a background-image), used
    /// by the Alt-snap-to-image drag shortcut.
    pub is_image: bool,
}

/// A drag in progress. The preview fills `page_rect`/`position`; the app fills
/// `base_left`/`base_top` from the element's inline or matched CSS.
#[derive(Clone, Debug)]
pub struct DragState {
    pub node: usize,
    pub start_pointer: Pos2,
    pub page_rect: Rect,
    pub position: String,
    pub base_left: f32,
    pub base_top: f32,
}

/// A resize in progress. The preview measures pointer movement against the
/// original page-space size; the app writes the result back as inline CSS.
#[derive(Clone, Debug)]
pub struct ResizeState {
    pub node: usize,
    /// 0=e, 1=s, 2=w, 3=n, 4=nw, 5=ne, 6=sw, 7=se
    pub dir: u8,
    pub start: Pos2,
    pub orig_w: f32,
    pub orig_h: f32,
    pub orig_left: f32,
    pub orig_top: f32,
    /// true for the west/north edges (moving them shifts left/top)
    pub move_left: bool,
    pub move_top: bool,
}

pub struct ResizeCommit {
    pub node: usize,
    pub width: f32,
    pub height: f32,
    pub left: Option<f32>,
    pub top: Option<f32>,
}

pub struct PreviewOpts<'a> {
    /// User-created guides in page pixels (vertical, horizontal).
    pub guides: &'a [(f32, bool)],
    /// 1.0 = fit page to pane; multiplied into the auto scale.
    pub user_zoom: f32,
    /// Device-mode width override (tablet/phone).
    pub viewport_w: Option<f32>,
    /// Dashed outlines around every element.
    pub visual_aids: bool,
    /// 8px grid overlay.
    pub layout_grid: bool,
    /// false = inert compare pane (no clicks, no hover, no selection).
    pub interactive: bool,
    /// true = plain Live view: no select/hover chrome at all.
    pub live_mode: bool,
    /// Snap dragged elements to the guides (the footer "Snap" toggle).
    pub snap_guides: bool,
    /// Round moves and resizes to a 10 px grid (the footer "10px" toggle).
    pub snap_grid: bool,
    /// Guide lines are on screen (rulers on), so pointer presses can grab them.
    pub guides_visible: bool,
    /// App stylesheet cache generation; only changes when a CSS file is saved
    /// or the site is rescanned, so linked sheets never hit disk per frame.
    pub linked_generation: u64,
}

impl<'a> Default for PreviewOpts<'a> {
    fn default() -> Self {
        Self {
            guides: &[],
            user_zoom: 1.0,
            viewport_w: None,
            visual_aids: false,
            layout_grid: false,
            interactive: true,
            live_mode: false,
            snap_guides: true,
            snap_grid: false,
            guides_visible: true,
            linked_generation: 0,
        }
    }
}

pub struct PreviewResult {
    pub boxes: Vec<HitBox>,
    /// Runtime DOM arena with computed rectangles, used by the canvas mouse
    /// handler for recursive hit-testing and stable node handles.
    pub dom_tree: DomTree,
    pub clicked: Option<usize>,
    pub hovered: Option<usize>,
    pub double_clicked: Option<usize>,
    pub secondary_clicked: Option<usize>,
    pub scale: f32,
    pub page: (f32, f32),
    pub origin: Pos2,
    pub drag_started: Option<usize>,
    /// Total page-space movement since the drag began.
    pub drag_delta: Vec2,
    /// Node and rounded page-space delta, reported once on release.
    pub drag_commit: Option<(usize, f32, f32)>,
    pub drag_released: bool,
    pub drag_cancelled: bool,
    pub resize_commit: Option<ResizeCommit>,
    /// True while a resize drag is in progress (to hide move chrome).
    pub resizing: bool,
    /// Index into `opts.guides` when the pointer went down on a guide line,
    /// so the app can drag the guide instead of an element.
    pub guide_press: Option<usize>,
}

#[derive(Clone, Copy)]
struct Canvas {
    origin: Pos2,
    scale: f32,
    page: Rect,
    view: Rect,
}

impl Canvas {
    fn map(&self, r: Rect) -> Rect {
        Rect::from_min_max(
            self.origin + r.min.to_vec2() * self.scale,
            self.origin + r.max.to_vec2() * self.scale,
        )
    }
    fn point(&self, p: Pos2) -> Pos2 {
        self.origin + p.to_vec2() * self.scale
    }
}

#[allow(clippy::too_many_arguments)]
pub fn show(
    ui: &mut Ui,
    rect: Rect,
    html: &str,
    css: &str,
    selected: Option<usize>,
    drag: &mut Option<DragState>,
    resize: &mut Option<ResizeState>,
    editing: bool,
    root: &Path,
    doc_path: Option<&Path>,
    textures: &mut HashMap<String, Option<TextureHandle>>,
    opts: PreviewOpts<'_>,
) -> PreviewResult {
    let response = ui.allocate_rect(rect, Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, theme::PREVIEW_BACKDROP);

    // Linked stylesheets are read from disk and folded into the CSS used by
    // the painter; browsers do the same, so sliced layouts that keep their
    // slice positions/backgrounds in an external .css render faithfully.
    let (linked_css, linked_bases) =
        linked_stylesheets_cached(html, doc_path, root, opts.linked_generation);
    let css_full = if linked_css.is_empty() {
        css.to_string()
    } else {
        format!("{linked_css}\n{css}")
    };
    let (nodes, _errors) = api_dom(html);
    let rules = api_css_rules(&css_full);

    // Hover styling needs the boxes that the same boxes depend on, so the
    // pointer's element from the previous frame is remembered per canvas.
    // Moving the pointer repaints, which makes the new state appear at once.
    let hover_key = egui::Id::new((
        "dw_preview_hover",
        rect.min.x as i32,
        rect.min.y as i32,
        rect.width() as i32,
        rect.height() as i32,
        nodes.len(),
    ));
    let previous_hover: Option<usize> = ui
        .ctx()
        .data_mut(|d| d.get_persisted::<Option<usize>>(hover_key))
        .flatten();
    let hover_chain = hover_chain_for(&nodes, previous_hover);
    // Rollover pictures are declared in inline handlers such as
    // MM_swapImage('id','','over.gif',1); preloads only warm the cache.
    let (rollovers, preloads) = parse_rollovers(&nodes);

    let Some(body) = nodes
        .iter()
        .position(|n| n.kind == 0 && n.tag.eq_ignore_ascii_case("body"))
    else {
        return PreviewResult {
            boxes: Vec::new(),
            dom_tree: DomTree::default(),
            clicked: None,
            hovered: None,
            double_clicked: None,
            secondary_clicked: None,
            scale: 1.0,
            page: (0.0, 0.0),
            origin: rect.center(),
            drag_started: None,
            drag_delta: Vec2::ZERO,
            drag_commit: None,
            drag_released: false,
            drag_cancelled: false,
            resize_commit: None,
            resizing: resize.is_some(),
            guide_press: None,
        };
    };

    let default = Style::default();
    let body_style = resolve_style(&nodes, &rules, body, &default, &hover_chain);
    let first = first_element_child(&nodes, body);
    let main_style = first
        .map(|id| resolve_style(&nodes, &rules, id, &body_style, &hover_chain))
        .unwrap_or_default();
    let page_w = match opts.viewport_w {
        Some(w) => w.max(280.0),
        None => px_of(&main_style, "width")
            .or_else(|| first.and_then(|id| attr(&nodes[id], "width")).map(parse_px))
            .unwrap_or(1000.0)
            .max(320.0),
    };
    let page_h_est = px_of(&main_style, "height")
        .or_else(|| {
            first
                .and_then(|id| attr(&nodes[id], "height"))
                .map(parse_px)
        })
        .unwrap_or(900.0)
        .max(320.0);

    let make_canvas = |page_h: f32| {
        let inner = rect.shrink(10.0);
        let fit = (inner.width() / page_w).min(inner.height() / page_h);
        let scale = (fit * opts.user_zoom).clamp(0.05, 4.0);
        let size = vec2(page_w * scale, page_h * scale);
        let origin = Pos2::new(
            rect.center().x - size.x / 2.0,
            rect.center().y - size.y / 2.0,
        );
        Canvas {
            origin,
            scale,
            page: Rect::from_min_size(Pos2::ZERO, vec2(page_w, page_h)),
            view: rect,
        }
    };
    let probe_canvas = make_canvas(page_h_est);

    // Images resolve against the open document's folder first (HTML semantics),
    // then the folders of any linked stylesheets (CSS url() semantics), and
    // then the site root. This keeps the preview alive even when a single file
    // was opened outside the site folder, and fixes pages nested in subfolders.
    let mut bases: Vec<PathBuf> = Vec::new();
    if let Some(dir) = doc_path.and_then(|p| p.parent()) {
        bases.push(dir.to_path_buf());
    }
    for dir in linked_bases {
        if !bases.contains(&dir) {
            bases.push(dir);
        }
    }
    let root_buf = root.to_path_buf();
    if !bases.contains(&root_buf) {
        bases.push(root_buf);
    }

    // Load every picture listed by MM_preloadImages now, so the first hover
    // paints the swapped image instead of a placeholder for one frame.
    if opts.interactive {
        for src in &preloads {
            let _ = load_texture(ui.ctx(), &bases, textures, src);
        }
    }

    // The first child used to decide the page height, so a page that starts
    // with a thin banner was clipped at its 320 px minimum. Measure the body's
    // real content height first, then size the sheet so the whole page shows.
    let page_h = {
        let mut probe = Renderer {
            painter: &painter,
            nodes: &nodes,
            rules: &rules,
            canvas: probe_canvas,
            clip: probe_canvas.page,
            boxes: Vec::new(),
            ctx: ui.ctx(),
            bases: &bases,
            textures,
            containing: probe_canvas.page,
            hover_chain: &hover_chain,
            rollovers: &rollovers,
        };
        page_h_est
            .max(probe.preferred_size(body, &body_style, page_w).1)
            .max(320.0)
    };
    let canvas = make_canvas(page_h);
    let scale = canvas.scale;

    // Page sheet with a soft shadow.
    painter.rect_filled(
        canvas.map(canvas.page).translate(vec2(3.0, 3.0)),
        0.0,
        Color32::from_black_alpha(70),
    );
    painter.rect_filled(
        canvas.map(canvas.page),
        0.0,
        parse_color(body_style.get("background-color").unwrap_or("#ffffff"))
            .unwrap_or(Color32::WHITE),
    );

    let mut renderer = Renderer {
        painter: &painter,
        nodes: &nodes,
        rules: &rules,
        canvas,
        clip: canvas.page,
        boxes: Vec::new(),
        ctx: ui.ctx(),
        bases: &bases,
        textures,
        // Absolute boxes resolve against the nearest positioned ancestor.
        // Until one appears, the page's initial containing block is the
        // viewport, exactly as a browser does it.
        containing: canvas.page,
        hover_chain: &hover_chain,
        rollovers: &rollovers,
    };
    let mut flow = 0.0;
    renderer.render_node(body, canvas.page, &default, &mut flow);

    // ------------------------------------------------- overlays
    if opts.layout_grid {
        let step = 8.0 * scale;
        if step >= 3.5 {
            let view = canvas.map(canvas.page);
            let line = Color32::from_rgba_unmultiplied(0, 0, 0, 26);
            let mut x = view.left();
            let mut guard = 0;
            while x < view.right() && guard < 800 {
                painter.vline(x, view.top()..=view.bottom(), Stroke::new(1.0, line));
                x += step;
                guard += 1;
            }
            let mut y = view.top();
            guard = 0;
            while y < view.bottom() && guard < 800 {
                painter.hline(view.left()..=view.right(), y, Stroke::new(1.0, line));
                y += step;
                guard += 1;
            }
        }
    }

    if opts.visual_aids {
        for b in &renderer.boxes {
            let color = Color32::from_rgba_unmultiplied(0xd8, 0x5a, 0xd8, 120);
            painter.rect_stroke(b.rect, 0.0, Stroke::new(1.0, color), StrokeKind::Inside);
        }
    }

    let pointer = ui
        .ctx()
        .pointer_interact_pos()
        .or_else(|| ui.ctx().pointer_hover_pos());
    // The painted boxes are folded into a real parent/child arena so the mouse
    // handler can recurse from the document root and return the deepest node.
    let dom_tree = DomTree::build(&nodes, &renderer.boxes);
    let hit = |p: Pos2| {
        dom_tree
            .hit(p)
            .and_then(|id| dom_tree.node(id))
            .map(|n| n.source)
    };

    let pointer_hit = if opts.interactive {
        pointer.and_then(|p| {
            if !rect.contains(p) {
                return None;
            }
            hit(p)
        })
    } else {
        None
    };
    if pointer_hit != previous_hover {
        ui.ctx()
            .data_mut(|d| d.insert_persisted(hover_key, pointer_hit));
        // The hover styles are one frame behind the pointer by design; ask for
        // the repaint that shows them now.
        ui.ctx().request_repaint();
    }

    let hovered = if opts.interactive && !opts.live_mode {
        pointer_hit
    } else {
        None
    };

    let clicked = if opts.interactive && !opts.live_mode && response.clicked() {
        pointer.and_then(hit).filter(|id| *id != body)
    } else {
        None
    };

    let secondary_clicked = if opts.interactive && !opts.live_mode && response.secondary_clicked() {
        pointer.and_then(hit)
    } else {
        None
    };

    let double_clicked = if opts.interactive && response.double_clicked() && !editing {
        pointer.and_then(hit)
    } else {
        None
    };

    // ------------------------------------------------- resize handles
    let selected_box = selected.and_then(|id| {
        renderer
            .boxes
            .iter()
            .rev()
            .find(|b| b.node == id)
            .map(|b| (id, b.rect, b.page_rect))
    });
    let handles = selected_box
        .filter(|_| opts.interactive && !editing && !opts.live_mode)
        .map(|(_, r, _)| resize_handles(r))
        .unwrap_or_default();
    let mut resize_commit = None;
    let mut resize_started = false;
    if resize.is_none() && !editing && opts.interactive && response.drag_started() {
        if let (Some(p), Some((id, _, page_rect))) = (pointer, selected_box) {
            for (dir, hrect) in &handles {
                if hrect.contains(p) {
                    *resize = Some(ResizeState {
                        node: id,
                        dir: *dir,
                        start: p,
                        orig_w: page_rect.width(),
                        orig_h: page_rect.height(),
                        orig_left: page_rect.left(),
                        orig_top: page_rect.top(),
                        move_left: matches!(*dir, RESIZE_W | RESIZE_NW | RESIZE_SW),
                        move_top: matches!(*dir, RESIZE_N | RESIZE_NW | RESIZE_NE),
                    });
                    resize_started = true;
                    break;
                }
            }
        }
    }

    // The footer's 10px toggle rounds both the live ghost and the committed
    // values, and Alt temporarily turns it off just like guide snapping.
    let grid_snap = opts.snap_grid && !ui.input(|i| i.modifiers.alt);

    // While a resize drag is active: draw the live outline, then commit.
    if resize.is_some() && ui.input(|i| i.key_pressed(Key::Escape)) {
        *resize = None;
    } else if resize.is_some() && response.drag_stopped() {
        if let (Some(rs), Some(p)) = (resize.as_ref(), pointer) {
            let d = (p - rs.start) / scale;
            let (dw, dh) = resize_delta(rs.dir, d);
            let width = snap_length(rs.orig_w + dw, grid_snap);
            let height = snap_length(rs.orig_h + dh, grid_snap);
            let left = if rs.move_left {
                Some(snap_origin(rs.orig_left - (rs.orig_w - width), grid_snap))
            } else {
                None
            };
            let top = if rs.move_top {
                Some(snap_origin(rs.orig_top - (rs.orig_h - height), grid_snap))
            } else {
                None
            };
            if (width - rs.orig_w).abs() >= 1.0 || (height - rs.orig_h).abs() >= 1.0 {
                resize_commit = Some(ResizeCommit {
                    node: rs.node,
                    width,
                    height,
                    left,
                    top,
                });
            }
        }
        *resize = None;
    }

    if let Some(rs) = resize.as_ref() {
        if let Some(p) = pointer {
            let d = (p - rs.start) / scale;
            let (dw, dh) = resize_delta(rs.dir, d);
            let width = snap_length(rs.orig_w + dw, grid_snap);
            let height = snap_length(rs.orig_h + dh, grid_snap);
            let left = if rs.move_left {
                snap_origin(rs.orig_left - (rs.orig_w - width), grid_snap)
            } else {
                rs.orig_left
            };
            let top = if rs.move_top {
                snap_origin(rs.orig_top - (rs.orig_h - height), grid_snap)
            } else {
                rs.orig_top
            };
            let ghost = Rect::from_min_size(Pos2::new(left, top), vec2(width, height));
            let screen = canvas.map(ghost);
            painter.rect_stroke(
                screen,
                0.0,
                Stroke::new(1.6, Color32::from_rgb(0x5a, 0xb4, 0xff)),
                StrokeKind::Outside,
            );
            painter.rect_filled(
                screen,
                0.0,
                Color32::from_rgba_unmultiplied(0x38, 0x8f, 0xe0, 18),
            );
            let label = format!("{:.0} × {:.0}", width, height);
            tag_chip(
                &painter,
                screen,
                &label,
                Color32::from_rgb(0x1f, 0x5c, 0x8a),
            );
        }
    }

    // ------------------------------------------------------------- dragging
    // A pointer press within a few screen pixels of a guide line drags the
    // guide, not whatever element the press landed on.
    let mut guide_press: Option<usize> = None;
    if !editing
        && resize.is_none()
        && opts.interactive
        && !opts.live_mode
        && opts.guides_visible
        && response.drag_started()
    {
        if let Some(p) = pointer {
            if let Some(idx) = guide_at(p, canvas, opts.guides, 5.0) {
                guide_press = Some(idx);
            }
        }
    }

    let mut drag_started = None;
    if guide_press.is_none()
        && !editing
        && resize.is_none()
        && opts.interactive
        && !opts.live_mode
        && response.drag_started()
        && !resize_started
    {
        if let Some(p) = pointer {
            if let Some(source) = hit(p) {
                if source != body {
                    if let Some(b) = renderer.boxes.iter().rev().find(|b| b.node == source) {
                        *drag = Some(DragState {
                            node: b.node,
                            start_pointer: p,
                            page_rect: b.page_rect,
                            position: b.position.clone(),
                            base_left: 0.0,
                            base_top: 0.0,
                        });
                        drag_started = Some(b.node);
                    }
                }
            }
        }
    }
    // Hovering a guide line shows a resize cursor so it is obvious the line
    // itself can be dragged.
    if guide_press.is_none()
        && !editing
        && !opts.live_mode
        && opts.guides_visible
        && resize.is_none()
        && drag.is_none()
    {
        if let Some(p) = pointer {
            if rect.contains(p) {
                if let Some(idx) = guide_at(p, canvas, opts.guides, 4.0) {
                    let vertical = opts.guides[idx].1;
                    ui.ctx().set_cursor_icon(if vertical {
                        egui::CursorIcon::ResizeHorizontal
                    } else {
                        egui::CursorIcon::ResizeVertical
                    });
                }
            }
        }
    }

    let mut drag_delta = Vec2::ZERO;
    let mut drag_commit = None;
    let mut drag_released = false;
    let mut drag_cancelled = false;
    if let Some(d) = drag.as_ref() {
        if let Some(p) = pointer {
            let raw_delta = (p - d.start_pointer) / scale;
            let mut delta = raw_delta;
            let alt = ui.input(|i| i.modifiers.alt);
            if ui.input(|i| i.modifiers.shift) {
                if delta.x.abs() >= delta.y.abs() {
                    delta.y = 0.0;
                } else {
                    delta.x = 0.0;
                }
            } else {
                let (snapped, snap_x, snap_y) = snap_drag_lines(
                    &renderer.boxes,
                    &nodes,
                    d.page_rect,
                    delta,
                    d.node,
                    opts.guides,
                    opts.snap_guides,
                    opts.layout_grid,
                    canvas.page,
                    alt,
                    6.0 / scale,
                );
                delta = snapped;
                // Flash the lines the element snapped to, like the website's
                // magenta snap indicators.
                let view = canvas.map(canvas.page);
                if let Some(line) = snap_x {
                    let x = canvas.point(Pos2::new(line, 0.0)).x;
                    painter.vline(
                        x,
                        view.top()..=view.bottom(),
                        Stroke::new(1.0, Color32::from_rgb(0xe0, 0x40, 0xa0)),
                    );
                }
                if let Some(line) = snap_y {
                    let y = canvas.point(Pos2::new(0.0, line)).y;
                    painter.hline(
                        view.left()..=view.right(),
                        y,
                        Stroke::new(1.0, Color32::from_rgb(0xe0, 0x40, 0xa0)),
                    );
                }
            }
            drag_delta = delta;
        }
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            drag_cancelled = true;
            *drag = None;
        } else if response.drag_stopped() {
            drag_released = true;
            if let Some(d) = drag.as_ref() {
                let dx = drag_delta.x.round();
                let dy = drag_delta.y.round();
                if dx.abs() >= 1.0 || dy.abs() >= 1.0 {
                    drag_commit = Some((d.node, dx, dy));
                }
            }
        }
    }

    if let Some(node) = hovered {
        if let Some(b) = renderer.boxes.iter().rev().find(|b| b.node == node) {
            painter.rect_stroke(
                b.rect,
                0.0,
                Stroke::new(1.0, Color32::from_rgb(0x6f, 0xb4, 0xe8)),
                StrokeKind::Inside,
            );
            tag_chip(
                &painter,
                b.rect,
                &b.label,
                Color32::from_rgb(0x2e, 0x5a, 0x82),
            );
        }
    }

    if let Some(node) = selected {
        if !opts.live_mode {
            if let Some(b) = renderer.boxes.iter().rev().find(|b| b.node == node) {
                painter.rect_stroke(
                    b.rect,
                    0.0,
                    Stroke::new(1.6, Color32::from_rgb(0x38, 0x8f, 0xe0)),
                    StrokeKind::Outside,
                );
                tag_chip(
                    &painter,
                    b.rect,
                    &b.label,
                    Color32::from_rgb(0x2f, 0x6f, 0xa8),
                );
                // Resize grips on the selection.
                for (dir, r) in &handles {
                    painter.rect_filled(*r, 1.5, Color32::WHITE);
                    painter.rect_stroke(
                        *r,
                        1.5,
                        Stroke::new(1.0, Color32::from_rgb(0x2f, 0x6f, 0xa8)),
                        StrokeKind::Inside,
                    );
                    if let Some(p) = pointer {
                        if r.contains(p) {
                            let icon = match *dir {
                                RESIZE_E | RESIZE_W => egui::CursorIcon::ResizeHorizontal,
                                RESIZE_N | RESIZE_S => egui::CursorIcon::ResizeVertical,
                                RESIZE_NW | RESIZE_SE => egui::CursorIcon::ResizeNwSe,
                                _ => egui::CursorIcon::ResizeNeSw,
                            };
                            ui.ctx().set_cursor_icon(icon);
                        }
                    }
                }
            }
        }
    }

    if let Some(d) = drag.as_ref() {
        let moved = d.page_rect.translate(drag_delta);
        let screen = canvas.map(moved);
        painter.rect_filled(
            screen,
            0.0,
            Color32::from_rgba_unmultiplied(0x38, 0x8f, 0xe0, 18),
        );
        painter.rect_stroke(
            screen,
            0.0,
            Stroke::new(1.6, Color32::from_rgb(0x5a, 0xb4, 0xff)),
            StrokeKind::Outside,
        );
        let label = format!("x {:.0}  y {:.0}", moved.left(), moved.top());
        tag_chip(
            &painter,
            screen,
            &label,
            Color32::from_rgb(0x1f, 0x5c, 0x8a),
        );
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if hovered.is_some() && !editing {
        response.on_hover_cursor(egui::CursorIcon::Move);
    }

    PreviewResult {
        boxes: renderer.boxes,
        dom_tree,
        clicked,
        hovered,
        double_clicked,
        secondary_clicked,
        scale,
        page: (page_w, page_h),
        origin: canvas.origin,
        drag_started,
        drag_delta,
        drag_commit,
        drag_released,
        drag_cancelled,
        resize_commit,
        resizing: resize.is_some(),
        guide_press,
    }
}

// ---------------------------------------------------------------- resize handles

pub const RESIZE_E: u8 = 0;
pub const RESIZE_S: u8 = 1;
pub const RESIZE_W: u8 = 2;
pub const RESIZE_N: u8 = 3;
pub const RESIZE_NW: u8 = 4;
pub const RESIZE_NE: u8 = 5;
pub const RESIZE_SW: u8 = 6;
pub const RESIZE_SE: u8 = 7;

const HANDLE: f32 = 7.0;

fn resize_handles(r: Rect) -> Vec<(u8, Rect)> {
    let cx = r.center().x;
    let cy = r.center().y;
    let pts: [(u8, f32, f32); 8] = [
        (RESIZE_E, r.right(), cy),
        (RESIZE_S, cx, r.bottom()),
        (RESIZE_W, r.left(), cy),
        (RESIZE_N, cx, r.top()),
        (RESIZE_NW, r.left(), r.top()),
        (RESIZE_NE, r.right(), r.top()),
        (RESIZE_SW, r.left(), r.bottom()),
        (RESIZE_SE, r.right(), r.bottom()),
    ];
    pts.iter()
        .map(|(dir, x, y)| {
            (
                *dir,
                Rect::from_center_size(Pos2::new(*x, *y), vec2(HANDLE, HANDLE)),
            )
        })
        .collect()
}

fn resize_delta(dir: u8, d: Vec2) -> (f32, f32) {
    match dir {
        RESIZE_E => (d.x, 0.0),
        RESIZE_S => (0.0, d.y),
        RESIZE_W => (-d.x, 0.0),
        RESIZE_N => (0.0, -d.y),
        RESIZE_NW => (-d.x, -d.y),
        RESIZE_NE => (d.x, -d.y),
        RESIZE_SW => (-d.x, d.y),
        _ => (d.x, d.y),
    }
}

/// Round a width/height to the 10 px design grid; no-op when the footer
/// toggle is off, so free resizing stays exact.
fn snap_length(v: f32, on: bool) -> f32 {
    if on { (v / 10.0).round() * 10.0 } else { v }
}

/// Round an element origin to the 10 px design grid; no-op when the footer
/// toggle is off. Kept separate from `snap_length` so a resize anchored on the
/// west/north edge keeps the opposite edge still.
fn snap_origin(v: f32, on: bool) -> f32 {
    if on { (v / 10.0).round() * 10.0 } else { v }
}

/// Index of the guide line within `tol` screen pixels of `p`, if any.
fn guide_at(p: Pos2, canvas: Canvas, guides: &[(f32, bool)], tol: f32) -> Option<usize> {
    for (i, (g, vertical)) in guides.iter().enumerate() {
        let screen = if *vertical {
            canvas.point(Pos2::new(*g, 0.0)).x
        } else {
            canvas.point(Pos2::new(0.0, *g)).y
        };
        let d = if *vertical {
            (p.x - screen).abs()
        } else {
            (p.y - screen).abs()
        };
        if d <= tol {
            return Some(i);
        }
    }
    None
}

/// True when `node` is `ancestor` or one of its descendants.
fn is_self_or_descendant(nodes: &[NNode], node: usize, ancestor: usize) -> bool {
    let mut cur = node as i64;
    while cur >= 0 {
        if cur as usize == ancestor {
            return true;
        }
        cur = nodes[cur as usize].parent as i64;
    }
    false
}

/// Snap a moving element's edges and centre to guides, other elements' edges
/// and centres, the 8px grid when the grid aid is on, or — with Alt held —
/// only other images (the shortcut from the design view). Returns the snapped
/// delta plus the page-space lines it snapped to.
#[allow(clippy::too_many_arguments)]
fn snap_drag_lines(
    boxes: &[HitBox],
    nodes: &[NNode],
    page_rect: Rect,
    delta: Vec2,
    dragged: usize,
    guides: &[(f32, bool)],
    include_guides: bool,
    grid: bool,
    page: Rect,
    alt: bool,
    tol: f32,
) -> (Vec2, Option<f32>, Option<f32>) {
    let tol = if alt { 14.0 * (tol / 6.0) } else { tol };
    let mut xs: Vec<f32> = Vec::new();
    let mut ys: Vec<f32> = Vec::new();
    let mut img_xs: Vec<f32> = Vec::new();
    let mut img_ys: Vec<f32> = Vec::new();
    for b in boxes {
        if b.node == dragged || is_self_or_descendant(nodes, b.node, dragged) {
            continue;
        }
        if b.page_rect.width() < 4.0 || b.page_rect.height() < 4.0 {
            continue;
        }
        let r = b.page_rect;
        let lines_x = [r.left(), (r.left() + r.right()) / 2.0, r.right()];
        let lines_y = [r.top(), (r.top() + r.bottom()) / 2.0, r.bottom()];
        if b.is_image {
            img_xs.extend_from_slice(&lines_x);
            img_ys.extend_from_slice(&lines_y);
        }
        xs.extend_from_slice(&lines_x);
        ys.extend_from_slice(&lines_y);
    }
    if include_guides {
        for (g, vertical) in guides {
            if *vertical {
                xs.push(*g);
            } else {
                ys.push(*g);
            }
        }
    }
    if grid {
        let mut x = 0.0;
        while x <= page.width() {
            xs.push(x);
            x += 8.0;
        }
        let mut y = 0.0;
        while y <= page.height() {
            ys.push(y);
            y += 8.0;
        }
    }
    let lines_x = if alt { &img_xs } else { &xs };
    let lines_y = if alt { &img_ys } else { &ys };
    let edges_x = [
        page_rect.left() + delta.x,
        (page_rect.left() + page_rect.right()) / 2.0 + delta.x,
        page_rect.right() + delta.x,
    ];
    let edges_y = [
        page_rect.top() + delta.y,
        (page_rect.top() + page_rect.bottom()) / 2.0 + delta.y,
        page_rect.bottom() + delta.y,
    ];
    let mut best_x: Option<(f32, f32)> = None; // (adjustment, line)
    let mut best_y: Option<(f32, f32)> = None;
    for edge in edges_x {
        for line in lines_x {
            let d = line - edge;
            if d.abs() <= tol && best_x.map(|(a, _)| d.abs() < a.abs()).unwrap_or(true) {
                best_x = Some((d, *line));
            }
        }
    }
    for edge in edges_y {
        for line in lines_y {
            let d = line - edge;
            if d.abs() <= tol && best_y.map(|(a, _)| d.abs() < a.abs()).unwrap_or(true) {
                best_y = Some((d, *line));
            }
        }
    }
    (
        Vec2::new(
            delta.x + best_x.map(|(a, _)| a).unwrap_or(0.0),
            delta.y + best_y.map(|(a, _)| a).unwrap_or(0.0),
        ),
        best_x.map(|(_, l)| l),
        best_y.map(|(_, l)| l),
    )
}

fn tag_chip(painter: &egui::Painter, rect: Rect, text: &str, color: Color32) {
    let font = FontId::proportional(9.5);
    let galley = painter.layout_no_wrap(text.to_string(), font, Color32::WHITE);
    let pos = Pos2::new(rect.left(), (rect.top() - galley.size().y - 2.0).max(0.0));
    let chip = Rect::from_min_size(pos, galley.size() + vec2(6.0, 3.0));
    painter.rect_filled(chip, 2.0, color);
    painter.galley(chip.min + vec2(3.0, 1.5), galley, Color32::WHITE);
}

#[derive(Clone)]
struct TableCellPlacement {
    node: usize,
    style: Style,
    row: usize,
    col: usize,
    colspan: usize,
    rowspan: usize,
}

/// Computed geometry for one `<table>`: column widths, row heights and where
/// every cell starts. `rowspan` cells are already folded into the rows they
/// cover, so painting only has to read the rectangles back.
struct TableLayout {
    widths: Vec<f32>,
    row_heights: Vec<f32>,
    cells: Vec<TableCellPlacement>,
    row_styles: Vec<Style>,
    spacing: f32,
}

impl TableLayout {
    fn cell_x(&self, col: usize) -> f32 {
        self.widths.iter().take(col).sum::<f32>() + self.spacing * col as f32
    }

    fn cell_y(&self, row: usize) -> f32 {
        self.row_heights.iter().take(row).sum::<f32>() + self.spacing * row as f32
    }

    fn cell_w(&self, col: usize, span: usize) -> f32 {
        self.widths.iter().skip(col).take(span).sum::<f32>()
            + self.spacing * span.saturating_sub(1) as f32
    }

    fn cell_h(&self, row: usize, span: usize) -> f32 {
        self.row_heights.iter().skip(row).take(span).sum::<f32>()
            + self.spacing * span.saturating_sub(1) as f32
    }

    fn height(&self) -> f32 {
        self.row_heights.iter().sum::<f32>()
            + self.spacing * self.row_heights.len().saturating_sub(1) as f32
    }
}

struct Renderer<'a> {
    painter: &'a egui::Painter,
    nodes: &'a [NNode],
    rules: &'a [NRule],
    canvas: Canvas,
    clip: Rect,
    boxes: Vec<HitBox>,
    ctx: &'a egui::Context,
    bases: &'a [PathBuf],
    textures: &'a mut HashMap<String, Option<TextureHandle>>,
    /// Padding box of the nearest positioned ancestor, or the page itself while
    /// no ancestor is positioned. Absolutely positioned children measure and
    /// place themselves against this rectangle, not against whichever static
    /// parent happens to sit closest.
    containing: Rect,
    /// The pointer's element and all of its ancestors. CSS `:hover` rules use
    /// it, so hovering a picture inside a link also lights the link up.
    hover_chain: &'a HashSet<usize>,
    /// Legacy Dreamweaver rollover pairs: image node -> (over picture, element
    /// whose hover triggers the swap).
    rollovers: &'a HashMap<usize, (String, usize)>,
}

impl<'a> Renderer<'a> {
    fn render_node(&mut self, id: usize, cb: Rect, parent: &Style, flow: &mut f32) {
        self.render_node_impl(id, cb, parent, flow, false);
    }

    /// Paint an element into a rectangle decided by its parent (flex/grid/table
    /// cells). The CSS width/height still informs its contents, but the outer
    /// box is fixed so siblings line up exactly.
    fn render_node_forced(&mut self, id: usize, rect: Rect, parent: &Style) {
        let mut ignored = 0.0;
        self.render_node_impl(id, rect, parent, &mut ignored, true);
    }

    fn render_node_impl(
        &mut self,
        id: usize,
        cb: Rect,
        parent: &Style,
        flow: &mut f32,
        forced: bool,
    ) {
        let tag = self.nodes[id].tag.clone();
        let mut style = resolve_style(self.nodes, self.rules, id, parent, self.hover_chain);
        if style.get("display") == Some("none") {
            return;
        }

        // Images may size themselves from attributes or their intrinsic pixels.
        if tag == "img" {
            if style.get("width").is_none() {
                if let Some(w) = attr(&self.nodes[id], "width") {
                    style.set("width", &format!("{}px", parse_px(w)));
                }
            }
            if style.get("height").is_none() {
                if let Some(h) = attr(&self.nodes[id], "height") {
                    style.set("height", &format!("{}px", parse_px(h)));
                }
            }
            if style.get("width").is_none() || style.get("height").is_none() {
                let src = attr(&self.nodes[id], "src").unwrap_or("").to_string();
                if let Some(tex) = self.texture(&src) {
                    let size = tex.size_vec2();
                    // Never let an unconstrained picture grow wider than
                    // its container; keep the intrinsic aspect ratio.
                    let width = self
                        .len(&style, "width", cb.width())
                        .unwrap_or_else(|| size.x.min(cb.width().max(1.0)));
                    let height = self.len(&style, "height", cb.height()).unwrap_or_else(|| {
                        if size.x > 0.0 {
                            size.y * width / size.x
                        } else {
                            size.y
                        }
                    });
                    if style.get("width").is_none() {
                        style.set("width", &format!("{width}px"));
                    }
                    if style.get("height").is_none() {
                        style.set("height", &format!("{height}px"));
                    }
                }
            }
        }

        let position = style.get("position").unwrap_or("static").to_string();
        let is_abs = position == "absolute" || position == "fixed";
        let positioned = is_abs || position == "relative";
        let display = style.get("display").unwrap_or("block").to_string();
        let inline_level =
            display == "inline" || display == "inline-block" || display == "inline-flex";
        let pad = edges(&style, "padding");
        let border = border_edges(&style);
        let containing_before = self.containing;

        let mut rect;
        if forced {
            rect = cb;
        } else if is_abs {
            let w = self
                .len(&style, "width", cb.width())
                .unwrap_or_else(|| cb.width().max(1.0));
            let w = self.clamp_w(&style, w, cb.width());
            let h = self
                .len(&style, "height", cb.height())
                .unwrap_or_else(|| self.measure(id, w.max(1.0), &style));
            let h = self.clamp_h(&style, h, cb.height());
            let x = if let Some(l) = self.len(&style, "left", cb.width()) {
                cb.left() + l
            } else if let Some(r) = self.len(&style, "right", cb.width()) {
                cb.right() - r - w
            } else {
                cb.left()
            };
            let y = if let Some(t) = self.len(&style, "top", cb.height()) {
                cb.top() + t
            } else if let Some(b) = self.len(&style, "bottom", cb.height()) {
                cb.bottom() - b - h
            } else {
                cb.top()
            };
            rect = Rect::from_min_size(Pos2::new(x, y), vec2(w.max(1.0), h.max(1.0)));
        } else {
            let m = edges(&style, "margin");
            let avail = (cb.width() - m[1] - m[3]).max(1.0);
            let w = if let Some(w) = self.len(&style, "width", avail) {
                self.clamp_w(&style, w, avail)
            } else if inline_level {
                let preferred = self.preferred_size(id, &style, avail).0;
                self.clamp_w(&style, preferred, avail)
            } else {
                self.clamp_w(&style, avail, avail)
            };
            let h = if let Some(h) = self.len(&style, "height", cb.height()) {
                self.clamp_h(&style, h, cb.height())
            } else {
                let measured = self.measure(id, w.max(1.0), &style);
                self.clamp_h(&style, measured, f32::INFINITY)
            };
            let align = parent.get("text-align").unwrap_or("left");
            // `margin: 0 auto` on a block with a definite width centres it in
            // its containing block, exactly like the browser.  The old code
            // read "auto" as zero and left the column hugging the left edge.
            let ml_auto = margin_is_auto(&style, 3);
            let mr_auto = margin_is_auto(&style, 1);
            let x = if !inline_level && (ml_auto || mr_auto) {
                let free = (cb.width() - w - m[1] - m[3]).max(0.0);
                if ml_auto && mr_auto {
                    cb.left() + m[3] + free / 2.0
                } else if ml_auto {
                    cb.right() - m[1] - w
                } else {
                    cb.left() + m[3] + free
                }
            } else {
                match align {
                    "center" => cb.center().x - w / 2.0,
                    "right" => cb.right() - w - m[3],
                    _ => cb.left() + m[3],
                }
            };
            let y = (*flow).max(cb.top()) + m[0];
            rect = Rect::from_min_size(Pos2::new(x, y), vec2(w.max(1.0), h.max(1.0)));
            *flow = y + h + m[2];
            if position == "relative" {
                rect = rect.translate(vec2(
                    self.len(&style, "left", cb.width()).unwrap_or(0.0),
                    self.len(&style, "top", cb.height()).unwrap_or(0.0),
                ));
            }
        }

        if rect.width() < 0.5 || rect.height() < 0.5 {
            return;
        }

        self.paint_background(rect, &style);
        self.paint_borders(rect, &style);

        let old_clip = self.clip;
        if style.get("overflow") == Some("hidden") {
            self.clip = intersect(old_clip, rect);
        }

        let border_box = Rect::from_min_max(
            rect.min + vec2(border[3], border[0]),
            rect.max - vec2(border[1], border[2]),
        );
        let content = Rect::from_min_max(
            border_box.min + vec2(pad[3], pad[0]),
            border_box.max - vec2(pad[1], pad[2]),
        );

        // An absolutely positioned child is measured against the padding box
        // of the nearest positioned ancestor, not whichever static box
        // happens to contain it. AP-div layouts depend on this: without it,
        // nested layers all pile up at their parent's origin.
        //
        // A page whose root is centred with `margin: 0 auto` is the workspace
        // the person actually designs in, so its AP children stay anchored to
        // that column instead of jumping to the browser viewport's left edge.
        // The body is treated the same way when it is the centred wrapper.
        let centred_wrapper = tag == "body"
            || style.get("margin-left") == Some("auto")
            || style.get("margin-right") == Some("auto");
        if positioned || centred_wrapper {
            self.containing = border_box;
        }

        let class = attr(&self.nodes[id], "class").unwrap_or("").to_string();

        if tag == "img" {
            self.paint_image_element(id, content, &style);
        } else if display == "flex" || display == "inline-flex" {
            let text = direct_text(self.nodes, id);
            if !collapse(&text).is_empty() {
                self.paint_text_block(&text, content, &style);
            }
            self.render_children(id, border_box, content, &style);
        } else if display == "grid" || display == "inline-grid" {
            self.render_children(id, border_box, content, &style);
        } else if tag == "table" || tag == "tbody" || tag == "thead" || tag == "tr" {
            self.render_children(id, border_box, content, &style);
        } else if has_inline_only(self.nodes, id) {
            self.inline_children(id, content, &style, false);
        } else {
            let text = direct_text(self.nodes, id);
            if !text.is_empty() {
                self.paint_text_block(&text, content, &style);
            }
            self.render_children(id, border_box, content, &style);
        }

        let is_image = tag == "img" || background_url(&style).is_some();
        self.register(id, rect, &class, &tag, &position, is_image);
        self.clip = old_clip;
        self.containing = containing_before;
    }

    fn render_children(&mut self, id: usize, abs_cb: Rect, content: Rect, style: &Style) {
        let tag = self.nodes[id].tag.as_str();
        let display = style.get("display").unwrap_or("block");
        if display == "flex" || display == "inline-flex" {
            self.render_flex(id, abs_cb, content, style);
            return;
        }
        if display == "grid" || display == "inline-grid" {
            self.render_grid(id, abs_cb, content, style);
            return;
        }
        if tag == "table" {
            self.render_table(id, abs_cb, content, style);
            return;
        }
        let mut flow = content.top();
        // Positioned children are painted above the in-flow content and in
        // z-index order, matching how the AP-div stack behaves in a browser.
        let mut absolute: Vec<(usize, Style, i32)> = Vec::new();
        for child in self.nodes[id].children.clone() {
            if self.nodes[child].kind != 0 {
                continue;
            }
            let cs = resolve_style(self.nodes, self.rules, child, style, self.hover_chain);
            let position = cs.get("position").unwrap_or("static");
            if position == "absolute" || position == "fixed" {
                let z = cs
                    .get("z-index")
                    .and_then(|v| v.trim().parse::<i32>().ok())
                    .unwrap_or(0);
                absolute.push((child, cs, z));
            } else {
                self.render_node(child, content, style, &mut flow);
            }
        }
        absolute.sort_by_key(|(_, _, z)| *z);
        for (child, cs, z) in absolute.iter().filter(|(_, _, z)| *z < 0) {
            let cb = if cs.get("position") == Some("fixed") {
                self.canvas.page
            } else {
                self.containing
            };
            let mut ignored = 0.0;
            self.render_node(*child, cb, style, &mut ignored);
        }
        for (child, cs, z) in absolute {
            if z < 0 {
                continue;
            }
            let cb = if cs.get("position") == Some("fixed") {
                self.canvas.page
            } else {
                self.containing
            };
            let mut ignored = 0.0;
            self.render_node(child, cb, style, &mut ignored);
        }
    }

    // -------------------------------------------------------------- lengths

    fn font_size(&self, style: &Style) -> f32 {
        px_of(style, "font-size").unwrap_or(16.0)
    }

    fn len(&self, style: &Style, key: &str, base: f32) -> Option<f32> {
        let raw = style.get(key)?;
        parse_len(
            raw,
            base,
            self.font_size(style),
            self.canvas.page.width(),
            self.canvas.page.height(),
        )
    }

    fn clamp_w(&self, style: &Style, w: f32, base: f32) -> f32 {
        let max = self.len(style, "max-width", base).unwrap_or(f32::INFINITY);
        let min = self.len(style, "min-width", base).unwrap_or(0.0);
        w.max(min).min(max).max(1.0)
    }

    fn clamp_h(&self, style: &Style, h: f32, base: f32) -> f32 {
        let max = self.len(style, "max-height", base).unwrap_or(f32::INFINITY);
        let min = self.len(style, "min-height", base).unwrap_or(0.0);
        h.max(min).min(max).max(1.0)
    }

    // -------------------------------------------------------------- layout

    fn item_list(
        &mut self,
        id: usize,
        parent_style: &Style,
        _abs_cb: Rect,
        render_abs: bool,
    ) -> Vec<(usize, Style)> {
        let mut out = Vec::new();
        for child in self.nodes[id].children.clone() {
            if self.nodes[child].kind != 0 {
                continue;
            }
            let cs = resolve_style(
                self.nodes,
                self.rules,
                child,
                parent_style,
                self.hover_chain,
            );
            if cs.get("display") == Some("none") {
                continue;
            }
            if cs.get("position").map(|p| p == "absolute" || p == "fixed") == Some(true) {
                if render_abs {
                    let mut ignored = 0.0;
                    self.render_node_impl(
                        child,
                        self.containing,
                        parent_style,
                        &mut ignored,
                        false,
                    );
                }
                continue;
            }
            out.push((child, cs));
        }
        out
    }

    fn preferred_size(&mut self, id: usize, style: &Style, avail_w: f32) -> (f32, f32) {
        self.preferred_size_mode(id, style, avail_w, false)
    }

    /// `shrink` measures an auto-width box at its max-content width, which is
    /// what a flex item does before the free space is distributed.
    fn preferred_size_mode(
        &mut self,
        id: usize,
        style: &Style,
        avail_w: f32,
        shrink: bool,
    ) -> (f32, f32) {
        let tag = self.nodes[id].tag.clone();
        let pad = edges(style, "padding");
        let border = border_edges(style);
        let extra_w = pad[1] + pad[3] + border[1] + border[3];
        let extra_h = pad[0] + pad[2] + border[0] + border[2];
        let avail = avail_w.max(1.0);
        let explicit_w = self.len(style, "width", avail);
        let explicit_h = self.len(style, "height", avail_w.max(1.0));
        let display = style.get("display").unwrap_or("block");
        let inline_level =
            shrink || display == "inline" || display == "inline-block" || display == "inline-flex";

        if tag == "img" {
            let mut w = explicit_w.unwrap_or(0.0);
            let mut h = explicit_h.unwrap_or(0.0);
            if w <= 0.0 || h <= 0.0 {
                if let Some(aw) = attr(&self.nodes[id], "width")
                    .and_then(|v| parse_len(v, 0.0, 16.0, 1000.0, 800.0))
                {
                    w = w.max(aw);
                }
                if let Some(ah) = attr(&self.nodes[id], "height")
                    .and_then(|v| parse_len(v, 0.0, 16.0, 1000.0, 800.0))
                {
                    h = h.max(ah);
                }
            }
            if w <= 0.0 || h <= 0.0 {
                let src = attr(&self.nodes[id], "src").unwrap_or("").to_string();
                if let Some(tex) = self.texture(&src) {
                    let size = tex.size_vec2();
                    if w <= 0.0 {
                        w = size.x.min((avail - extra_w).max(1.0));
                    }
                    if h <= 0.0 {
                        h = if size.x > 0.0 {
                            size.y * w / size.x
                        } else {
                            size.y
                        };
                    }
                }
            }
            return (w + extra_w, h + extra_h);
        }

        let font = self.font(style, "");
        let lh = self.line_height(style);
        let text = direct_text(self.nodes, id);
        let text = transform_text(&text, style, true);
        let mut text_w = 0.0f32;
        let mut text_h = 0.0f32;
        let content_w = explicit_w.unwrap_or(avail) - extra_w;
        let content_w = content_w.max(1.0);
        if !collapse(&text).is_empty() {
            let spacing =
                self.len(style, "letter-spacing", content_w).unwrap_or(0.0) * self.canvas.scale;
            let wrapped = wrap_text(
                self.painter,
                &text,
                &font,
                (content_w * self.canvas.scale - spacing).max(1.0),
                spacing,
            );
            text_w = wrapped
                .iter()
                .map(|line| {
                    let base = self
                        .painter
                        .layout_no_wrap(line.clone(), font.clone(), Color32::WHITE)
                        .size()
                        .x;
                    (base + spacing * line.chars().count() as f32) / self.canvas.scale
                })
                .fold(0.0f32, f32::max);
            text_h = wrapped.len().max(1) as f32 * lh;
        }

        if display == "flex" || display == "inline-flex" {
            let items = self.item_list(
                id,
                style,
                Rect::from_min_size(Pos2::ZERO, vec2(avail, 1000.0)),
                false,
            );
            let col = style
                .get("flex-direction")
                .map(|d| d.starts_with("column"))
                .unwrap_or(false);
            let gap = self.flex_gap(style, !col, content_w);
            let mut main = 0.0f32;
            let mut cross = 0.0f32;
            for (i, (child, cs)) in items.iter().enumerate() {
                let m = edges(cs, "margin");
                let (w, h) = self.preferred_size(*child, cs, content_w);
                if col {
                    main += m[0] + h + m[2];
                    cross = cross.max(m[1] + w + m[3]);
                } else {
                    main += m[1] + w + m[3];
                    cross = cross.max(m[0] + h + m[2]);
                }
                if i + 1 < items.len() {
                    main += gap;
                }
            }
            let width = explicit_w.unwrap_or(if inline_level {
                cross.max(text_w)
            } else {
                avail - extra_w
            });
            let height = explicit_h.unwrap_or(if col { main } else { cross }.max(text_h));
            return (width + extra_w, height + extra_h);
        }

        if display == "grid" || display == "inline-grid" {
            let tracks = self.grid_tracks(
                style.get("grid-template-columns").unwrap_or(""),
                content_w,
                self.flex_gap(style, true, content_w),
            );
            let items = self.item_list(
                id,
                style,
                Rect::from_min_size(Pos2::ZERO, vec2(avail, 1000.0)),
                false,
            );
            let cols = tracks.len().max(1);
            let mut heights = vec![0.0f32; (items.len() + cols - 1) / cols];
            for (i, (child, cs)) in items.iter().enumerate() {
                let cell_w = tracks.get(i % cols).copied().unwrap_or(content_w);
                let (_, h) = self.preferred_size(*child, cs, cell_w);
                let row = i / cols;
                if row < heights.len() {
                    heights[row] = heights[row].max(h);
                }
            }
            let gap = self.flex_gap(style, false, content_w);
            let height: f32 =
                heights.iter().sum::<f32>() + gap * heights.len().saturating_sub(1) as f32;
            let track_total: f32 =
                tracks.iter().sum::<f32>() + gap * tracks.len().saturating_sub(1) as f32;
            let width = explicit_w.unwrap_or(if inline_level {
                track_total
            } else {
                avail - extra_w
            });
            return (width + extra_w, explicit_h.unwrap_or(height) + extra_h);
        }

        if tag == "table" {
            let layout = self.table_layout(id, content_w, style);
            let width = explicit_w.unwrap_or(avail - extra_w);
            return (
                width + extra_w,
                explicit_h.unwrap_or(layout.height()) + extra_h,
            );
        }

        let mut children_h = 0.0f32;
        let mut children_w = 0.0f32;
        for child in self.nodes[id].children.clone() {
            if self.nodes[child].kind != 0 {
                continue;
            }
            let cs = resolve_style(self.nodes, self.rules, child, style, self.hover_chain);
            if cs.get("display") == Some("none")
                || cs.get("position").map(|p| p == "absolute" || p == "fixed") == Some(true)
            {
                continue;
            }
            let m = edges(&cs, "margin");
            let child_shrink = shrink && cs.get("width").is_none();
            let (cw, ch) = self.preferred_size_mode(child, &cs, content_w, child_shrink);
            children_h += m[0] + ch + m[2];
            children_w = children_w.max(m[1] + cw + m[3]);
        }
        let width = explicit_w.unwrap_or(if inline_level {
            text_w.max(children_w).max(1.0)
        } else {
            avail - extra_w
        });
        let height = explicit_h.unwrap_or(text_h + children_h);
        (width.max(1.0) + extra_w, height.max(1.0) + extra_h)
    }

    fn flex_gap(&self, style: &Style, horizontal: bool, base: f32) -> f32 {
        let key = if horizontal { "column-gap" } else { "row-gap" };
        if let Some(v) = self.len(style, key, base) {
            return v;
        }
        if let Some(raw) = style.get("gap") {
            let parts: Vec<&str> = split_css_tokens(raw);
            let pick = if horizontal {
                parts.first()
            } else {
                parts.get(1).or_else(|| parts.first())
            };
            if let Some(v) = pick {
                return parse_len(
                    v,
                    base,
                    self.font_size(style),
                    self.canvas.page.width(),
                    self.canvas.page.height(),
                )
                .unwrap_or(0.0);
            }
        }
        0.0
    }

    fn render_flex(&mut self, id: usize, abs_cb: Rect, content: Rect, style: &Style) {
        let items = self.item_list(id, style, abs_cb, true);
        if items.is_empty() {
            return;
        }
        let direction = style.get("flex-direction").unwrap_or("row").to_string();
        let reverse = direction.ends_with("reverse");
        let column = direction.starts_with("column");
        let wrap = style
            .get("flex-wrap")
            .map(|v| v != "nowrap")
            .unwrap_or(false);
        let mut items = items;
        if reverse {
            items.reverse();
        }
        let col_gap = self.flex_gap(style, true, content.width());
        let row_gap = self.flex_gap(style, false, content.width());
        if column {
            self.render_flex_column(items, content, style, row_gap);
        } else {
            self.render_flex_row(items, content, style, col_gap, row_gap, wrap);
        }
    }

    fn item_box(&mut self, child: usize, cs: &Style, avail: f32) -> (f32, f32) {
        let (w, h) = self.preferred_size_mode(child, cs, avail, true);
        (w.max(1.0), h.max(1.0))
    }

    fn render_flex_row(
        &mut self,
        items: Vec<(usize, Style)>,
        content: Rect,
        style: &Style,
        col_gap: f32,
        row_gap: f32,
        wrap: bool,
    ) {
        let align = style.get("align-items").unwrap_or("stretch").to_string();
        let mut lines: Vec<Vec<(usize, Style, f32, f32, [f32; 4])>> = Vec::new();
        let mut line: Vec<(usize, Style, f32, f32, [f32; 4])> = Vec::new();
        let mut line_w = 0.0f32;
        for (child, cs) in items {
            let m = edges(&cs, "margin");
            let (w, h) = self.item_box(child, &cs, content.width());
            let outer_w = w + m[1] + m[3];
            if wrap && !line.is_empty() && line_w + col_gap + outer_w > content.width() + 0.5 {
                lines.push(std::mem::take(&mut line));
                line_w = 0.0;
            }
            line_w += outer_w + if line.is_empty() { 0.0 } else { col_gap };
            line.push((child, cs, w, h, m));
        }
        if !line.is_empty() {
            lines.push(line);
        }

        let mut y = content.top();
        for line in lines {
            let line_h = line
                .iter()
                .map(|(_, _, _, h, m)| h + m[0] + m[2])
                .fold(0.0f32, f32::max)
                .max(1.0);
            let n = line.len();
            let total: f32 = line
                .iter()
                .map(|(_, _, w, _, m)| w + m[1] + m[3])
                .sum::<f32>()
                + col_gap * n.saturating_sub(1) as f32;
            let free = (content.width() - total).max(0.0);
            let justify = style.get("justify-content").unwrap_or("flex-start");
            let (mut x, extra_gap) = match justify {
                "center" => (content.left() + free / 2.0, 0.0),
                "flex-end" | "end" | "right" => (content.left() + free, 0.0),
                "space-between" if n > 1 => (content.left(), free / (n - 1) as f32),
                "space-around" if n > 0 => {
                    (content.left() + free / (n as f32 * 2.0), free / n as f32)
                }
                "space-evenly" if n > 0 => (
                    content.left() + free / (n as f32 + 1.0),
                    free / (n as f32 + 1.0),
                ),
                _ => (content.left(), 0.0),
            };
            // Auto margins absorb free space before the explicit gap logic.
            let auto_left = line
                .iter()
                .filter(|(_, cs, _, _, _)| cs.get("margin-left") == Some("auto"))
                .count();
            let auto_right = line
                .iter()
                .filter(|(_, cs, _, _, _)| cs.get("margin-right") == Some("auto"))
                .count();
            let auto_slots = auto_left + auto_right;
            let auto_each = if auto_slots > 0 {
                free / auto_slots as f32
            } else {
                0.0
            };
            for (child, cs, w, h, m) in line {
                let ml = if cs.get("margin-left") == Some("auto") {
                    auto_each
                } else {
                    m[3]
                };
                let mr = if cs.get("margin-right") == Some("auto") {
                    auto_each
                } else {
                    m[1]
                };
                let child_h = match align.as_str() {
                    "stretch" if cs.get("height").is_none() => (line_h - m[0] - m[2]).max(1.0),
                    _ => h,
                };
                let child_y = match align.as_str() {
                    "center" => y + (line_h - child_h) / 2.0 + (m[0] - m[2]) / 2.0,
                    "flex-end" | "end" => y + line_h - child_h - m[2],
                    _ => y + m[0],
                };
                let rect = Rect::from_min_size(Pos2::new(x + ml, child_y), vec2(w, child_h));
                self.render_node_forced(child, rect, style);
                x += ml + w + mr + col_gap + extra_gap;
            }
            y += line_h + row_gap;
        }
    }

    fn render_flex_column(
        &mut self,
        items: Vec<(usize, Style)>,
        content: Rect,
        style: &Style,
        gap: f32,
    ) {
        let align = style.get("align-items").unwrap_or("stretch").to_string();
        let n = items.len();
        let boxes: Vec<(f32, f32, [f32; 4])> = items
            .iter()
            .map(|(child, cs)| {
                let m = edges(cs, "margin");
                let (w, h) = self.item_box(*child, cs, content.width());
                (w, h, m)
            })
            .collect();
        let total: f32 = boxes.iter().map(|(_, h, m)| h + m[0] + m[2]).sum::<f32>()
            + gap * n.saturating_sub(1) as f32;
        let free = (content.height() - total).max(0.0);
        let justify = style.get("justify-content").unwrap_or("flex-start");
        let (mut y, extra_gap) = match justify {
            "center" => (content.top() + free / 2.0, 0.0),
            "flex-end" | "end" => (content.top() + free, 0.0),
            "space-between" if n > 1 => (content.top(), free / (n - 1) as f32),
            "space-around" if n > 0 => (content.top() + free / (n as f32 * 2.0), free / n as f32),
            "space-evenly" if n > 0 => (
                content.top() + free / (n as f32 + 1.0),
                free / (n as f32 + 1.0),
            ),
            _ => (content.top(), 0.0),
        };
        for ((child, cs), (w, h, m)) in items.into_iter().zip(boxes) {
            let child_w = match align.as_str() {
                "stretch" if cs.get("width").is_none() => (content.width() - m[1] - m[3]).max(1.0),
                _ => w,
            };
            let child_x = match align.as_str() {
                "center" => content.center().x - child_w / 2.0,
                "flex-end" | "end" => content.right() - child_w - m[1],
                _ => content.left() + m[3],
            };
            let rect = Rect::from_min_size(Pos2::new(child_x, y + m[0]), vec2(child_w, h));
            self.render_node_forced(child, rect, style);
            y += m[0] + h + m[2] + gap + extra_gap;
        }
    }

    fn grid_tracks(&self, template: &str, avail: f32, gap: f32) -> Vec<f32> {
        let tokens = expand_grid_tracks(template, avail, gap);
        if tokens.is_empty() {
            return vec![avail.max(1.0)];
        }
        let mut fixed = Vec::new();
        let mut weights = Vec::new();
        let mut mins = Vec::new();
        let mut fixed_total = 0.0f32;
        let mut fr_total = 0.0f32;
        for token in &tokens {
            let v = token.trim();
            let lower = v.to_ascii_lowercase();
            let (weight, min) = if lower.starts_with("minmax(") {
                let inner = &v[v.find('(').unwrap_or(0) + 1..v.rfind(')').unwrap_or(v.len())];
                let parts = split_css_tokens(inner);
                let a = parts
                    .first()
                    .map(|s| resolve_track_len(s, avail))
                    .unwrap_or(0.0);
                let b = parts.get(1).copied().unwrap_or("1fr");
                let blue = resolve_track_fr(b);
                (blue.unwrap_or(0.0), a)
            } else if let Some(fr) = resolve_track_fr(v) {
                (fr, 0.0)
            } else {
                let px = resolve_track_len(v, avail);
                (0.0, px)
            };
            if weight > 0.0 {
                weights.push(weight);
                mins.push(min);
                fr_total += weight;
            } else {
                fixed.push(min);
                fixed_total += min;
            }
        }
        let gap_total = gap * tokens.len().saturating_sub(1) as f32;
        let space = (avail - fixed_total - gap_total).max(0.0);
        let mut out = Vec::with_capacity(tokens.len());
        let mut fi = 0;
        let mut wi = 0;
        for token in &tokens {
            let lower = token.trim().to_ascii_lowercase();
            let is_fr = if lower.starts_with("minmax(") {
                lower
                    .split(',')
                    .nth(1)
                    .map(|v| v.contains("fr"))
                    .unwrap_or(false)
            } else {
                lower.ends_with("fr")
            };
            if is_fr && wi < weights.len() {
                let w = if fr_total > 0.0 {
                    space * weights[wi] / fr_total
                } else {
                    space / weights.len().max(1) as f32
                };
                out.push(w.max(mins[wi]).max(1.0));
                wi += 1;
            } else {
                out.push(fixed.get(fi).copied().unwrap_or(space).max(1.0));
                fi += 1;
            }
        }
        let sum: f32 = out.iter().sum();
        let available = (avail - gap_total).max(1.0);
        if sum > available + 0.5 && sum > 0.0 {
            let k = available / sum;
            for v in &mut out {
                *v *= k;
            }
        }
        out
    }

    fn render_grid(&mut self, id: usize, abs_cb: Rect, content: Rect, style: &Style) {
        let items = self.item_list(id, style, abs_cb, true);
        if items.is_empty() {
            return;
        }
        let col_gap = self.flex_gap(style, true, content.width());
        let row_gap = self.flex_gap(style, false, content.width());
        let tracks = self.grid_tracks(
            style.get("grid-template-columns").unwrap_or(""),
            content.width(),
            col_gap,
        );
        let cols = tracks.len().max(1);
        let rows = (items.len() + cols - 1) / cols;
        let mut row_heights = vec![0.0f32; rows];
        let mut boxes: Vec<(f32, f32)> = Vec::with_capacity(items.len());
        for (i, (child, cs)) in items.iter().enumerate() {
            let cell_w = tracks.get(i % cols).copied().unwrap_or(content.width());
            boxes.push(self.item_box(*child, cs, cell_w));
        }
        for (i, (_, h)) in boxes.iter().enumerate() {
            let row = i / cols;
            if row < rows {
                row_heights[row] = row_heights[row].max(*h);
            }
        }
        let mut y = content.top();
        for row in 0..rows {
            let mut x = content.left();
            for col in 0..cols {
                let idx = row * cols + col;
                if let Some((child, cs)) = items.get(idx) {
                    let cell_w = tracks.get(col).copied().unwrap_or(content.width());
                    let cell_h = row_heights[row];
                    let (w, h) = boxes[idx];
                    let justify = style.get("justify-items").unwrap_or("stretch");
                    let align = style.get("align-items").unwrap_or("stretch");
                    let child_w = if justify == "stretch" { cell_w } else { w };
                    let child_h = if align == "stretch" { cell_h } else { h };
                    let cx = match justify {
                        "center" => x + (cell_w - child_w) / 2.0,
                        "end" | "flex-end" | "right" => x + cell_w - child_w,
                        _ => x,
                    };
                    let cy = match align {
                        "center" => y + (cell_h - child_h) / 2.0,
                        "end" | "flex-end" => y + cell_h - child_h,
                        _ => y,
                    };
                    let m = edges(cs, "margin");
                    let rect = Rect::from_min_size(
                        Pos2::new(cx + m[3], cy + m[0]),
                        vec2(
                            (child_w - m[1] - m[3]).max(1.0),
                            (child_h - m[0] - m[2]).max(1.0),
                        ),
                    );
                    self.render_node_forced(*child, rect, style);
                }
                x += tracks.get(col).copied().unwrap_or(content.width()) + col_gap;
            }
            y += row_heights[row] + row_gap;
        }
    }

    /// Rows of a table in document order, including rows nested in
    /// `thead`/`tbody`/`tfoot`, together with their resolved styles.
    fn table_rows_styled(&self, id: usize, parent: &Style, out: &mut Vec<(usize, Style)>) {
        for child in &self.nodes[id].children {
            if self.nodes[*child].kind != 0 {
                continue;
            }
            let tag = self.nodes[*child].tag.to_ascii_lowercase();
            if tag == "tr" {
                out.push((
                    *child,
                    resolve_style(self.nodes, self.rules, *child, parent, self.hover_chain),
                ));
            } else if tag == "thead" || tag == "tbody" || tag == "tfoot" {
                let style = resolve_style(self.nodes, self.rules, *child, parent, self.hover_chain);
                self.table_rows_styled(*child, &style, out);
            }
        }
    }

    /// Preferred outer width of a cell: its own CSS width first, otherwise the
    /// width of a slice image inside it. Text cells intentionally return `None`
    /// so their columns stay flexible.
    fn cell_width_constraint(&mut self, node: usize, style: &Style, avail: f32) -> Option<f32> {
        let pad = edges(style, "padding");
        let border = border_edges(style);
        let extra = pad[1] + pad[3] + border[1] + border[3];
        if let Some(w) = self.len(style, "width", avail) {
            return Some(w + extra);
        }
        let mut best = 0.0f32;
        for child in self.nodes[node].children.clone() {
            if self.nodes[child].kind != 0 || !self.nodes[child].tag.eq_ignore_ascii_case("img") {
                continue;
            }
            let cs = resolve_style(self.nodes, self.rules, child, style, self.hover_chain);
            let explicit = self.len(&cs, "width", avail).or_else(|| {
                attr(&self.nodes[child], "width")
                    .and_then(|v| parse_len(v, 0.0, 16.0, 1000.0, 800.0))
            });
            let w = match explicit {
                Some(w) => w,
                None => {
                    let src = attr(&self.nodes[child], "src").unwrap_or("").to_string();
                    self.texture(&src).map(|t| t.size_vec2().x).unwrap_or(0.0)
                }
            };
            best = best.max(w);
        }
        (best > 0.0).then_some(best + extra)
    }

    /// Lay out a table with `rowspan`/`colspan` support: cells are slotted into
    /// the first free column of each row, columns get widths from slice images
    /// and explicit widths, and tall cells stretch the rows they cover.
    fn table_layout(&mut self, id: usize, avail: f32, style: &Style) -> TableLayout {
        let spacing = attr(&self.nodes[id], "cellspacing")
            .and_then(|v| parse_len(v, 0.0, 16.0, 1000.0, 800.0))
            .unwrap_or(0.0)
            .max(0.0);
        let mut rows = Vec::new();
        self.table_rows_styled(id, style, &mut rows);
        if rows.is_empty() {
            return TableLayout {
                widths: Vec::new(),
                row_heights: Vec::new(),
                cells: Vec::new(),
                row_styles: Vec::new(),
                spacing,
            };
        }

        // --- slot every cell into the grid
        let mut occupied_until: Vec<usize> = Vec::new();
        let mut cells: Vec<TableCellPlacement> = Vec::new();
        for (r, (row_id, row_style)) in rows.iter().enumerate() {
            // Columns covered by `rowspan` cells from earlier rows.
            let mut taken: Vec<bool> = occupied_until.iter().map(|u| *u > r).collect();
            let mut placed: Vec<(usize, usize, usize)> = Vec::new();
            let mut cursor = 0usize;
            for child in self.nodes[*row_id].children.clone() {
                if self.nodes[child].kind != 0 {
                    continue;
                }
                let tag = self.nodes[child].tag.to_ascii_lowercase();
                if tag != "td" && tag != "th" {
                    continue;
                }
                while cursor < taken.len() && taken[cursor] {
                    cursor += 1;
                }
                let colspan = attr(&self.nodes[child], "colspan")
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(1)
                    .clamp(1, 128);
                let mut rowspan = attr(&self.nodes[child], "rowspan")
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(1);
                if rowspan == 0 {
                    rowspan = rows.len() - r;
                }
                let rowspan = rowspan.clamp(1, rows.len() - r);
                if taken.len() < cursor + colspan {
                    taken.resize(cursor + colspan, false);
                }
                for slot in cursor..cursor + colspan {
                    taken[slot] = true;
                }
                let cs = resolve_style(self.nodes, self.rules, child, row_style, self.hover_chain);
                cells.push(TableCellPlacement {
                    node: child,
                    style: cs,
                    row: r,
                    col: cursor,
                    colspan,
                    rowspan,
                });
                placed.push((cursor, colspan, rowspan));
                cursor += colspan;
            }
            // Merge this row's spans into the occupancy map for later rows.
            if let Some((last_col, last_span, _)) = placed.last() {
                if occupied_until.len() < last_col + last_span {
                    occupied_until.resize(last_col + last_span, 0);
                }
            }
            for (col, colspan, rowspan) in placed {
                for slot in col..col + colspan {
                    occupied_until[slot] = occupied_until[slot].max(r + rowspan);
                }
            }
        }
        let cols = cells
            .iter()
            .map(|c| c.col + c.colspan)
            .max()
            .unwrap_or(1)
            .max(1);

        // --- column widths: narrow spans pin their columns before wider spans
        // distribute what is left over.
        let mut widths = vec![0.0f32; cols];
        let ordered: Vec<TableCellPlacement> = {
            let mut idx: Vec<usize> = (0..cells.len()).collect();
            idx.sort_by_key(|i| cells[*i].colspan);
            idx.into_iter().map(|i| cells[i].clone()).collect()
        };
        for cell in &ordered {
            let Some(w) = self.cell_width_constraint(cell.node, &cell.style, avail) else {
                continue;
            };
            let span = cell.colspan.min(cols - cell.col);
            if span == 0 {
                continue;
            }
            let current: f32 = widths.iter().skip(cell.col).take(span).sum();
            if w > current {
                let deficit = (w - current) / span as f32;
                for slot in cell.col..cell.col + span {
                    widths[slot] += deficit;
                }
            }
        }

        // --- grow the columns to the declared table width, keeping proportions
        let gaps = spacing * cols.saturating_sub(1) as f32;
        let target = (avail - gaps).max(1.0);
        let total: f32 = widths.iter().sum();
        if total <= 0.01 {
            widths = vec![(target / cols as f32).max(1.0); cols];
        } else if total < target {
            let zeros = widths.iter().filter(|w| **w <= 0.01).count();
            if zeros > 0 {
                let each = (target - total) / zeros as f32;
                for w in &mut widths {
                    if *w <= 0.01 {
                        *w = each;
                    }
                }
            }
            let total: f32 = widths.iter().sum();
            if total < target {
                let k = target / total;
                for w in &mut widths {
                    *w *= k;
                }
            }
        }

        // --- row heights
        let mut heights = vec![1.0f32; rows.len()];
        let mut spanning: Vec<TableCellPlacement> = Vec::new();
        for cell in &cells {
            let span = cell.colspan.min(cols - cell.col).max(1);
            let cell_w: f32 =
                widths.iter().skip(cell.col).take(span).sum::<f32>() + spacing * (span - 1) as f32;
            let (_, h) = self.preferred_size(cell.node, &cell.style, cell_w);
            if cell.rowspan <= 1 {
                if cell.row < heights.len() {
                    heights[cell.row] = heights[cell.row].max(h);
                }
            } else {
                spanning.push(cell.clone());
            }
        }
        spanning.sort_by_key(|c| c.rowspan);
        for cell in spanning {
            let span = cell.rowspan.min(heights.len() - cell.row);
            if span == 0 {
                continue;
            }
            let span_h: f32 =
                heights.iter().skip(cell.row).take(span).sum::<f32>() + spacing * (span - 1) as f32;
            let cell_w: f32 = widths.iter().skip(cell.col).take(cell.colspan).sum();
            let (_, h) = self.preferred_size(cell.node, &cell.style, cell_w);
            if h > span_h {
                let extra = (h - span_h) / span as f32;
                for slot in cell.row..cell.row + span {
                    heights[slot] += extra;
                }
            }
        }

        TableLayout {
            widths,
            row_heights: heights,
            cells,
            row_styles: rows.into_iter().map(|(_, style)| style).collect(),
            spacing,
        }
    }

    fn render_table(&mut self, id: usize, abs_cb: Rect, content: Rect, style: &Style) {
        let _ = abs_cb;
        let layout = self.table_layout(id, content.width(), style);
        if layout.cells.is_empty() {
            return;
        }
        for cell in &layout.cells {
            let x = content.left() + layout.cell_x(cell.col);
            let y = content.top() + layout.cell_y(cell.row);
            let w = layout.cell_w(cell.col, cell.colspan);
            let h = layout.cell_h(cell.row, cell.rowspan);
            let m = edges(&cell.style, "margin");
            let rect = Rect::from_min_size(
                Pos2::new(x + m[3], y + m[0]),
                vec2((w - m[1] - m[3]).max(1.0), (h - m[0] - m[2]).max(1.0)),
            );
            let parent = layout.row_styles.get(cell.row).unwrap_or(style);
            self.render_node_forced(cell.node, rect, parent);
        }
    }

    fn register(
        &mut self,
        id: usize,
        rect: Rect,
        class: &str,
        tag: &str,
        position: &str,
        is_image: bool,
    ) {
        let screen = self.canvas.map(rect);
        if screen.width() < 2.0 || screen.height() < 2.0 {
            return;
        }
        if tag == "#text" {
            return;
        }
        // Show the id and first class, matching the breadcrumb labels, so an id
        // edit is visible on the canvas straight away.
        let id_attr = attr(&self.nodes[id], "id").unwrap_or("").trim().to_string();
        let mut label = format!("<{tag}");
        if !id_attr.is_empty() {
            label.push('#');
            label.push_str(&id_attr);
        }
        if let Some(first) = class.split_whitespace().next() {
            label.push('.');
            label.push_str(first);
        }
        label.push('>');
        self.boxes.push(HitBox {
            node: id,
            rect: screen.intersect(self.canvas.view),
            page_rect: rect,
            label,
            depth: self.nodes[id].depth,
            position: position.to_string(),
            is_image,
        });
    }

    fn painter_for_clip(&self) -> egui::Painter {
        let clip = intersect(self.canvas.map(self.clip), self.canvas.view);
        self.painter.with_clip_rect(clip)
    }

    fn paint_background(&mut self, rect: Rect, style: &Style) {
        let gradient_source = style
            .get("background-image")
            .or_else(|| style.get("background"))
            .map(str::to_string)
            .filter(|v| v.contains("gradient("));
        let color = style
            .get("background-color")
            .and_then(parse_color)
            .or_else(|| {
                style
                    .get("background")
                    .filter(|v| v.starts_with('#') || v.starts_with("rgb"))
                    .and_then(parse_color)
            })
            .unwrap_or(Color32::TRANSPARENT);
        let color = apply_opacity(color, style);
        let radius = parse_border_radius(style, rect);
        if color.a() > 0 {
            self.painter_for_clip().rect_filled(
                self.canvas.map(rect),
                radius * self.canvas.scale,
                color,
            );
        }
        if let Some(gradient) = gradient_source {
            if let Some((dir, stops)) = parse_linear_gradient(&gradient) {
                self.paint_linear_gradient(rect, dir, &stops, style);
            }
        }
        if let Some(url) = background_url(style) {
            if let Some(tex) = self.texture(&url) {
                let mode = style.get("background-size").unwrap_or("cover");
                let target = fit_rect(rect, tex.size_vec2(), mode);
                self.painter_for_clip().image(
                    tex.id(),
                    self.canvas.map(target),
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
        }
    }

    fn paint_linear_gradient(
        &self,
        rect: Rect,
        dir: (f32, f32),
        stops: &[(f32, Color32)],
        style: &Style,
    ) {
        let screen = self.canvas.map(rect);
        let extent = (rect.width() * dir.0.abs() + rect.height() * dir.1.abs()).max(1.0);
        let center = rect.center();
        let project = |p: Pos2| {
            let d = p - center;
            (0.5 + (d.x * dir.0 + d.y * dir.1) / extent).clamp(0.0, 1.0)
        };
        let corners = [
            screen.left_top(),
            screen.right_top(),
            screen.right_bottom(),
            screen.left_bottom(),
        ];
        let page_corners = [
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
        ];
        let mut mesh = egui::Mesh::default();
        for (corner, page_corner) in corners.iter().zip(page_corners.iter()) {
            let color = apply_opacity(color_along(stops, project(*page_corner)), style);
            mesh.vertices.push(egui::epaint::Vertex {
                pos: *corner,
                uv: Pos2::ZERO,
                color,
            });
        }
        mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
        self.painter_for_clip().add(egui::Shape::mesh(mesh));
    }

    fn paint_image_element(&mut self, id: usize, content: Rect, style: &Style) {
        let src = attr(&self.nodes[id], "src")
            .or_else(|| attr(&self.nodes[id], "data-src"))
            .unwrap_or("")
            .to_string();
        let mut tex = self.texture(&src);
        // A legacy rollover swaps this picture while its trigger (usually the
        // enclosing link) is under the pointer. If the over file is missing,
        // the normal picture stays instead of a grey placeholder.
        if let Some((over, trigger)) = self.rollovers.get(&id).cloned() {
            if self.hover_chain.contains(&trigger) {
                if let Some(over_tex) = self.texture(&over) {
                    tex = Some(over_tex);
                }
            }
        }
        let Some(tex) = tex else {
            // A quiet placeholder keeps missing images visible instead of blank.
            let p = self.painter_for_clip();
            let r = self.canvas.map(content);
            p.rect_filled(r, 0.0, Color32::from_rgb(0x2a, 0x2f, 0x35));
            p.rect_stroke(
                r,
                0.0,
                Stroke::new(1.0, Color32::from_rgb(0x4c, 0x55, 0x5e)),
                StrokeKind::Inside,
            );
            p.text(
                r.center(),
                Align2::CENTER_CENTER,
                "image",
                FontId::proportional(10.0 * self.canvas.scale.max(0.7)),
                Color32::from_rgb(0x8a, 0x96, 0xa2),
            );
            return;
        };
        let fit = style.get("object-fit").unwrap_or("fill");
        let target = fit_rect(content, tex.size_vec2(), fit);
        self.painter_for_clip().image(
            tex.id(),
            self.canvas.map(target),
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    }

    /// Load (and cache) a texture for a site-relative image URL.
    fn texture(&mut self, src: &str) -> Option<TextureHandle> {
        load_texture(self.ctx, self.bases, self.textures, src)
    }

    fn paint_borders(&self, rect: Rect, style: &Style) {
        let (widths, color, dotted) = parse_border(style);
        let scaled = self.canvas.map(rect);
        let s = self.canvas.scale;
        let p = self.painter_for_clip();
        for side in 0..4 {
            let w = widths[side] * s;
            if w <= 0.05 {
                continue;
            }
            let strip = match side {
                0 => Rect::from_min_max(scaled.min, Pos2::new(scaled.right(), scaled.top() + w)),
                1 => Rect::from_min_max(Pos2::new(scaled.right() - w, scaled.top()), scaled.max),
                2 => Rect::from_min_max(Pos2::new(scaled.left(), scaled.bottom() - w), scaled.max),
                _ => Rect::from_min_max(scaled.min, Pos2::new(scaled.left() + w, scaled.bottom())),
            };
            if dotted {
                self.paint_dotted(strip, color, side % 2 == 0);
            } else {
                p.rect_filled(strip, 0.0, color);
            }
        }
    }

    fn paint_dotted(&self, strip: Rect, color: Color32, horizontal: bool) {
        let p = self.painter_for_clip();
        let step = 3.0;
        if horizontal {
            let mut x = strip.left();
            while x < strip.right() {
                p.rect_filled(
                    Rect::from_min_size(Pos2::new(x, strip.center().y), vec2(1.4, 1.0)),
                    0.0,
                    color,
                );
                x += step;
            }
        } else {
            let mut y = strip.top();
            while y < strip.bottom() {
                p.rect_filled(
                    Rect::from_min_size(Pos2::new(strip.center().x, y), vec2(1.0, 1.4)),
                    0.0,
                    color,
                );
                y += step;
            }
        }
    }

    fn paint_text_block(&self, text: &str, content: Rect, style: &Style) {
        if content.width() < 2.0 {
            return;
        }
        let display_text = transform_text(text, style, true);
        if display_text.trim().is_empty() {
            return;
        }
        let font = self.font(style, "");
        let color = self.text_color(style);
        let lh = self.line_height(style) * self.canvas.scale;
        let max_w = content.width() * self.canvas.scale;
        let align = style.get("text-align").unwrap_or("left");
        let decoration = style
            .get("text-decoration-line")
            .or_else(|| style.get("text-decoration"))
            .unwrap_or("none")
            .to_ascii_lowercase();
        let italic = style
            .get("font-style")
            .map(|v| v == "italic" || v == "oblique")
            .unwrap_or(false);
        let underline = decoration.contains("underline");
        let strike = decoration.contains("line-through");
        let spacing = self
            .len(style, "letter-spacing", content.width())
            .unwrap_or(0.0)
            * self.canvas.scale;
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = max_w.max(1.0);
        job.halign = egui::Align::LEFT;
        job.justify = align == "justify";
        job.break_on_newline = true;
        job.append(
            &display_text,
            0.0,
            egui::text::TextFormat {
                font_id: font,
                color,
                extra_letter_spacing: spacing,
                line_height: Some(lh.max(1.0)),
                italics: italic,
                underline: if underline {
                    Stroke::new(1.0, color)
                } else {
                    Stroke::NONE
                },
                strikethrough: if strike {
                    Stroke::new(1.0, color)
                } else {
                    Stroke::NONE
                },
                ..Default::default()
            },
        );
        let p = self.painter_for_clip();
        let galley = p.layout_job(job);
        let left = content.left() * self.canvas.scale + self.canvas.origin.x;
        let right = content.right() * self.canvas.scale + self.canvas.origin.x;
        let x = match align {
            "center" => (left + right) / 2.0 - galley.size().x / 2.0,
            "right" => right - galley.size().x,
            _ => left,
        };
        let mut y = content.top() * self.canvas.scale + self.canvas.origin.y;
        // vertical-align moves the text inside a fixed-height box (absolute
        // panels, table cells, buttons) so the canvas matches what a browser
        // does with middle/bottom alignment.
        let box_h = content.height() * self.canvas.scale;
        let text_h = galley.size().y;
        match style
            .get("vertical-align")
            .unwrap_or("baseline")
            .to_ascii_lowercase()
            .as_str()
        {
            "middle" | "center" => y += ((box_h - text_h) / 2.0).max(0.0),
            "bottom" | "text-bottom" => y += (box_h - text_h).max(0.0),
            _ => {}
        }
        if let Some(shadow) = style.get("text-shadow") {
            if let Some((dx, dy, sc)) = parse_text_shadow(shadow, self.canvas.scale) {
                p.galley(Pos2::new(x + dx, y + dy), galley.clone(), sc);
            }
        }
        p.galley(Pos2::new(x, y), galley, color);
    }

    fn inline_galley(&self, text: &str, style: &Style, tag: &str) -> std::sync::Arc<egui::Galley> {
        let font = self.font(style, tag);
        let color = self.text_color(style);
        let lh = self.line_height(style) * self.canvas.scale;
        let spacing = self.len(style, "letter-spacing", 400.0).unwrap_or(0.0) * self.canvas.scale;
        let decoration = style
            .get("text-decoration-line")
            .or_else(|| style.get("text-decoration"))
            .unwrap_or("none")
            .to_ascii_lowercase();
        let mut job = egui::text::LayoutJob::default();
        job.append(
            text,
            0.0,
            egui::text::TextFormat {
                font_id: font,
                color,
                extra_letter_spacing: spacing,
                line_height: Some(lh.max(1.0)),
                italics: style
                    .get("font-style")
                    .map(|v| v == "italic" || v == "oblique")
                    .unwrap_or(false),
                underline: if decoration.contains("underline") {
                    Stroke::new(1.0, color)
                } else {
                    Stroke::NONE
                },
                strikethrough: if decoration.contains("line-through") {
                    Stroke::new(1.0, color)
                } else {
                    Stroke::NONE
                },
                ..Default::default()
            },
        );
        self.painter.layout_job(job)
    }

    /// Width of a block's inline content assuming it fits on one line, or
    /// None when it contains a line break, an image, or a nested inline box
    /// whose size we cannot know without laying it out. Used to honour
    /// `text-align` for headings and wrappers made only of text and links.
    fn inline_text_single_line(&self, id: usize, style: &Style) -> Option<f32> {
        let space_w = self.inline_galley(" ", style, "").size().x;
        let mut total = 0.0f32;
        let mut pending_space = false;
        for child in self.nodes[id].children.clone() {
            let node = &self.nodes[child];
            match node.kind {
                1 => {
                    let raw = decode_entities(&node.text);
                    let text = transform_text(&raw, style, true);
                    if text.is_empty() {
                        if raw.chars().any(char::is_whitespace) {
                            pending_space = true;
                        }
                        continue;
                    }
                    if total > 0.0
                        && (pending_space || raw.chars().next().is_some_and(char::is_whitespace))
                    {
                        total += space_w;
                    }
                    pending_space = false;
                    total += self.inline_galley(&text, style, "").size().x;
                }
                0 => {
                    if node.tag == "br" || node.tag == "img" {
                        return None;
                    }
                    let cs = resolve_style(self.nodes, self.rules, child, style, self.hover_chain);
                    if cs.get("display") == Some("none") {
                        continue;
                    }
                    let display = cs.get("display").unwrap_or("inline");
                    if display != "inline" {
                        return None;
                    }
                    let text = transform_text(&direct_text(self.nodes, child), &cs, true);
                    if text.is_empty()
                        || self.nodes[child]
                            .children
                            .iter()
                            .any(|c| self.nodes[*c].kind == 0)
                    {
                        return None;
                    }
                    total += self.inline_galley(&text, &cs, &node.tag).size().x;
                }
                _ => return None,
            }
        }
        if total > 0.0 { Some(total) } else { None }
    }

    fn inline_children(&mut self, id: usize, content: Rect, style: &Style, _glow: bool) {
        let lh = self.line_height(style) * self.canvas.scale;
        let color = self.text_color(style);
        let s = self.canvas.scale;
        let origin = self.canvas.origin;
        let left = content.left() * s + origin.x;
        let right = content.right() * s + origin.x;
        // text-align applies to inline content too. A heading like
        // `<h1><a>Title</a></h1>` is laid out here rather than by
        // paint_text_block, so without an offset the alignment buttons looked
        // broken on exactly the elements people centre most. Only single-line
        // content is measured up front; wrapped inline text keeps the normal
        // left-to-right flow rather than guessing the line breaks twice.
        let align = style.get("text-align").unwrap_or("left");
        let mut start_dx = 0.0;
        if align == "center" || align == "right" {
            if let Some(w) = self.inline_text_single_line(id, style) {
                let avail = right - left;
                if w <= avail + 0.5 {
                    start_dx = if align == "center" {
                        ((avail - w) / 2.0).max(0.0)
                    } else {
                        (avail - w).max(0.0)
                    };
                }
            }
        }
        let mut x = left + start_dx;
        let mut y = content.top() * s + origin.y;
        let mut first_word = true;
        let mut line_has_content = false;
        // Whitespace between inline elements (`</a> <a>`) is real spacing in a
        // browser. Dropping it glued navigation links together, so remember it
        // and spend it before the next inline box or word.
        let mut pending_space = false;
        let space_w = self.inline_galley(" ", style, "").size().x;
        let mut absolute: Vec<(usize, Style, bool)> = Vec::new();
        let p = self.painter_for_clip();

        for child in self.nodes[id].children.clone() {
            let node = &self.nodes[child];
            match node.kind {
                1 => {
                    let raw = decode_entities(&node.text);
                    let text = transform_text(&raw, style, true);
                    if text.is_empty() {
                        if raw.chars().any(char::is_whitespace) {
                            pending_space = true;
                        }
                        continue;
                    }
                    if line_has_content
                        && (pending_space || raw.chars().next().is_some_and(char::is_whitespace))
                    {
                        x += space_w;
                    }
                    pending_space = false;
                    let words: Vec<&str> = text.split(' ').collect();
                    for (i, word) in words.iter().enumerate() {
                        if word.is_empty() {
                            continue;
                        }
                        let mut piece = String::new();
                        if i > 0 && !first_word {
                            piece.push(' ');
                        }
                        piece.push_str(word);
                        let galley = self.inline_galley(&piece, style, "");
                        if x + galley.size().x > right && line_has_content {
                            x = left;
                            y += lh;
                            first_word = true;
                        }
                        if let Some(shadow) = style.get("text-shadow") {
                            if let Some((dx, dy, sc)) = parse_text_shadow(shadow, s) {
                                p.galley(Pos2::new(x + dx, y + dy), galley.clone(), sc);
                            }
                        }
                        p.galley(Pos2::new(x, y), galley.clone(), color);
                        x += galley.size().x;
                        first_word = false;
                        line_has_content = true;
                    }
                }
                0 => {
                    let tag = node.tag.clone();
                    if tag == "br" {
                        x = left;
                        y += lh;
                        first_word = true;
                        line_has_content = false;
                        pending_space = false;
                        continue;
                    }
                    let class = attr(node, "class").unwrap_or("").to_string();
                    let cs = resolve_style(self.nodes, self.rules, child, style, self.hover_chain);
                    if cs.get("display") == Some("none") {
                        continue;
                    }
                    let position = cs.get("position").unwrap_or("static").to_string();
                    if position == "absolute" || position == "fixed" {
                        absolute.push((child, cs, position == "fixed"));
                        continue;
                    }
                    let display = cs.get("display").unwrap_or("inline").to_string();
                    let block_level = matches!(
                        display.as_str(),
                        "block" | "flex" | "grid" | "list-item" | "table"
                    );
                    let m = edges(&cs, "margin");
                    if block_level {
                        // A CSS block inside an inline formatting context starts
                        // its own line. Navigation menus that style links as
                        // blocks used to be squeezed onto one line.
                        if line_has_content {
                            y += lh;
                        }
                        x = left;
                        line_has_content = false;
                        pending_space = false;
                        let page_y = (y - origin.y) / s + m[0];
                        let (w, h) = self.preferred_size(child, &cs, content.width());
                        let page_rect = Rect::from_min_size(
                            Pos2::new(content.left() + m[3], page_y),
                            vec2(w.max(1.0), h.max(1.0)),
                        );
                        self.render_node_forced(child, page_rect, style);
                        y += (h + m[0] + m[2]) * s;
                        first_word = true;
                        continue;
                    }
                    let text = transform_text(&direct_text(self.nodes, child), &cs, true);
                    let has_element_children = self.nodes[child]
                        .children
                        .iter()
                        .any(|c| self.nodes[*c].kind == 0 && self.nodes[*c].tag != "br");
                    if text.is_empty() || has_element_children {
                        // Inline wrappers such as `<a><img></a>` and inline
                        // blocks with their own children still paint their box.
                        let avail_w = ((right - x) / s - m[1] - m[3]).max(1.0);
                        let (w, h) = self.preferred_size(child, &cs, avail_w);
                        let total_w = (w + m[1] + m[3]) * s;
                        if x + total_w > right && line_has_content {
                            x = left;
                            y += lh;
                            first_word = true;
                            pending_space = false;
                        }
                        if pending_space && line_has_content {
                            x += space_w;
                        }
                        pending_space = false;
                        x += m[3] * s;
                        if w > 0.5 && h > 0.5 {
                            let page_rect = Rect::from_min_size(
                                Pos2::new((x - origin.x) / s, (y - origin.y) / s + m[0]),
                                vec2(w, h),
                            );
                            self.render_node_forced(child, page_rect, style);
                        }
                        x += w * s + m[1] * s;
                        line_has_content = true;
                        first_word = false;
                        continue;
                    }
                    let cc = self.text_color(&cs);
                    let pad = edges(&cs, "padding");
                    let pad_x = (pad[1] + pad[3]) * s;
                    let pad_y = (pad[0] + pad[2]) * s;
                    let child_lh = self.line_height(&cs) * s;
                    let pieces: Vec<&str> = text.split('\n').collect();
                    let mut galley = self.inline_galley(&text, &cs, &tag);
                    if pieces.len() > 1 {
                        galley = self.inline_galley(pieces[0], &cs, &tag);
                    }
                    let explicit_w = self.len(&cs, "width", content.width());
                    let explicit_h = self.len(&cs, "height", content.height());
                    let box_w = explicit_w.map(|w| w * s).unwrap_or(galley.size().x) + pad_x;
                    let box_h = explicit_h
                        .map(|h| h * s)
                        .unwrap_or_else(|| child_lh.max(galley.size().y) + pad_y);
                    let total_w = box_w + (m[1] + m[3]) * s;
                    if x + total_w > right && line_has_content {
                        x = left;
                        y += lh;
                        first_word = true;
                        pending_space = false;
                    }
                    if pending_space && line_has_content {
                        x += space_w;
                    }
                    pending_space = false;
                    x += m[3] * s;
                    let top = y + m[0] * s;
                    let box_rect = Rect::from_min_size(Pos2::new(x, top), vec2(box_w, box_h));
                    let radius = parse_border_radius(&cs, box_rect) * s;
                    let bg = cs
                        .get("background-color")
                        .and_then(parse_color)
                        .or_else(|| cs.get("background").and_then(parse_color));
                    if let Some(bg) = bg {
                        p.rect_filled(box_rect, radius, apply_opacity(bg, &cs));
                    }
                    let (bw, bc, dotted) = parse_border(&cs);
                    if bw.iter().any(|w| *w > 0.0) {
                        if dotted {
                            self.paint_dotted(
                                Rect::from_min_max(
                                    box_rect.min,
                                    Pos2::new(box_rect.right(), box_rect.top() + 1.0),
                                ),
                                bc,
                                true,
                            );
                        } else {
                            p.rect_stroke(
                                box_rect,
                                radius,
                                Stroke::new(1.0, bc),
                                StrokeKind::Inside,
                            );
                        }
                    }
                    if let Some(shadow) = cs.get("text-shadow") {
                        if let Some((dx, dy, sc)) = parse_text_shadow(shadow, s) {
                            p.galley(
                                Pos2::new(x + pad_x / 2.0 + dx, top + pad_y / 2.0 + dy),
                                galley.clone(),
                                sc,
                            );
                        }
                    }
                    p.galley(
                        Pos2::new(x + pad_x / 2.0, top + pad_y / 2.0),
                        galley.clone(),
                        cc,
                    );
                    let page_box = self.screen_to_page(box_rect);
                    self.register(child, page_box, &class, &tag, &position, false);
                    x += box_w + m[1] * s;
                    first_word = false;
                    line_has_content = true;
                }
                _ => {}
            }
        }
        // Absolutely positioned children are above the inline text.
        for (child, cs, fixed) in absolute {
            let cb = if fixed {
                self.canvas.page
            } else {
                self.containing
            };
            let mut ignored = 0.0;
            self.render_node(child, cb, style, &mut ignored);
        }
    }

    fn font(&self, style: &Style, tag: &str) -> FontId {
        let size = px_of(style, "font-size").unwrap_or_else(|| match tag {
            "h1" => 24.0,
            "h2" => 18.0,
            "h3" => 14.0,
            _ => 12.0,
        }) * self.canvas.scale;
        let family = style.get("font-family").unwrap_or("").to_ascii_lowercase();
        let weight = style.get("font-weight").unwrap_or("normal");
        let bold = weight == "bold"
            || weight == "700"
            || tag == "b"
            || tag == "strong"
            || tag == "h1"
            || tag == "h2";
        let fam =
            if family.contains("georgia") || family.contains("times") || family.contains("serif") {
                if bold {
                    FontFamily::Name("serif-bold".into())
                } else {
                    FontFamily::Name("serif".into())
                }
            } else if family.contains("arial black") || family.contains("impact") {
                FontFamily::Name("black".into())
            } else if family.contains("verdana")
                || family.contains("arial")
                || family.contains("geneva")
                || family.contains("sans")
            {
                if bold {
                    FontFamily::Name("sans-bold".into())
                } else {
                    FontFamily::Name("sans".into())
                }
            } else if bold {
                FontFamily::Name("ui-bold".into())
            } else {
                FontFamily::Proportional
            };
        FontId::new(size.max(4.0), fam)
    }

    fn line_height(&self, style: &Style) -> f32 {
        let size = px_of(style, "font-size").unwrap_or(12.0);
        match style.get("line-height") {
            Some(v) if v.ends_with('%') => parse_px(v) * size / 100.0,
            Some(v) if v.ends_with("em") => parse_px(v) * size,
            Some(v) if v.ends_with("px") => parse_px(v),
            Some(v) if v.parse::<f32>().is_ok() => v.parse::<f32>().unwrap_or(1.4) * size,
            _ => size * 1.4,
        }
    }

    fn text_color(&self, style: &Style) -> Color32 {
        style
            .get("color")
            .and_then(parse_color)
            .unwrap_or(Color32::from_rgb(0x22, 0x22, 0x22))
    }

    fn measure(&mut self, id: usize, width: f32, style: &Style) -> f32 {
        self.preferred_size(id, style, width).1
    }

    fn screen_to_page(&self, rect: Rect) -> Rect {
        Rect::from_min_max(
            (rect.min - self.canvas.origin.to_vec2()) / self.canvas.scale,
            (rect.max - self.canvas.origin.to_vec2()) / self.canvas.scale,
        )
    }
}

/// Split a CSS value at top-level whitespace, keeping `minmax(180px, 1fr)`
/// and quoted strings together.
fn split_css_tokens(value: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    for (i, ch) in value.char_indices() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => quote = Some(ch),
            '(' => depth += 1,
            ')' => depth -= 1,
            c if c.is_whitespace() && depth == 0 => {
                if i > start {
                    out.push(value[start..i].trim());
                }
                start = i + ch.len_utf8();
            }
            _ => {}
        }
    }
    if start < value.len() {
        out.push(value[start..].trim());
    }
    out.into_iter().filter(|s| !s.is_empty()).collect()
}

fn split_top_comma(value: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut start = 0usize;
    for (i, ch) in value.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                out.push(value[start..i].trim().to_string());
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(value[start..].trim().to_string());
    out
}

fn matching_paren(s: &str) -> Option<usize> {
    let mut depth = 0i32;
    for (i, ch) in s.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

fn resolve_track_fr(token: &str) -> Option<f32> {
    let v = token.trim().to_ascii_lowercase();
    if v.starts_with("minmax(") {
        let parts = split_top_comma(&v[v.find('(')? + 1..v.rfind(')')?]);
        return parts.get(1).and_then(|p| resolve_track_fr(p));
    }
    v.strip_suffix("fr")?.trim().parse().ok()
}

fn resolve_track_len(token: &str, avail: f32) -> f32 {
    let v = token.trim();
    let lower = v.to_ascii_lowercase();
    if lower.starts_with("minmax(") {
        if let Some(inner) = v.find('(').and_then(|i| v.rfind(')').map(|j| &v[i + 1..j])) {
            let parts = split_top_comma(inner);
            return parts
                .first()
                .map(|p| resolve_track_len(p, avail))
                .unwrap_or(0.0);
        }
    }
    if lower.starts_with("fit-content(") {
        if let Some(inner) = v.find('(').and_then(|i| v.rfind(')').map(|j| &v[i + 1..j])) {
            return parse_len(inner, avail, 16.0, 1000.0, 800.0).unwrap_or(avail);
        }
    }
    parse_len(v, avail, 16.0, 1000.0, 800.0).unwrap_or(0.0)
}

/// Expand `repeat(3, 1fr 20px)` and auto-fill repeats into a flat track list.
pub fn expand_grid_tracks(template: &str, avail: f32, gap: f32) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = template.trim();
    let mut guard = 0;
    while !rest.is_empty() && guard < 64 {
        guard += 1;
        let lower = rest.to_ascii_lowercase();
        if lower.starts_with("repeat(") {
            if let Some(close) = matching_paren(rest) {
                let inner = &rest[7..close];
                let parts = split_top_comma(inner);
                if parts.len() == 2 {
                    let inner_tracks = expand_grid_tracks(&parts[1], avail, gap);
                    let count = parts[0]
                        .trim()
                        .parse::<usize>()
                        .ok()
                        .or_else(|| {
                            let min = inner_tracks
                                .first()
                                .map(|t| resolve_track_len(t, avail))
                                .unwrap_or(240.0)
                                .max(40.0);
                            Some((((avail + gap) / (min + gap)).floor() as usize).max(1))
                        })
                        .unwrap_or(1);
                    for _ in 0..count.min(24) {
                        out.extend(inner_tracks.iter().cloned());
                    }
                    rest = rest[close + 1..].trim_start();
                    continue;
                }
            }
        }
        let mut depth = 0i32;
        let mut end = rest.len();
        for (i, ch) in rest.char_indices() {
            match ch {
                '(' => depth += 1,
                ')' => depth -= 1,
                c if c.is_whitespace() && depth == 0 => {
                    end = i;
                    break;
                }
                _ => {}
            }
        }
        let token = rest[..end].trim();
        if !token.is_empty() {
            out.push(token.to_string());
        }
        rest = rest[end..].trim_start();
    }
    out
}

fn capitalize_words(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut new_word = true;
    for c in text.chars() {
        if c.is_whitespace() {
            new_word = true;
            out.push(c);
        } else if new_word {
            out.extend(c.to_uppercase());
            new_word = false;
        } else {
            out.push(c);
        }
    }
    out
}

fn transform_text(text: &str, style: &Style, collapse_ws: bool) -> String {
    let mut out = if collapse_ws {
        text.split('\n')
            .map(collapse)
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        text.to_string()
    };
    match style.get("text-transform").unwrap_or("none") {
        "uppercase" => out = out.to_uppercase(),
        "lowercase" => out = out.to_lowercase(),
        "capitalize" => out = capitalize_words(&out),
        _ => {}
    }
    out
}

fn has_inline_only(nodes: &[NNode], id: usize) -> bool {
    let mut inline = false;
    for child in &nodes[id].children {
        let n = &nodes[*child];
        if n.kind != 0 {
            continue;
        }
        match n.tag.as_str() {
            "a" | "span" | "b" | "i" | "em" | "strong" | "br" => inline = true,
            _ => return false,
        }
    }
    inline
}

fn direct_text(nodes: &[NNode], id: usize) -> String {
    let mut out = String::new();
    for child in &nodes[id].children {
        let n = &nodes[*child];
        if n.kind == 1 {
            out.push_str(&n.text);
        } else if n.kind == 0 && n.tag == "br" {
            out.push('\n');
        }
    }
    decode_entities(&out)
}

fn first_element_child(nodes: &[NNode], id: usize) -> Option<usize> {
    nodes[id]
        .children
        .iter()
        .copied()
        .find(|c| nodes[*c].kind == 0)
}

fn first_descendant(nodes: &[NNode], id: usize, tag: &str) -> Option<usize> {
    for c in &nodes[id].children {
        let n = &nodes[*c];
        if n.kind == 0 {
            if n.tag == tag {
                return Some(*c);
            }
            if let Some(found) = first_descendant(nodes, *c, tag) {
                return Some(found);
            }
        }
    }
    None
}

fn attr<'a>(node: &'a NNode, name: &str) -> Option<&'a str> {
    node.attrs
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case(name))
        .map(|a| a.value.as_str())
}

/// The hovered element plus every ancestor, which is what `:hover` matches in
/// a browser (a picture inside a link keeps the link hovered).
fn hover_chain_for(nodes: &[NNode], hovered: Option<usize>) -> HashSet<usize> {
    let mut chain = HashSet::new();
    let mut current = hovered.filter(|id| *id < nodes.len());
    while let Some(id) = current {
        if !chain.insert(id) {
            break;
        }
        let parent = nodes[id].parent;
        current = if parent >= 0 {
            Some(parent as usize)
        } else {
            None
        };
    }
    chain
}

/// Read the quoted strings out of a short inline script handler.
fn quoted_strings(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let quote = chars[i];
        if quote == '\'' || quote == '"' {
            i += 1;
            let mut piece = String::new();
            while i < chars.len() && chars[i] != quote {
                if chars[i] == '\\' && i + 1 < chars.len() {
                    piece.push(chars[i + 1]);
                    i += 2;
                } else {
                    piece.push(chars[i]);
                    i += 1;
                }
            }
            out.push(piece);
        }
        i += 1;
    }
    out
}

fn looks_like_image_path(value: &str) -> bool {
    let lower = value.trim().to_ascii_lowercase();
    if lower.is_empty() || lower.starts_with('#') || lower.starts_with("javascript:") {
        return false;
    }
    let path = lower.split(['?', '#']).next().unwrap_or("");
    [
        ".gif", ".png", ".jpg", ".jpeg", ".webp", ".bmp", ".svg", ".avif",
    ]
    .iter()
    .any(|ext| path.ends_with(ext))
}

/// Parse the rollover calls that Dreamweaver writes into inline handlers,
/// e.g. `MM_swapImage('logo','','images/logo-over.gif',1)`,
/// `MM_swapImgOver('logo','images/logo-over.gif')` and
/// `onmouseover="this.src='images/logo-over.gif'"`, plus the file list that
/// `MM_preloadImages(...)` warms up. The page's own scripts are not executed;
/// this pass reads only their declared picture names.
fn parse_rollovers(nodes: &[NNode]) -> (HashMap<usize, (String, usize)>, Vec<String>) {
    let mut ids: HashMap<&str, usize> = HashMap::new();
    for (i, node) in nodes.iter().enumerate() {
        if node.kind != 0 {
            continue;
        }
        if let Some(id) = attr(node, "id") {
            if !id.is_empty() {
                ids.insert(id, i);
            }
        }
        if let Some(name) = attr(node, "name") {
            if !name.is_empty() {
                ids.entry(name).or_insert(i);
            }
        }
    }

    let mut pairs: HashMap<usize, (String, usize)> = HashMap::new();
    let mut preloads: Vec<String> = Vec::new();
    let mut add_preload = |path: &str, preloads: &mut Vec<String>| {
        if looks_like_image_path(path) && !preloads.iter().any(|p| p == path) {
            preloads.push(path.to_string());
        }
    };

    for (i, node) in nodes.iter().enumerate() {
        if node.kind != 0 {
            continue;
        }
        for attribute in &node.attrs {
            let name = attribute.name.to_ascii_lowercase();
            let value = attribute.value.as_str();
            if name == "onload" || name == "onmouseover" || name == "onmouseenter" {
                for statement in value.split(';') {
                    let lower = statement.to_ascii_lowercase();
                    if lower.contains("preloadimages") {
                        for literal in quoted_strings(statement) {
                            add_preload(&literal, &mut preloads);
                        }
                        continue;
                    }
                    if lower.contains("swapimgrestore") || lower.contains("swapimagerestore") {
                        continue;
                    }
                    // Each picture path belongs to the closest preceding
                    // non-path argument: the id in MM_swapImage / MM_swapImgOver,
                    // or the picture's own id in document.images['x'].src.
                    let mut target: Option<String> = None;
                    for literal in quoted_strings(statement) {
                        if looks_like_image_path(&literal) {
                            let trigger = i;
                            let image = match target.as_deref().and_then(|id| ids.get(id).copied())
                            {
                                Some(node_id) if nodes[node_id].tag.eq_ignore_ascii_case("img") => {
                                    node_id
                                }
                                Some(node_id) => match first_descendant(nodes, node_id, "img") {
                                    Some(found) => found,
                                    None => continue,
                                },
                                None => {
                                    if nodes[i].tag.eq_ignore_ascii_case("img") {
                                        i
                                    } else {
                                        match first_descendant(nodes, i, "img") {
                                            Some(found) => found,
                                            None => continue,
                                        }
                                    }
                                }
                            };
                            pairs.insert(image, (literal.clone(), trigger));
                        } else if !literal.is_empty() {
                            target = Some(literal);
                        }
                    }
                }
            }
        }
        // A page can also call MM_preloadImages from a script block. Only the
        // literal file names are read; no JavaScript is run.
        if node.kind == 1 && node.text.contains("MM_preloadImages") {
            for statement in node.text.split(';') {
                if statement.contains("MM_preloadImages") {
                    for literal in quoted_strings(statement) {
                        add_preload(&literal, &mut preloads);
                    }
                }
            }
        }
    }
    (pairs, preloads)
}

fn collapse(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = false;
    for c in text.chars() {
        if c.is_whitespace() {
            space = true;
        } else {
            if space && !out.is_empty() {
                out.push(' ');
            }
            space = false;
            out.push(c);
        }
    }
    out.trim().to_string()
}

fn decode_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'&' {
            if let Some(end) = text[i..].find(';') {
                let entity = &text[i + 1..i + end];
                let replacement = match entity {
                    "amp" => Some("&"),
                    "lt" => Some("<"),
                    "gt" => Some(">"),
                    "quot" => Some("\""),
                    "apos" => Some("'"),
                    "nbsp" => Some(" "),
                    "mdash" => Some("—"),
                    "ndash" => Some("–"),
                    "hellip" => Some("…"),
                    "ldquo" => Some("“"),
                    "rdquo" => Some("”"),
                    "lsquo" => Some("‘"),
                    "rsquo" => Some("’"),
                    "laquo" => Some("«"),
                    "raquo" => Some("»"),
                    "times" => Some("×"),
                    "deg" => Some("°"),
                    "copy" => Some("©"),
                    "middot" => Some("·"),
                    _ => None,
                };
                if let Some(r) = replacement {
                    out.push_str(r);
                    i += end + 1;
                    continue;
                }
            }
        }
        let c = text[i..].chars().next().unwrap_or(' ');
        out.push(c);
        i += c.len_utf8();
    }
    out
}

fn wrap_text(
    painter: &egui::Painter,
    text: &str,
    font: &FontId,
    max_w: f32,
    spacing: f32,
) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let normalized = collapse(paragraph);
        if normalized.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut line = String::new();
        for word in normalized.split(' ') {
            let candidate = if line.is_empty() {
                word.to_string()
            } else {
                format!("{line} {word}")
            };
            let width = painter
                .layout_no_wrap(candidate.clone(), font.clone(), Color32::WHITE)
                .size()
                .x
                + spacing * candidate.chars().count() as f32;
            if width > max_w && !line.is_empty() {
                lines.push(line);
                line = word.to_string();
            } else {
                line = candidate;
            }
        }
        if !line.is_empty() {
            lines.push(line);
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

fn resolve_style(
    nodes: &[NNode],
    rules: &[NRule],
    id: usize,
    parent: &Style,
    hover: &HashSet<usize>,
) -> Style {
    let node = &nodes[id];
    let mut style = Style::default();
    for key in [
        "color",
        "font-family",
        "font-size",
        "font-weight",
        "font-style",
        "line-height",
        "letter-spacing",
        "text-transform",
        "text-align",
    ] {
        if let Some(v) = parent.get(key) {
            style.set(key, v);
        }
    }
    for (k, v) in ua_defaults(&node.tag) {
        style.set(k, v);
    }
    if node.kind == 0 {
        // Presentational attributes from the HTML 3.2/4 era. Slice exports rely
        // on them for the table geometry, page margins and background colour.
        let tag = node.tag.to_ascii_lowercase();
        if tag == "body" {
            if let Some(v) = attr(node, "bgcolor") {
                style.set("background-color", v);
            }
            if let Some(v) = attr(node, "text") {
                style.set("color", v);
            }
            let margins = [
                "topmargin",
                "marginheight",
                "rightmargin",
                "bottommargin",
                "leftmargin",
                "marginwidth",
            ];
            if margins.iter().any(|m| attr(node, m).is_some()) {
                let top = attr(node, "topmargin")
                    .or_else(|| attr(node, "marginheight"))
                    .unwrap_or("0");
                let right = attr(node, "rightmargin").unwrap_or("0");
                let bottom = attr(node, "bottommargin").unwrap_or("0");
                let left = attr(node, "leftmargin")
                    .or_else(|| attr(node, "marginwidth"))
                    .unwrap_or("0");
                style.set(
                    "margin",
                    &format!(
                        "{} {} {} {}",
                        css_attr_len(top),
                        css_attr_len(right),
                        css_attr_len(bottom),
                        css_attr_len(left)
                    ),
                );
            }
        } else if tag == "table" || tag == "td" || tag == "th" {
            for (attr_name, prop) in [("width", "width"), ("height", "height")] {
                if style.get(prop).is_none() {
                    if let Some(v) = attr(node, attr_name) {
                        style.set(prop, &css_attr_len(v));
                    }
                }
            }
            if let Some(v) = attr(node, "bgcolor") {
                style.set("background-color", v);
            }
            if let Some(v) = attr(node, "align") {
                style.set("text-align", v);
            }
        }
    }
    if node.kind == 0 && node.tag.eq_ignore_ascii_case("a") {
        // HTML 3.2/4 page-wide link colours live on <body link alink vlink>.
        // They act as the default for links, before any stylesheet rule.
        let mut cur = node.parent;
        while cur >= 0 {
            let ancestor = &nodes[cur as usize];
            if ancestor.tag.eq_ignore_ascii_case("body") {
                let key = if hover.contains(&id) { "alink" } else { "link" };
                if let Some(value) = attr(ancestor, key) {
                    style.set("color", value);
                }
                break;
            }
            cur = ancestor.parent;
        }
    }
    if node.kind == 0 {
        // Cascade by specificity, then source order. Without this, a later
        // helper class could override the id selector that carries an AP
        // div's position, which is what made layered layouts collapse.
        let mut matched: Vec<(u32, usize)> = Vec::new();
        for (order, rule) in rules.iter().enumerate() {
            if matches_selector(nodes, id, &rule.selector, hover) {
                matched.push((selector_specificity(&rule.selector), order));
            }
        }
        matched.sort_by_key(|(spec, order)| (*spec, *order));
        for (_, order) in matched {
            for (k, v) in &rules[order].decls {
                style.set(k, v);
            }
        }
        if let Some(inline) = attr(node, "style") {
            for decl in split_decls(&inline) {
                if let Some((k, v)) = decl.split_once(':') {
                    style.set(k.trim(), v.trim());
                }
            }
        }
    }
    // Font sizes inherit as computed pixels. Resolving `em` here means nested
    // headings and labels keep their proportions no matter how deep they sit.
    if let Some(raw) = style.get("font-size").map(str::to_string) {
        let parent_px = parent.get("font-size").and_then(font_px).unwrap_or(16.0);
        if let Some(px) = parse_len(&raw, parent_px, parent_px, 1000.0, 800.0) {
            style.set("font-size", &format!("{px}px"));
        }
    }
    style
}

fn font_px(value: &str) -> Option<f32> {
    let v = value.trim();
    if let Some(px) = v.strip_suffix("px") {
        return px.trim().parse().ok();
    }
    v.parse().ok()
}

/// Expose the selector matcher so panels can filter CSS rules by selection.
pub(crate) fn selector_matches(nodes: &[NNode], id: usize, selector: &str) -> bool {
    // Inspector filtering has no pointer, so pseudo-classes that need one
    // simply do not match.
    let hover = HashSet::new();
    matches_selector(nodes, id, selector, &hover)
}

fn matches_selector(nodes: &[NNode], id: usize, selector: &str, hover: &HashSet<usize>) -> bool {
    for group in selector_groups(selector) {
        if matches_complex(nodes, id, group, hover) {
            return true;
        }
    }
    false
}

/// Split a selector list on its top-level commas, so `h1, h2, .lead` applies
/// each group independently. Commas inside `:not(…)` or `[data-x="a,b"]` stay
/// part of their group.
fn selector_groups(selector: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    for (i, ch) in selector.char_indices() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => quote = Some(ch),
            '(' | '[' => depth += 1,
            ')' | ']' => depth = (depth - 1).max(0),
            ',' if depth == 0 => {
                out.push(selector[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(selector[start..].trim());
    out
}

/// Break a complex selector into compounds and the combinators between them.
/// Supports descendant space, `>`, `+` and `~`.
fn selector_tokens(selector: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    for ch in selector.chars() {
        if let Some(q) = quote {
            cur.push(ch);
            if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => {
                quote = Some(ch);
                cur.push(ch);
            }
            '(' | '[' => {
                depth += 1;
                cur.push(ch);
            }
            ')' | ']' => {
                depth = (depth - 1).max(0);
                cur.push(ch);
            }
            '>' | '+' | '~' if depth == 0 => {
                if !cur.trim().is_empty() {
                    out.push(cur.trim().to_string());
                    cur.clear();
                }
                out.push(ch.to_string());
            }
            c if c.is_whitespace() && depth == 0 => {
                if !cur.trim().is_empty() {
                    out.push(cur.trim().to_string());
                    cur.clear();
                }
            }
            _ => cur.push(ch),
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out
}

fn matches_complex(nodes: &[NNode], id: usize, selector: &str, hover: &HashSet<usize>) -> bool {
    let selector = selector.trim();
    if selector.is_empty() || selector.starts_with('@') {
        return false;
    }
    let tokens = selector_tokens(selector);
    let mut compounds: Vec<&str> = Vec::new();
    let mut combinators: Vec<char> = Vec::new();
    let mut pending = ' ';
    for token in &tokens {
        if token == ">" || token == "+" || token == "~" {
            pending = token.chars().next().unwrap_or(' ');
        } else {
            if !compounds.is_empty() {
                combinators.push(pending);
                pending = ' ';
            }
            compounds.push(token);
        }
    }
    if compounds.is_empty() || !matches_compound(nodes, id, compounds[compounds.len() - 1], hover) {
        return false;
    }
    let mut current = id;
    for i in (0..compounds.len().saturating_sub(1)).rev() {
        let combinator = combinators.get(i).copied().unwrap_or(' ');
        match combinator {
            '>' => {
                let parent = nodes[current].parent;
                if parent < 0 || !matches_compound(nodes, parent as usize, compounds[i], hover) {
                    return false;
                }
                current = parent as usize;
            }
            '+' => {
                let Some(prev) = previous_element_sibling(nodes, current) else {
                    return false;
                };
                if !matches_compound(nodes, prev, compounds[i], hover) {
                    return false;
                }
                current = prev;
            }
            '~' => {
                let mut found = None;
                for sib in element_siblings(nodes, current) {
                    if sib < current && matches_compound(nodes, sib, compounds[i], hover) {
                        found = Some(sib);
                    }
                }
                let Some(prev) = found else {
                    return false;
                };
                current = prev;
            }
            _ => {
                let mut cur = nodes[current].parent;
                let mut found = false;
                while cur >= 0 {
                    if matches_compound(nodes, cur as usize, compounds[i], hover) {
                        found = true;
                        current = cur as usize;
                        break;
                    }
                    cur = nodes[cur as usize].parent;
                }
                if !found {
                    return false;
                }
            }
        }
    }
    true
}

fn element_siblings(nodes: &[NNode], id: usize) -> Vec<usize> {
    let parent = nodes[id].parent;
    if parent < 0 {
        return vec![id];
    }
    nodes[parent as usize]
        .children
        .iter()
        .copied()
        .filter(|c| nodes[*c].kind == 0)
        .collect()
}

fn previous_element_sibling(nodes: &[NNode], id: usize) -> Option<usize> {
    let siblings = element_siblings(nodes, id);
    let pos = siblings.iter().position(|c| *c == id)?;
    pos.checked_sub(1).map(|p| siblings[p])
}

fn matches_compound(nodes: &[NNode], id: usize, part: &str, hover: &HashSet<usize>) -> bool {
    let node = &nodes[id];
    if node.kind != 0 {
        return false;
    }
    let part = part.trim();
    if part.is_empty() || part == "*" {
        return part == "*";
    }
    // Pseudo-elements have no painted box in this preview.
    if part.contains("::")
        || part.to_ascii_lowercase().contains(":before")
        || part.to_ascii_lowercase().contains(":after")
    {
        return false;
    }
    let bytes = part.as_bytes();
    let mut i = 0usize;
    // Optional type selector at the start.
    if i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'*' || bytes[i] == b'-')
    {
        let start = i;
        while i < bytes.len()
            && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-' || bytes[i] == b'_')
        {
            i += 1;
        }
        let tag = &part[start..i];
        if tag != "*" && !node.tag.eq_ignore_ascii_case(tag) {
            return false;
        }
    }
    while i < bytes.len() {
        match bytes[i] {
            b'#' => {
                i += 1;
                let start = i;
                while i < bytes.len() && is_selector_ident(bytes[i]) {
                    i += 1;
                }
                let want = &part[start..i];
                if want.is_empty() || attr(node, "id").map(|v| v != want).unwrap_or(true) {
                    return false;
                }
            }
            b'.' => {
                i += 1;
                let start = i;
                while i < bytes.len() && is_selector_ident(bytes[i]) {
                    i += 1;
                }
                let want = &part[start..i];
                let classes = attr(node, "class").unwrap_or("");
                if want.is_empty() || !classes.split_whitespace().any(|c| c == want) {
                    return false;
                }
            }
            b'[' => {
                let Some(close) = part[i..].find(']') else {
                    return false;
                };
                let inner = &part[i + 1..i + close];
                if !matches_attribute(nodes, id, inner) {
                    return false;
                }
                i += close + 1;
            }
            b':' => {
                i += 1;
                let start = i;
                while i < bytes.len() && is_selector_ident(bytes[i]) {
                    i += 1;
                }
                let name = part[start..i].to_ascii_lowercase();
                let mut arg = String::new();
                if i < bytes.len() && bytes[i] == b'(' {
                    let Some(close) = part[i..].find(')') else {
                        return false;
                    };
                    arg = part[i + 1..i + close].trim().to_string();
                    i += close + 1;
                }
                if !matches_pseudo(nodes, id, &name, &arg, hover) {
                    return false;
                }
            }
            _ => i += 1,
        }
    }
    true
}

fn is_selector_ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b >= 0x80
}

fn matches_pseudo(
    nodes: &[NNode],
    id: usize,
    name: &str,
    arg: &str,
    hover: &HashSet<usize>,
) -> bool {
    match name {
        // Hover is live: the pointer's element and its ancestors match.
        "hover" => hover.contains(&id),
        "link" | "any-link" => {
            matches!(nodes[id].tag.as_str(), "a" | "area" | "link")
                && attr(&nodes[id], "href").is_some()
        }
        "visited" | "active" | "focus" | "focus-within" | "focus-visible" | "target"
        | "checked" | "disabled" | "enabled" | "required" | "optional" => false,
        "root" => nodes[id].parent < 0,
        "first-child" => element_siblings(nodes, id).first().copied() == Some(id),
        "last-child" => element_siblings(nodes, id).last().copied() == Some(id),
        "only-child" => element_siblings(nodes, id).len() == 1,
        "first-of-type" => {
            element_siblings(nodes, id)
                .into_iter()
                .find(|c| nodes[*c].tag.eq_ignore_ascii_case(&nodes[id].tag))
                == Some(id)
        }
        "last-of-type" => {
            element_siblings(nodes, id)
                .into_iter()
                .filter(|c| nodes[*c].tag.eq_ignore_ascii_case(&nodes[id].tag))
                .last()
                == Some(id)
        }
        "nth-child" | "nth-of-type" => {
            let siblings: Vec<usize> = if name == "nth-of-type" {
                element_siblings(nodes, id)
                    .into_iter()
                    .filter(|c| nodes[*c].tag.eq_ignore_ascii_case(&nodes[id].tag))
                    .collect()
            } else {
                element_siblings(nodes, id)
            };
            let Some(pos) = siblings.iter().position(|c| *c == id) else {
                return false;
            };
            nth_matches(arg, pos + 1)
        }
        "empty" => nodes[id].children.iter().all(|c| {
            let n = &nodes[*c];
            n.kind != 1 || n.text.trim().is_empty()
        }),
        "not" => !selector_groups(arg)
            .iter()
            .any(|group| matches_complex(nodes, id, group, hover)),
        _ => false,
    }
}

fn nth_matches(arg: &str, position: usize) -> bool {
    let arg = arg.trim().to_ascii_lowercase();
    if arg == "odd" {
        return position % 2 == 1;
    }
    if arg == "even" {
        return position % 2 == 0;
    }
    if let Ok(n) = arg.parse::<usize>() {
        return n == position;
    }
    // an+b (2n+1, -n+3, n, 3n)
    let Some(npos) = arg.find('n') else {
        return false;
    };
    let a_raw = arg[..npos].trim();
    let a = if a_raw.is_empty() || a_raw == "+" {
        1
    } else if a_raw == "-" {
        -1
    } else {
        a_raw.parse::<i32>().unwrap_or(0)
    };
    let b = arg[npos + 1..].trim();
    let b = if b.is_empty() {
        0
    } else {
        b.trim_start_matches('+').parse::<i32>().unwrap_or(0)
    };
    if a == 0 {
        return b as usize == position;
    }
    let diff = position as i32 - b;
    diff % a == 0 && diff / a >= 0
}

fn matches_attribute(nodes: &[NNode], id: usize, inner: &str) -> bool {
    let inner = inner.trim();
    if inner.is_empty() {
        return false;
    }
    let (name, rest) = match inner.find(|c: char| c == '=' || c.is_whitespace()) {
        Some(p) => (inner[..p].trim(), inner[p..].trim()),
        None => (inner, ""),
    };
    let Some(value) = attr(&nodes[id], name) else {
        return false;
    };
    if rest.is_empty() {
        return true;
    }
    let (op, raw) = if let Some(r) = rest.strip_prefix("~=") {
        ("~=", r)
    } else if let Some(r) = rest.strip_prefix("|=") {
        ("|=", r)
    } else if let Some(r) = rest.strip_prefix("^=") {
        ("^=", r)
    } else if let Some(r) = rest.strip_prefix("$=") {
        ("$=", r)
    } else if let Some(r) = rest.strip_prefix("*=") {
        ("*=", r)
    } else if let Some(r) = rest.strip_prefix('=') {
        ("=", r)
    } else {
        return false;
    };
    let case_insensitive = raw.trim_end().to_ascii_lowercase().ends_with(" i");
    let mut wanted = raw.trim();
    if case_insensitive {
        wanted = wanted[..wanted.len().saturating_sub(1)].trim();
    }
    let wanted = wanted.trim_matches(|c| c == '"' || c == '\'');
    let (value, wanted) = if case_insensitive {
        (value.to_ascii_lowercase(), wanted.to_ascii_lowercase())
    } else {
        (value.to_string(), wanted.to_string())
    };
    match op {
        "~=" => value.split_whitespace().any(|v| v == wanted),
        "|=" => value == wanted || value.starts_with(&format!("{wanted}-")),
        "^=" => value.starts_with(&wanted),
        "$=" => value.ends_with(&wanted),
        "*=" => value.contains(&wanted),
        _ => value == wanted,
    }
}

/// CSS specificity as ids * 100 + classes/attributes/pseudos * 10 + types.
/// It is approximate for `:not()` but good enough to let `#apDiv1` beat a
/// later `.smallheader` in the same stylesheet.
fn selector_specificity(selector: &str) -> u32 {
    let mut best = 0u32;
    for group in selector_groups(selector) {
        let mut ids = 0u32;
        let mut classes = 0u32;
        let mut tags = 0u32;
        let bytes = group.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            match bytes[i] {
                b'#' => {
                    ids += 1;
                    i += 1;
                    while i < bytes.len() && is_selector_ident(bytes[i]) {
                        i += 1;
                    }
                }
                b'.' | b'[' | b':' => {
                    classes += 1;
                    i += 1;
                    while i < bytes.len() && is_selector_ident(bytes[i]) {
                        i += 1;
                    }
                    if i < bytes.len() && bytes[i] == b'[' {
                        while i < bytes.len() && bytes[i] != b']' {
                            i += 1;
                        }
                    }
                }
                b'*' => i += 1,
                b if b.is_ascii_alphanumeric() || b == b'-' => {
                    let start = i;
                    while i < bytes.len() && is_selector_ident(bytes[i]) {
                        i += 1;
                    }
                    if i == start {
                        i += 1;
                    } else {
                        tags += 1;
                    }
                }
                _ => i += 1,
            }
        }
        best = best.max(ids * 100 + classes * 10 + tags);
    }
    best.max(1)
}

fn ua_defaults(tag: &str) -> Vec<(&'static str, &'static str)> {
    match tag {
        "body" => vec![
            ("margin", "8px"),
            ("color", "#000000"),
            ("font-size", "16px"),
        ],
        "h1" => vec![
            ("display", "block"),
            ("font-size", "2em"),
            ("font-weight", "bold"),
            ("margin", "0.67em 0"),
        ],
        "h2" => vec![
            ("display", "block"),
            ("font-size", "1.5em"),
            ("font-weight", "bold"),
            ("margin", "0.83em 0"),
        ],
        "h3" => vec![
            ("display", "block"),
            ("font-size", "1.17em"),
            ("font-weight", "bold"),
            ("margin", "1em 0"),
        ],
        "p" => vec![("display", "block"), ("margin", "1em 0")],
        "div" => vec![("display", "block")],
        "ul" => vec![
            ("display", "block"),
            ("margin", "1em 0"),
            ("padding-left", "40px"),
        ],
        "li" => vec![("display", "list-item")],
        "a" => vec![("color", "#0645ad"), ("text-decoration", "underline")],
        "b" | "strong" => vec![("font-weight", "bold")],
        "i" | "em" => vec![("font-style", "italic")],
        "span" => vec![],
        _ => vec![],
    }
}

/// True when a margin side resolves to `auto`, including the shorthand
/// (`margin: 0 auto`).  `edges` turns auto into 0 for arithmetic; centring
/// needs to know the keyword is there.
fn margin_is_auto(style: &Style, side: usize) -> bool {
    let names = ["top", "right", "bottom", "left"];
    if let Some(v) = style.get(&format!("margin-{}", names[side])) {
        return v.trim().eq_ignore_ascii_case("auto");
    }
    let Some(v) = style.get("margin") else {
        return false;
    };
    let parts: Vec<&str> = v.split_whitespace().collect();
    let pick = match parts.len() {
        1 => parts[0],
        2 => {
            if side == 1 || side == 3 {
                parts[1]
            } else {
                parts[0]
            }
        }
        3 => match side {
            0 => parts[0],
            1 | 3 => parts[1],
            2 => parts[2],
            _ => return false,
        },
        4 => parts[side],
        _ => return false,
    };
    pick.eq_ignore_ascii_case("auto")
}

fn edges(style: &Style, key: &str) -> [f32; 4] {
    let mut out = [0.0; 4];
    if let Some(v) = style.get(key) {
        let parts: Vec<f32> = v.split_whitespace().map(parse_px).collect();
        match parts.len() {
            1 => out = [parts[0]; 4],
            2 => out = [parts[0], parts[1], parts[0], parts[1]],
            3 => out = [parts[0], parts[1], parts[2], parts[1]],
            4 => out = [parts[0], parts[1], parts[2], parts[3]],
            _ => {}
        }
    }
    let sides = ["top", "right", "bottom", "left"];
    for (i, side) in sides.iter().enumerate() {
        if let Some(v) = style.get(&format!("{key}-{side}")) {
            out[i] = parse_px(v);
        }
    }
    out
}

fn border_edges(style: &Style) -> [f32; 4] {
    let mut out = [0.0; 4];
    if let Some(v) = style.get("border") {
        let w = v.split_whitespace().next().map(parse_px).unwrap_or(0.0);
        out = [w; 4];
    }
    for (i, side) in ["top", "right", "bottom", "left"].iter().enumerate() {
        if let Some(v) = style.get(&format!("border-{side}")) {
            out[i] = v.split_whitespace().next().map(parse_px).unwrap_or(0.0);
        }
    }
    out
}

fn parse_border(style: &Style) -> ([f32; 4], Color32, bool) {
    let mut widths = border_edges(style);
    let mut color = Color32::from_rgb(0x33, 0x33, 0x33);
    let mut dotted = false;
    let mut parse = |v: &str| {
        let mut w = 0.0;
        for part in v.split_whitespace() {
            if let Some(c) = parse_color(part) {
                color = c;
            } else if part == "dotted" || part == "dashed" {
                dotted = true;
            } else {
                w = parse_px(part);
            }
        }
        w
    };
    if let Some(v) = style.get("border") {
        let w = parse(v);
        if widths.iter().all(|x| *x == 0.0) {
            widths = [w; 4];
        }
    }
    for (i, side) in ["top", "right", "bottom", "left"].iter().enumerate() {
        if let Some(v) = style.get(&format!("border-{side}")) {
            widths[i] = parse(v);
        }
    }
    (widths, color, dotted)
}

/// HTML attributes often carry bare pixel numbers ("1025") or percentages.
fn css_attr_len(v: &str) -> String {
    let t = v.trim();
    if t.is_empty() {
        return "0px".to_string();
    }
    let numeric = t
        .trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '%')
        .parse::<f32>();
    if numeric.is_ok() {
        if t.ends_with('%') || t.ends_with("px") || t.ends_with("em") || t.ends_with("rem") {
            t.to_string()
        } else {
            format!("{t}px")
        }
    } else {
        t.to_string()
    }
}

fn parse_px(v: &str) -> f32 {
    parse_len(v, 0.0, 16.0, 1000.0, 800.0).unwrap_or(0.0)
}

/// Resolve a CSS length against the box it belongs to. `base` is the width (or
/// height) used by percentages, `font` the computed font size for `em`, and
/// `vw`/`vh` the page viewport. Returns `None` for `auto`, `none` and keywords.
pub fn parse_len(value: &str, base: f32, font: f32, vw: f32, vh: f32) -> Option<f32> {
    let v = value.trim().to_ascii_lowercase();
    if v.is_empty()
        || v == "auto"
        || v == "none"
        || v == "normal"
        || v == "inherit"
        || v == "initial"
        || v == "unset"
        || v.starts_with("calc(")
        || v.starts_with("clamp(")
        || v.starts_with("min(")
        || v.starts_with("max(")
        || v.starts_with("var(")
    {
        return None;
    }
    if let Some(n) = v.strip_suffix("px") {
        return n.trim().parse().ok();
    }
    if let Some(n) = v.strip_suffix('%') {
        return n.trim().parse::<f32>().ok().map(|n| base * n / 100.0);
    }
    if let Some(n) = v.strip_suffix("vw") {
        return n.trim().parse::<f32>().ok().map(|n| vw * n / 100.0);
    }
    if let Some(n) = v.strip_suffix("vh") {
        return n.trim().parse::<f32>().ok().map(|n| vh * n / 100.0);
    }
    if let Some(n) = v.strip_suffix("rem") {
        return n.trim().parse::<f32>().ok().map(|n| n * 16.0);
    }
    if let Some(n) = v.strip_suffix("em") {
        return n.trim().parse::<f32>().ok().map(|n| n * font);
    }
    v.parse().ok()
}

fn px_of(style: &Style, key: &str) -> Option<f32> {
    style.get(key).and_then(|v| {
        let v = v.trim();
        if v.ends_with("px") || v.parse::<f32>().is_ok() {
            Some(parse_px(v))
        } else {
            None
        }
    })
}

fn parse_color(v: &str) -> Option<Color32> {
    let v = v.trim().to_ascii_lowercase();
    if let Some(hex) = v.strip_prefix('#') {
        let digits: Vec<char> = hex.chars().collect();
        let nyb = |c: char| c.to_digit(16).map(|d| d as u8);
        return match digits.len() {
            3 => Some(Color32::from_rgb(
                nyb(digits[0])? * 17,
                nyb(digits[1])? * 17,
                nyb(digits[2])? * 17,
            )),
            4 => Some(Color32::from_rgba_unmultiplied(
                nyb(digits[0])? * 17,
                nyb(digits[1])? * 17,
                nyb(digits[2])? * 17,
                nyb(digits[3])? * 17,
            )),
            6 => Some(Color32::from_rgb(
                (nyb(digits[0])? << 4) | nyb(digits[1])?,
                (nyb(digits[2])? << 4) | nyb(digits[3])?,
                (nyb(digits[4])? << 4) | nyb(digits[5])?,
            )),
            8 => Some(Color32::from_rgba_unmultiplied(
                (nyb(digits[0])? << 4) | nyb(digits[1])?,
                (nyb(digits[2])? << 4) | nyb(digits[3])?,
                (nyb(digits[4])? << 4) | nyb(digits[5])?,
                (nyb(digits[6])? << 4) | nyb(digits[7])?,
            )),
            _ => None,
        };
    }
    if v.starts_with("rgb") {
        let inner = v.split_once('(')?.1.split_once(')')?.0;
        let parts: Vec<f32> = inner
            .split(',')
            .filter_map(|p| p.trim().parse::<f32>().ok())
            .collect();
        if parts.len() >= 3 {
            let a = parts.get(3).copied().unwrap_or(1.0);
            return Some(Color32::from_rgba_unmultiplied(
                parts[0] as u8,
                parts[1] as u8,
                parts[2] as u8,
                (a * 255.0) as u8,
            ));
        }
    }
    match v.as_str() {
        "white" => Some(Color32::WHITE),
        "black" => Some(Color32::BLACK),
        "transparent" => Some(Color32::TRANSPARENT),
        "red" => Some(Color32::from_rgb(255, 0, 0)),
        "green" => Some(Color32::from_rgb(0, 128, 0)),
        "blue" => Some(Color32::from_rgb(0, 0, 255)),
        _ => None,
    }
}

fn parse_text_shadow(value: &str, scale: f32) -> Option<(f32, f32, Color32)> {
    let mut nums = Vec::new();
    let mut color = Color32::from_black_alpha(70);
    for part in split_css_tokens(value) {
        if let Some(c) = parse_color(part) {
            color = c;
        } else if let Some(n) = parse_len(part, 0.0, 16.0, 1000.0, 800.0) {
            nums.push(n);
        }
    }
    if nums.len() >= 2 {
        Some((nums[0] * scale, nums[1] * scale, color))
    } else {
        None
    }
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(
        l(a.r(), b.r()),
        l(a.g(), b.g()),
        l(a.b(), b.b()),
        l(a.a(), b.a()),
    )
}

fn color_along(stops: &[(f32, Color32)], t: f32) -> Color32 {
    if stops.is_empty() {
        return Color32::TRANSPARENT;
    }
    if t <= stops[0].0 {
        return stops[0].1;
    }
    for pair in stops.windows(2) {
        let (p0, c0) = pair[0];
        let (p1, c1) = pair[1];
        if t <= p1 {
            let k = if (p1 - p0).abs() < 1e-6 {
                0.0
            } else {
                (t - p0) / (p1 - p0)
            };
            return lerp_color(c0, c1, k);
        }
    }
    stops[stops.len() - 1].1
}

/// Parse a `linear-gradient(...)` into a direction and colour stops.
fn parse_linear_gradient(value: &str) -> Option<((f32, f32), Vec<(f32, Color32)>)> {
    let lower = value.to_ascii_lowercase();
    let start = lower.find("linear-gradient(")?;
    let open = start + "linear-gradient".len();
    let close = open + matching_paren(&value[open..])?;
    let inner = &value[open + 1..close];
    let parts = split_top_comma(inner);
    if parts.is_empty() {
        return None;
    }
    let mut dir = (0.0f32, 1.0f32);
    let mut index = 0usize;
    let first = parts[0].trim().to_ascii_lowercase();
    if first.ends_with("deg") {
        let deg: f32 = first.trim_end_matches("deg").trim().parse().ok()?;
        let rad = deg.to_radians();
        dir = (rad.sin(), -rad.cos());
        index = 1;
    } else if first.starts_with("to ") {
        let words: Vec<&str> = first.split_whitespace().collect();
        let mut dx = 0.0f32;
        let mut dy = 0.0f32;
        for word in words {
            match word {
                "left" => dx = -1.0,
                "right" => dx = 1.0,
                "top" => dy = -1.0,
                "bottom" => dy = 1.0,
                _ => {}
            }
        }
        if dx == 0.0 && dy == 0.0 {
            dy = 1.0;
        }
        dir = (dx, dy);
        index = 1;
    }
    let len = (dir.0 * dir.0 + dir.1 * dir.1).sqrt().max(1e-6);
    dir = (dir.0 / len, dir.1 / len);
    let mut stops: Vec<(f32, Option<Color32>)> = Vec::new();
    for part in parts.iter().skip(index) {
        let tokens = split_css_tokens(part);
        let mut color = None;
        let mut pos = None;
        for token in tokens {
            if let Some(c) = parse_color(token) {
                color = Some(c);
            } else if let Some(p) = parse_len(token, 100.0, 16.0, 1000.0, 800.0) {
                pos = Some((p / 100.0).clamp(0.0, 1.0));
            }
        }
        if let Some(c) = color {
            stops.push((pos.unwrap_or(-1.0), Some(c)));
        }
    }
    if stops.len() < 2 {
        return None;
    }
    // Fill in missing positions evenly, leaving the first at 0 and last at 1.
    let n = stops.len();
    for (i, (p, _)) in stops.iter_mut().enumerate() {
        if *p < 0.0 {
            *p = i as f32 / (n - 1) as f32;
        }
    }
    let mut out: Vec<(f32, Color32)> = stops
        .into_iter()
        .filter_map(|(p, c)| c.map(|c| (p, c)))
        .collect();
    out.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    Some((dir, out))
}

fn parse_border_radius(style: &Style, rect: Rect) -> f32 {
    let Some(raw) = style.get("border-radius") else {
        return 0.0;
    };
    let first = split_css_tokens(raw).first().copied().unwrap_or(raw);
    if let Some(v) = first.trim().strip_suffix('%') {
        let pct: f32 = v.trim().parse().unwrap_or(0.0);
        return rect.width().min(rect.height()) * pct / 100.0;
    }
    parse_px(first)
}

fn apply_opacity(color: Color32, style: &Style) -> Color32 {
    let opacity = style
        .get("opacity")
        .and_then(|v| v.parse::<f32>().ok())
        .unwrap_or(1.0)
        .clamp(0.0, 1.0);
    if opacity >= 0.999 {
        return color;
    }
    Color32::from_rgba_unmultiplied(
        color.r(),
        color.g(),
        color.b(),
        (color.a() as f32 * opacity) as u8,
    )
}

fn intersect(a: Rect, b: Rect) -> Rect {
    Rect::from_min_max(
        Pos2::new(a.left().max(b.left()), a.top().max(b.top())),
        Pos2::new(a.right().min(b.right()), a.bottom().min(b.bottom())),
    )
}

/// Split a style attribute at the top level (paren/quote aware), the same
/// trick the engine uses so `url(data:...;base64,...)` survives.
fn split_decls(style: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut cur = String::new();
    for ch in style.chars() {
        if quote == Some(ch) {
            cur.push(ch);
            quote = None;
            continue;
        }
        match ch {
            '"' | '\'' if quote.is_none() => {
                quote = Some(ch);
                cur.push(ch);
            }
            '(' => {
                depth += 1;
                cur.push(ch);
            }
            ')' => {
                depth = (depth - 1).max(0);
                cur.push(ch);
            }
            ';' if depth == 0 && quote.is_none() => out.push(std::mem::take(&mut cur)),
            _ => cur.push(ch),
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur);
    }
    out
}

/// Read the stylesheets a page links with `<link rel="stylesheet">`. Browsers
/// apply these on top of the document, so the preview must too — sliced
/// layouts typically keep their slice geometry and background images in one.
/// Returns the concatenated CSS text and the folders the files live in (CSS
/// url() references resolve relative to the stylesheet, not the document).
static LINKED_MEMO: OnceLock<Mutex<Option<(u64, (String, Vec<PathBuf>))>>> = OnceLock::new();

/// Cached form of [`linked_stylesheets`]. The live view is repainted many times
/// per second; linked `.css` files are read only when the page, the workspace or
/// the cache generation changes (save/rescan), never on every keystroke.
pub(crate) fn linked_stylesheets_cached(
    html: &str,
    doc_path: Option<&Path>,
    root: &Path,
    generation: u64,
) -> (String, Vec<PathBuf>) {
    let mut hasher = DefaultHasher::new();
    html.hash(&mut hasher);
    doc_path.hash(&mut hasher);
    root.hash(&mut hasher);
    generation.hash(&mut hasher);
    let key = hasher.finish();

    let memo = LINKED_MEMO.get_or_init(|| Mutex::new(None));
    if let Ok(slot) = memo.lock() {
        if let Some((cached_key, value)) = slot.as_ref() {
            if *cached_key == key {
                return value.clone();
            }
        }
    }
    let value = linked_stylesheets(html, doc_path, root);
    if let Ok(mut slot) = memo.lock() {
        *slot = Some((key, value.clone()));
    }
    value
}

pub(crate) fn linked_stylesheets(
    html: &str,
    doc_path: Option<&Path>,
    root: &Path,
) -> (String, Vec<PathBuf>) {
    let mut out = String::new();
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut seen: Vec<PathBuf> = Vec::new();
    let lower = html.to_ascii_lowercase();
    let mut from = 0usize;
    while let Some(p) = lower[from..].find("<link") {
        let tag_start = from + p;
        let Some(gt) = lower[tag_start..].find('>') else {
            break;
        };
        let tag = &html[tag_start..tag_start + gt + 1];
        let tag_lower = &lower[tag_start..tag_start + gt + 1];
        let is_css = tag_lower.contains("stylesheet") || tag_lower.contains(".css");
        let href = attr_value(tag, "href");
        if is_css {
            if let Some(href) = href {
                let cleaned = url_decode(href.split(['?', '#']).next().unwrap_or("").trim());
                let lowered = cleaned.to_ascii_lowercase();
                if !cleaned.is_empty()
                    && !lowered.starts_with("http:")
                    && !lowered.starts_with("https:")
                    && !lowered.starts_with("//")
                    && !lowered.starts_with("data:")
                {
                    if let Some(found) = resolve_local_asset(&cleaned, doc_path, root) {
                        append_css_file(&found, &mut seen, &mut out, &mut dirs);
                    }
                }
            }
        }
        from = tag_start + gt + 1;
    }

    // Stylesheets can also arrive through `@import url("…")` inside a
    // <style> block, which is how the Silverlake Wine slices keep their
    // typography. Read those files too and prepend them, matching the order a
    // browser applies (imports first, then the document's own rules).
    let mut style_from = 0usize;
    while let Some(p) = lower[style_from..].find("<style") {
        let style_start = style_from + p;
        let Some(gt) = lower[style_start..].find('>') else {
            break;
        };
        let body_start = style_start + gt + 1;
        let Some(close) = lower[body_start..].find("</style>") else {
            break;
        };
        let body = &html[body_start..body_start + close];
        let mut at = 0usize;
        let body_lower = body.to_ascii_lowercase();
        while let Some(ip) = body_lower[at..].find("@import") {
            let mut cursor = at + ip + "@import".len();
            while body_lower
                .as_bytes()
                .get(cursor)
                .is_some_and(u8::is_ascii_whitespace)
            {
                cursor += 1;
            }
            let rest = &body[cursor..];
            let rest_trim = rest.trim_start();
            cursor += rest.len() - rest_trim.len();
            let (reference, consumed) = if let Some(after) = rest_trim.strip_prefix("url(") {
                let inner = after.split(')').next().unwrap_or("");
                let clean = inner.trim().trim_matches(['"', '\'']).trim();
                (
                    clean.to_string(),
                    after.find(')').unwrap_or(after.len()) + 1,
                )
            } else if let Some(stripped) = rest_trim.strip_prefix('"') {
                let end = stripped.find('"').unwrap_or(stripped.len());
                (stripped[..end].to_string(), end + 2)
            } else if let Some(stripped) = rest_trim.strip_prefix('\'') {
                let end = stripped.find('\'').unwrap_or(stripped.len());
                (stripped[..end].to_string(), end + 2)
            } else {
                ("".to_string(), 1)
            };
            if !reference.is_empty() {
                let cleaned = url_decode(reference.split(['?', '#']).next().unwrap_or("").trim());
                if let Some(found) = resolve_local_asset(&cleaned, doc_path, root) {
                    append_css_file(&found, &mut seen, &mut out, &mut dirs);
                }
            }
            at = cursor + consumed;
            if at >= body.len() {
                break;
            }
        }
        style_from = body_start + close + 8;
    }
    (out, dirs)
}

/// Turn a relative, absolute or file:// stylesheet reference into a local file.
fn resolve_local_asset(cleaned: &str, doc_path: Option<&Path>, root: &Path) -> Option<PathBuf> {
    if let Some(p) = file_url_to_path(cleaned) {
        return p.is_file().then_some(p);
    }
    let sep = std::path::MAIN_SEPARATOR_STR;
    let rel = PathBuf::from(
        cleaned
            .trim_start_matches(['/', '\\'])
            .replace(['/', '\\'], sep),
    );
    let mut candidates: Vec<PathBuf> = Vec::new();
    if PathBuf::from(cleaned).is_absolute() {
        candidates.push(PathBuf::from(cleaned.replace(['/', '\\'], sep)));
    } else {
        if let Some(dir) = doc_path.and_then(|p| p.parent()) {
            candidates.push(dir.join(&rel));
        }
        candidates.push(root.join(&rel));
    }
    candidates.into_iter().find(|c| c.is_file())
}

fn append_css_file(
    found: &Path,
    seen: &mut Vec<PathBuf>,
    out: &mut String,
    dirs: &mut Vec<PathBuf>,
) {
    if seen.iter().any(|s| s == found) {
        return;
    }
    seen.push(found.to_path_buf());
    if let Some(dir) = found.parent() {
        let dir = dir.to_path_buf();
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    let Ok(text) = std::fs::read_to_string(found) else {
        return;
    };
    // A sheet can pull in more sheets with @import. In a browser those rules
    // behave as if written at the top of the importing file, so follow them
    // first and resolve each reference beside the importing stylesheet.
    for reference in css_imports(&text) {
        let cleaned = url_decode(reference.split(['?', '#']).next().unwrap_or("").trim());
        let lowered = cleaned.to_ascii_lowercase();
        if cleaned.is_empty()
            || lowered.starts_with("http:")
            || lowered.starts_with("https:")
            || lowered.starts_with("//")
            || lowered.starts_with("data:")
        {
            continue;
        }
        let base = found.parent().unwrap_or(Path::new(""));
        let sep = std::path::MAIN_SEPARATOR_STR;
        let rel = PathBuf::from(
            cleaned
                .trim_start_matches(['/', '\\'])
                .replace(['/', '\\'], sep),
        );
        let candidate = if PathBuf::from(&cleaned).is_absolute() {
            PathBuf::from(cleaned.replace(['/', '\\'], sep))
        } else {
            base.join(&rel)
        };
        if candidate.is_file() {
            append_css_file(&candidate, seen, out, dirs);
        }
    }
    out.push_str(&text);
    out.push('\n');
}

/// Every `@import` target inside a stylesheet, in source order.
fn css_imports(css: &str) -> Vec<String> {
    let lower = css.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut from = 0usize;
    while let Some(p) = lower[from..].find("@import") {
        let mut at = from + p + "@import".len();
        let rest = &css[at..];
        let trimmed = rest.trim_start();
        at += rest.len() - trimmed.len();
        let value = if let Some(after) = trimmed.strip_prefix("url(") {
            after
                .split(')')
                .next()
                .unwrap_or("")
                .trim()
                .trim_matches(['"', '\''])
                .trim()
                .to_string()
        } else if trimmed.starts_with('"') || trimmed.starts_with('\'') {
            let quote = trimmed.chars().next().unwrap_or('"');
            trimmed[1..]
                .split(quote)
                .next()
                .unwrap_or("")
                .trim()
                .to_string()
        } else {
            String::new()
        };
        if !value.is_empty() {
            out.push(value);
        }
        from = at + 1;
    }
    out
}

/// Pull an attribute's value out of a raw tag string, quote-aware.
fn attr_value(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0usize;
    while let Some(p) = lower[from..].find(&name.to_ascii_lowercase()) {
        let at = from + p;
        // Guard against matching inside another attribute name.
        let before = lower[..at].chars().next_back();
        if before
            .map(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            .unwrap_or(false)
        {
            from = at + name.len();
            continue;
        }
        let rest = tag[at + name.len()..].trim_start();
        let rest = rest.strip_prefix('=')?.trim_start();
        let mut chars = rest.chars();
        let quote = chars.next()?;
        if quote == '"' || quote == '\'' {
            let end = rest[1..].find(quote)?;
            return Some(rest[1..1 + end].to_string());
        }
        // Unquoted value: up to whitespace or '>'.
        let end = rest
            .find([' ', '\t', '\r', '\n', '>'])
            .unwrap_or(rest.len());
        return Some(rest[..end].to_string());
    }
    None
}

fn background_url(style: &Style) -> Option<String> {
    for key in ["background-image", "background"] {
        if let Some(v) = style.get(key) {
            if let Some(start) = v.find("url(") {
                let rest = &v[start + 4..];
                let inner = rest.split(')').next().unwrap_or("");
                let cleaned = inner.trim().trim_matches(|c| c == '"' || c == '\'').trim();
                if !cleaned.is_empty() {
                    return Some(cleaned.to_string());
                }
            }
        }
    }
    None
}

/// Percent-decode a URL path (e.g. "my%20image.png" → "my image.png").
fn url_decode(s: &str) -> String {
    if !s.contains('%') {
        return s.to_string();
    }
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 <= bytes.len() - 1 {
            // bounds: i + 2 must be a valid index
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            match (hi, lo) {
                (Some(hi), Some(lo)) => {
                    out.push((hi * 16 + lo) as u8);
                    i += 3;
                    continue;
                }
                _ => {}
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Turn a file:// URL into a local path. Handles drive-letter paths
/// (file:///C:/…), localhost hosts and percent-escapes.
fn file_url_to_path(s: &str) -> Option<PathBuf> {
    let lower = s.get(..7)?.to_ascii_lowercase();
    if lower != "file://" {
        return None;
    }
    let rest = &s[7..];
    let rest = rest
        .strip_prefix("localhost/")
        .or_else(|| rest.strip_prefix("LOCALHOST/"))
        .unwrap_or(rest);
    let sep = std::path::MAIN_SEPARATOR_STR;
    let decoded = url_decode(rest).replace(['/', '\\'], sep);
    if sep == "\\" {
        // Windows: file:///C:/a/b.png → /C:/a/b.png → C:\a\b.png
        let d = decoded.trim_start_matches('\\');
        if d.len() >= 2 && d.as_bytes()[1] == b':' {
            Some(PathBuf::from(d))
        } else {
            Some(PathBuf::from(format!("\\{d}")))
        }
    } else {
        // Unix: file:///home/a/b.png → /home/a/b.png
        Some(PathBuf::from(decoded))
    }
}

/// Build the candidate locations for an image reference, in order:
/// the open document's folder (HTML semantics), then the site root,
/// then the path as-is (absolute filesystem paths).
fn image_candidates(bases: &[PathBuf], rel: &str) -> Vec<PathBuf> {
    let decoded = url_decode(rel);
    let sep = std::path::MAIN_SEPARATOR_STR;
    let sep_joined = PathBuf::from(decoded.replace(['/', '\\'], sep));
    if sep_joined.is_absolute() {
        // Absolute filesystem path ("C:\site\images\a.png" or "\\server\share\a.png",
        // or "/usr/share/x.png" on unix).
        return vec![sep_joined];
    }
    let stripped = decoded.trim_start_matches(['/', '\\']);
    let rel_path = PathBuf::from(stripped.replace(['/', '\\'], sep));
    let mut out: Vec<PathBuf> = Vec::new();
    for base in bases {
        let cand = base.join(&rel_path);
        if !out.contains(&cand) {
            out.push(cand);
        }
    }
    if decoded.starts_with(['/', '\\']) {
        // A leading separator may also mean a filesystem-absolute path.
        if !out.contains(&sep_joined) {
            out.push(sep_joined);
        }
    }
    out
}

/// Resolve, decode and cache an image referenced by the page. Remote URLs are
/// left alone (the native preview reads local files only); file:// and absolute
/// paths are used as-is; everything else resolves against the document folder
/// and then the site root; missing files degrade to a quiet placeholder.
fn load_texture(
    ctx: &egui::Context,
    bases: &[PathBuf],
    textures: &mut HashMap<String, Option<TextureHandle>>,
    src: &str,
) -> Option<TextureHandle> {
    let cleaned = src
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .trim()
        .to_string();
    let lower = cleaned.to_ascii_lowercase();
    if cleaned.is_empty()
        || lower.starts_with("http:")
        || lower.starts_with("https:")
        || lower.starts_with("data:")
        || lower.starts_with("ftp:")
        || lower.starts_with("//")
    {
        return None;
    }
    let path = if let Some(p) = file_url_to_path(&cleaned) {
        p
    } else {
        let candidates = image_candidates(bases, &cleaned);
        candidates
            .iter()
            .find(|c| c.is_file())
            .cloned()
            .or_else(|| candidates.into_iter().next())?
    };
    let mtime = std::fs::metadata(&path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let key = format!("{}|{}", path.display(), mtime);
    if let Some(hit) = textures.get(&key) {
        return hit.clone();
    }
    let loaded = std::fs::read(&path).ok().and_then(|bytes| {
        let image = image::load_from_memory(&bytes).ok()?.to_rgba8();
        let size = [image.width() as usize, image.height() as usize];
        let color = egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
        Some(ctx.load_texture(
            format!("dw-image-{}", textures.len()),
            color,
            TextureOptions::LINEAR,
        ))
    });
    // Only successful decodes are cached; a missing file is retried next
    // frame instead of being remembered as "broken" forever.
    if loaded.is_some() {
        textures.insert(key, loaded.clone());
    }
    loaded
}

/// Fit an image into a box using CSS object-fit / background-size semantics.
fn fit_rect(container: Rect, image: Vec2, mode: &str) -> Rect {
    if image.x <= 0.0 || image.y <= 0.0 {
        return container;
    }
    match mode.trim().to_ascii_lowercase().as_str() {
        "fill" => container,
        "contain" => {
            let s = (container.width() / image.x).min(container.height() / image.y);
            Rect::from_center_size(container.center(), image * s)
        }
        _ => {
            let s = (container.width() / image.x).max(container.height() / image.y);
            Rect::from_center_size(container.center(), image * s)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pseudo_selectors_tokenise_without_hanging() {
        // Regression: a stylesheet that opened with `:root` looped forever in
        // the CSS tokeniser, which froze the whole window when a .css file was
        // opened or a full page with a <style> block was pasted.
        for css in [
            ":root{--ink:#222;--paper:#f7f7f2}",
            "a:hover{color:#b5573a}",
            "::before{content:\"\"}",
            ":root{--a:1}\n:root{--b:2}\n.x:focus-visible{outline:1px solid red}",
            "@media (max-width:720px){:root{--a:2}body{margin:0}}",
            "a{color:red}\n:\n{}",
            ":",
            "a:",
        ] {
            let tokens = dw_engine::api_tokens(css, 1);
            assert!(!tokens.is_empty(), "CSS should always tokenise: {css:?}");
        }
    }

    #[test]
    fn pasted_page_with_inline_css_keeps_layout_model() {
        let html = "<!DOCTYPE html>\n<html><head><style>\n:root{--ink:#222}\nbody{margin:0;font-family:Georgia}\n.hero{display:flex;padding:40px}\n</style></head>\n<body><div class=\"hero\"><h1>Title</h1><p>Body copy</p></div></body></html>";
        let tokens = dw_engine::api_tokens(html, 0);
        assert!(tokens.iter().any(|t| t.kind == "tag"));
        assert!(
            tokens.iter().any(|t| t.kind == "prop"),
            "inline CSS is coloured"
        );
        let (nodes, errors) = api_dom(html);
        assert!(errors.is_empty());
        assert!(
            nodes
                .iter()
                .any(|n| n.tag == "div" && attr(n, "class") == Some("hero"))
        );
        assert!(nodes.iter().any(|n| n.tag == "h1"));
    }

    #[test]
    fn php_blocks_stay_opaque_while_html_renders() {
        let html = r#"<?php session_start(); ?>
<html><head><title><?= $page_title ?></title></head>
<body><div id="box">Hello</div><?php echo "<span>server only</span>"; ?><p>After</p></body></html>"#;
        let (nodes, _) = api_dom(html);
        assert!(
            nodes.iter().any(|n| n.tag == "#php"),
            "PHP blocks stay in the tree"
        );
        assert!(
            nodes
                .iter()
                .any(|n| n.tag == "div" && attr(n, "id") == Some("box"))
        );
        assert!(nodes.iter().any(|n| n.tag == "p"));
        assert!(
            !nodes.iter().any(|n| n.tag == "span"),
            "markup printed by PHP must not become a live element"
        );
        // The block carries the real byte span, so a click can select it in code.
        let block = nodes.iter().find(|n| n.tag == "#php").unwrap();
        assert_eq!(
            &html[block.start..block.end]
                .chars()
                .take(5)
                .collect::<String>(),
            "<?php"
        );
    }

    #[test]
    fn malformed_php_never_panics() {
        for sample in [
            "<html><body><p>before</p><?php echo 'never closed';",
            "<html><body><?php if ($x) { ?>",
            "<html><body><?= $name ?></body></html>",
            "<html><body><a href=\"<?php echo $url; ?>\">link</a></body></html>",
            "<html><body><?php $x = '?>'; ?><h2>after</h2></body></html>",
            "<html><body><?php echo \"<div>\"; ?><p>tail</p></body></html>",
            "<?php\n// only server code\n",
        ] {
            let (nodes, _) = api_dom(sample);
            assert!(!nodes.is_empty(), "a page model should still exist");
        }
    }

    #[test]
    fn fits_images_to_their_boxes() {
        let c = Rect::from_min_size(Pos2::ZERO, vec2(100.0, 50.0));
        assert_eq!(fit_rect(c, vec2(10.0, 10.0), "fill"), c);
        let contain = fit_rect(c, vec2(10.0, 10.0), "contain");
        assert!((contain.width() - 50.0).abs() < 0.01);
        assert!((contain.height() - 50.0).abs() < 0.01);
        let cover = fit_rect(c, vec2(10.0, 10.0), "cover");
        assert!((cover.width() - 100.0).abs() < 0.01);
        assert!((cover.height() - 100.0).abs() < 0.01);
    }

    #[test]
    fn reads_background_image_urls() {
        let mut style = Style::default();
        style.set("background", "#fff url(\"Assets/hero.png\") no-repeat");
        assert_eq!(background_url(&style).as_deref(), Some("Assets/hero.png"));
    }

    #[test]
    fn loads_and_caches_png_textures() {
        let dir = std::env::temp_dir().join("dw-preview-texture-test");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("dot.png");
        image::RgbaImage::from_pixel(4, 4, image::Rgba([255, 0, 0, 255]))
            .save(&path)
            .unwrap();
        let ctx = egui::Context::default();
        let bases = vec![dir.clone()];
        let mut cache = HashMap::new();
        assert!(load_texture(&ctx, &bases, &mut cache, "dot.png").is_some());
        assert_eq!(cache.len(), 1);
        // The second read hits the cache instead of decoding again.
        assert!(load_texture(&ctx, &bases, &mut cache, "dot.png").is_some());
        assert_eq!(cache.len(), 1);
        // Remote pictures are not fetched by the native preview.
        assert!(load_texture(&ctx, &bases, &mut cache, "https://example.com/x.png").is_none());
    }

    #[test]
    fn resolves_images_document_relative_then_root() {
        let base = std::env::temp_dir().join("dw-preview-candidates-test");
        let nested = base.join("nested").join("sub");
        let root = base.join("site");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::create_dir_all(&root).unwrap();
        // Image lives in the site root; the document is one level deeper.
        std::fs::write(root.join("rooted.png"), b"png").unwrap();
        // Image lives next to the document.
        std::fs::write(nested.join("local.png"), b"png").unwrap();
        let bases = vec![nested.clone(), root.clone()];
        let doc = image_candidates(&bases, "rooted.png");
        assert_eq!(doc[0], nested.join("rooted.png"));
        assert_eq!(doc[1], root.join("rooted.png"));
        assert!(
            image_candidates(&bases, "rooted.png")
                .iter()
                .any(|p| p.is_file())
        );
        assert_eq!(
            image_candidates(&bases, "local.png")[0],
            nested.join("local.png")
        );
        // Parent-relative references escape upward correctly.
        assert_eq!(
            image_candidates(&bases, "../local.png")[0],
            nested.join("..").join("local.png")
        );
        // Percent-escapes are handled.
        assert_eq!(url_decode("my%20pic.png"), "my pic.png");
        assert_eq!(
            image_candidates(&bases, "my%20pic.png")[0],
            nested.join("my pic.png")
        );
        // file:// URLs become ordinary paths.
        let file_url = format!(
            "file:///{}",
            root.join("a.png").display().to_string().replace('\\', "/")
        );
        let p = file_url_to_path(&file_url).expect("file url should parse");
        assert!(p.ends_with("a.png"));
        // Absolute Windows paths are kept as-is.
        let abs = image_candidates(&bases, &root.join("rooted.png").display().to_string());
        assert_eq!(abs.len(), 1);
    }

    #[test]
    fn reads_dreamweaver_rollover_pairs() {
        let html = r##"<html><body onload="MM_preloadImages('images/pic-over.gif')">
            <a href="#" onmouseover="MM_swapImage('pic','','images/pic-over.gif',1)" onmouseout="MM_swapImgRestore()"><img id="pic" src="images/pic.gif" width="10" height="10"></a>
            <img id="dot" src="images/dot.gif" onmouseover="MM_swapImgOver('dot','images/dot-over.png')">
            <img id="self" src="images/self.gif" onmouseover="this.src='images/self-over.jpg'">
        </body></html>"##;
        let (nodes, _) = api_dom(html);
        let (pairs, preloads) = parse_rollovers(&nodes);
        let by_id = |want: &str| {
            nodes
                .iter()
                .position(|n| n.kind == 0 && attr(n, "id") == Some(want))
                .unwrap()
        };
        let pic = by_id("pic");
        let pair = pairs.get(&pic).expect("picture should have an over state");
        assert_eq!(pair.0, "images/pic-over.gif");
        // The enclosing link is the hover trigger, not the picture itself.
        assert_eq!(nodes[pair.1].tag, "a");
        assert_eq!(
            pairs.get(&by_id("dot")).map(|p| p.0.as_str()),
            Some("images/dot-over.png")
        );
        assert_eq!(
            pairs.get(&by_id("self")).map(|p| p.0.as_str()),
            Some("images/self-over.jpg")
        );
        assert_eq!(preloads, vec!["images/pic-over.gif".to_string()]);

        let chain = hover_chain_for(&nodes, Some(pic));
        assert!(chain.contains(&pic));
        assert!(chain.contains(&pair.1));
    }
}
