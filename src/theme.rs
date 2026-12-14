//! Dark authoring theme for the native WebCraft workspace.
//!
//! The window is drawn without native decorations, so every surface here is
//! painted by egui itself: chrome, panels, gutters, tabs and the status bar.

use std::sync::{Arc, Mutex};

use egui::{
    Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Rect, Stroke,
    TextStyle, Vec2,
};

// The workspace keeps the reference's neutral dark scheme, with a slightly
// cooler cast and a little more separation between layers. Depth is built from
// three things rather than from colour alone: a light top edge where a surface
// catches light, a dark seam below it, and a soft shadow where it lifts off the
// layer underneath.

pub const CHROME: Color32 = Color32::from_rgb(0x36, 0x38, 0x3d);
pub const CHROME_DARK: Color32 = Color32::from_rgb(0x2c, 0x2e, 0x33);
pub const PANEL: Color32 = Color32::from_rgb(0x2f, 0x31, 0x36);
pub const PANEL_ALT: Color32 = Color32::from_rgb(0x28, 0x2a, 0x2e);
pub const TAB_BAR: Color32 = Color32::from_rgb(0x24, 0x26, 0x2a);
pub const TAB_ACTIVE: Color32 = Color32::from_rgb(0x34, 0x36, 0x3b);
pub const CODE_BG: Color32 = Color32::from_rgb(0x1c, 0x1e, 0x21);
pub const CODE_GUTTER: Color32 = Color32::from_rgb(0x23, 0x25, 0x29);
pub const BORDER: Color32 = Color32::from_rgb(0x17, 0x18, 0x1b);
pub const BORDER_SOFT: Color32 = Color32::from_rgb(0x4b, 0x4f, 0x57);
pub const TEXT: Color32 = Color32::from_rgb(0xd6, 0xd9, 0xde);
pub const TEXT_DIM: Color32 = Color32::from_rgb(0x94, 0x99, 0xa2);
pub const TEXT_FAINT: Color32 = Color32::from_rgb(0x6e, 0x74, 0x80);
pub const ACCENT: Color32 = Color32::from_rgb(0x4b, 0x8f, 0xce);
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(0x2d, 0x4f, 0x6d);
pub const SELECT_ROW: Color32 = Color32::from_rgb(0x31, 0x5a, 0x7d);
/// Translucent wash painted behind the source range of the selected element.
pub const CODE_HIGHLIGHT: Color32 = Color32::from_rgba_premultiplied(0x24, 0x55, 0x86, 0xaa);
/// Muted version of the same wash used for the line-number gutter.
pub const CODE_HIGHLIGHT_GUTTER: Color32 = Color32::from_rgba_premultiplied(0x12, 0x22, 0x30, 0x66);
pub const HOVER_ROW: Color32 = Color32::from_rgb(0x3d, 0x40, 0x46);
pub const PREVIEW_BACKDROP: Color32 = Color32::from_rgb(0xc9, 0xc9, 0xc9);
pub const WELCOME_BG: Color32 = Color32::from_rgb(0x1b, 0x1d, 0x20);
pub const WELCOME_PANEL: Color32 = Color32::from_rgb(0x21, 0x23, 0x27);
pub const WELCOME_SIDE: Color32 = Color32::from_rgb(0x17, 0x18, 0x1b);
pub const WELCOME_LINE: Color32 = Color32::from_rgb(0x33, 0x36, 0x3c);

/// The pale line along the top of a raised surface.
pub const EDGE_LIGHT: Color32 = Color32::from_rgb(0x4e, 0x52, 0x5a);
/// The dark seam tucked under a raised surface.
pub const EDGE_DARK: Color32 = Color32::from_rgb(0x14, 0x15, 0x18);

/// A soft drop shadow used under cards, chips and popovers.
pub fn cast_shadow(p: &egui::Painter, rect: Rect, radius: u8, offset_y: i8, blur: u8, alpha: u8) {
    if !rect.is_positive() {
        return;
    }
    let shadow = egui::epaint::Shadow {
        offset: [0, offset_y],
        blur,
        spread: 0,
        color: Color32::from_black_alpha(alpha),
    };
    p.add(shadow.as_shape(rect, CornerRadius::same(radius)));
}

/// The standard modal frame: a slightly rounded chrome body with a crisp
/// lighter rim, sitting on the shadow configured in [`apply`].
pub fn dialog_frame(ctx: &Context) -> egui::Frame {
    egui::Frame::window(&ctx.global_style())
        .fill(CHROME)
        .stroke(Stroke::new(1.0, BORDER_SOFT))
        .corner_radius(CornerRadius::same(7))
        .inner_margin(egui::Margin::same(0))
}

/// Paint a vertical gradient. Square bars use the full mesh; rounded surfaces
/// get a thin ring of their base colour so the corners stay clean.
pub fn vgrad(p: &egui::Painter, rect: Rect, top: Color32, bottom: Color32) {
    if !rect.is_positive() {
        return;
    }
    use egui::epaint::Mesh;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(2, 1, 3);
    p.add(egui::Shape::mesh(mesh));
}

/// A raised rounded surface: shadow, body, border, and a one-pixel highlight
/// along the top that makes the surface catch the light.
pub fn raised(
    p: &egui::Painter,
    rect: Rect,
    radius: u8,
    fill: Color32,
    border: Color32,
    shadow_alpha: u8,
) {
    if !rect.is_positive() {
        return;
    }
    cast_shadow(p, rect, radius, 2, 10, shadow_alpha);
    p.rect_filled(rect, CornerRadius::same(radius), fill);
    p.rect_stroke(
        rect,
        CornerRadius::same(radius),
        Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );
    let inset = radius as f32 + 1.0;
    let top = rect.shrink2(Vec2::new(inset, 0.0)).top() + 0.5;
    if rect.width() > inset * 2.0 {
        p.line_segment(
            [
                egui::Pos2::new(rect.left() + inset, top),
                egui::Pos2::new(rect.right() - inset, top),
            ],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 26)),
        );
    }
}

/// A pressed or recessed surface: a dark inner top edge and a pale lower
/// edge, the opposite of [`raised`].
pub fn sunken(p: &egui::Painter, rect: Rect, radius: u8, fill: Color32) {
    if !rect.is_positive() {
        return;
    }
    p.rect_filled(rect, CornerRadius::same(radius), fill);
    p.rect_stroke(
        rect,
        CornerRadius::same(radius),
        Stroke::new(1.0, EDGE_DARK),
        egui::StrokeKind::Inside,
    );
    let inner = rect.shrink(1.0);
    if inner.is_positive() {
        p.line_segment(
            [inner.left_top(), inner.right_top()],
            Stroke::new(1.0, Color32::from_black_alpha(70)),
        );
        p.line_segment(
            [inner.left_bottom(), inner.right_bottom()],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 16)),
        );
    }
}

/// Blend two colours, used for hover shades that keep a surface's hue.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

/// A lighter or darker version of a colour, for quick edge shades.
pub fn lighten(c: Color32, amount: f32) -> Color32 {
    let f = |x: u8| (x as f32 + (255.0 - x as f32) * amount.clamp(0.0, 1.0)) as u8;
    Color32::from_rgb(f(c.r()), f(c.g()), f(c.b()))
}

pub fn darken(c: Color32, amount: f32) -> Color32 {
    let f = |x: u8| (x as f32 * (1.0 - amount.clamp(0.0, 1.0))) as u8;
    Color32::from_rgb(f(c.r()), f(c.g()), f(c.b()))
}

// Pull-down menus are light in the reference app even though the chrome is
// dark. These colours are sampled from the reference menu screenshots.
pub const MENU_BG: Color32 = Color32::from_rgb(0xf9, 0xf9, 0xf9);
pub const MENU_TEXT: Color32 = Color32::from_rgb(0x20, 0x20, 0x20);
pub const MENU_DIM: Color32 = Color32::from_rgb(0x91, 0x91, 0x91);
pub const MENU_LINE: Color32 = Color32::from_rgb(0xd6, 0xd6, 0xd6);
pub const MENU_HOVER: Color32 = Color32::from_rgb(0xd9, 0xe8, 0xf7);
pub const MENU_ACTIVE: Color32 = Color32::from_rgb(0xc3, 0xdc, 0xf3);

// Syntax palette, tuned against the reference capture.
pub const SYN_TEXT: Color32 = Color32::from_rgb(0xc8, 0xc8, 0xc8);
pub const SYN_TAG: Color32 = Color32::from_rgb(0x74, 0xa9, 0xdc);
pub const SYN_ATTR: Color32 = Color32::from_rgb(0x9d, 0xc4, 0xe4);
pub const SYN_VALUE: Color32 = Color32::from_rgb(0xa9, 0xc9, 0x8e);
pub const SYN_COMMENT: Color32 = Color32::from_rgb(0x6e, 0x8f, 0x54);
pub const SYN_DOCTYPE: Color32 = Color32::from_rgb(0xb6, 0xa3, 0xcf);
pub const SYN_SEL: Color32 = Color32::from_rgb(0xa9, 0xc9, 0x8e);
pub const SYN_PROP: Color32 = Color32::from_rgb(0x74, 0xa9, 0xdc);
pub const SYN_PUNCT: Color32 = Color32::from_rgb(0x9a, 0x9a, 0x9a);
pub const SYN_ATRULE: Color32 = Color32::from_rgb(0xd8, 0xbd, 0x82);
pub const SYN_NUMBER: Color32 = Color32::from_rgb(0xd6, 0xa5, 0x6d);
/// Server-side blocks (PHP) read as template code, not markup: a soft violet
/// that stays distinct from tags and comments.
pub const SYN_PHP: Color32 = Color32::from_rgb(0xb8, 0x93, 0xd8);

pub const CODE_SIZE: f32 = 12.5;
pub const UI_SIZE: f32 = 12.0;

/// The product mark drawn in the title bar, the home header and About.
///
/// The green stag artwork is compiled into the binary and loaded once at
/// startup into `App::logo`; every caller passes that cached texture so no
/// frame ever decodes the PNG again. The sprite already carries transparent
/// rounded corners, so it can be painted straight onto any surface.
///
/// `radius` and `glyph` only describe the painted fallback used if the image
/// could not be decoded (a plain WebCraft "W" tile).
pub fn brand_mark(
    p: &egui::Painter,
    rect: egui::Rect,
    radius: f32,
    glyph: f32,
    logo: Option<&egui::TextureHandle>,
) {
    if let Some(logo) = logo {
        p.image(
            logo.id(),
            rect,
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
        return;
    }
    p.rect_filled(
        rect,
        egui::CornerRadius::same(radius as u8),
        Color32::from_rgb(0xa1, 0x1d, 0x8d),
    );
    p.rect_stroke(
        rect,
        egui::CornerRadius::same(radius as u8),
        Stroke::new(1.0, Color32::from_rgb(0x71, 0x14, 0x64)),
        egui::StrokeKind::Inside,
    );
    p.text(
        rect.center() + Vec2::new(0.0, 0.5),
        egui::Align2::CENTER_CENTER,
        "W",
        FontId::proportional(glyph),
        Color32::WHITE,
    );
}

// User-tunable chrome values (Customize Workspace dialog).
static CODE_SIZE_NOW: Mutex<f32> = Mutex::new(CODE_SIZE);
static GUTTER_NOW: Mutex<Color32> = Mutex::new(CODE_GUTTER);

/// Current code-editor font size (Customize Workspace can scale it).
pub fn code_size() -> f32 {
    CODE_SIZE_NOW.lock().map(|g| *g).unwrap_or(CODE_SIZE)
}

pub fn set_code_size(size: f32) {
    if let Ok(mut g) = CODE_SIZE_NOW.lock() {
        *g = size.clamp(9.0, 20.0);
    }
}

/// Current gutter background (Customize Workspace swatches).
pub fn gutter_bg() -> Color32 {
    GUTTER_NOW.lock().map(|g| *g).unwrap_or(CODE_GUTTER)
}

pub fn set_gutter_bg(color: Color32) {
    if let Ok(mut g) = GUTTER_NOW.lock() {
        *g = color;
    }
}

pub fn apply(ctx: &Context) {
    install_fonts(ctx);
    ctx.set_theme(egui::ThemePreference::Dark);

    let mut style = (*ctx.global_style()).clone();
    let mut v = egui::Visuals::dark();

    v.override_text_color = Some(TEXT);
    v.panel_fill = PANEL;
    v.window_fill = CHROME;
    v.extreme_bg_color = CODE_BG;
    v.faint_bg_color = PANEL_ALT;
    v.window_stroke = Stroke::new(1.0, BORDER_SOFT);
    v.window_corner_radius = CornerRadius::same(6);
    v.menu_corner_radius = CornerRadius::same(4);
    v.selection.bg_fill = ACCENT_SOFT;
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.hyperlink_color = ACCENT;
    v.striped = false;

    // Soft shadows lift every popover, menu, tooltip and dialog off the page.
    // egui paints these behind the window body, so the depth stays crisp.
    v.window_shadow = egui::epaint::Shadow {
        offset: [0, 10],
        blur: 28,
        spread: 1,
        color: Color32::from_black_alpha(150),
    };
    v.popup_shadow = egui::epaint::Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha(140),
    };
    let radius = CornerRadius::same(4);
    v.widgets.noninteractive.bg_fill = PANEL;
    v.widgets.noninteractive.weak_bg_fill = PANEL;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.noninteractive.corner_radius = radius;

    // Buttons and fields read as small raised caps: a lighter face, a dark
    // rim, and a hairline of light along the top from the painter pass below.
    v.widgets.inactive.bg_fill = Color32::from_rgb(0x3e, 0x41, 0x47);
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(0x39, 0x3c, 0x42);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(0x1c, 0x1e, 0x22));
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.inactive.corner_radius = radius;
    v.widgets.inactive.expansion = 0.0;

    v.widgets.hovered.bg_fill = Color32::from_rgb(0x4b, 0x4f, 0x56);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x46, 0x4a, 0x51);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(0x63, 0x68, 0x72));
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    v.widgets.hovered.corner_radius = radius;
    v.widgets.hovered.expansion = 0.5;

    v.widgets.active.bg_fill = Color32::from_rgb(0x27, 0x45, 0x5d);
    v.widgets.active.weak_bg_fill = Color32::from_rgb(0x27, 0x45, 0x5d);
    v.widgets.active.bg_stroke = Stroke::new(1.0, Color32::from_rgb(0x13, 0x21, 0x2d));
    v.widgets.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    v.widgets.active.corner_radius = radius;
    v.widgets.active.expansion = 0.0;

    v.widgets.open.bg_fill = Color32::from_rgb(0x3b, 0x3e, 0x44);
    v.widgets.open.weak_bg_fill = Color32::from_rgb(0x3b, 0x3e, 0x44);
    v.widgets.open.bg_stroke = Stroke::new(1.0, BORDER_SOFT);
    v.widgets.open.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.open.corner_radius = radius;

    style.visuals = v;
    style.spacing.item_spacing = Vec2::new(5.0, 4.0);
    style.spacing.button_padding = Vec2::new(7.0, 2.0);
    style.spacing.interact_size = Vec2::new(20.0, 20.0);
    style.spacing.menu_margin = egui::Margin::same(4);
    style.spacing.indent = 12.0;
    // Dialogs were being captured mid-fade (and looked see-through on a still):
    // the workspace is a tool, not an animated surface, so draw at full opacity.
    style.animation_time = 0.0;

    style.text_styles = [
        (
            TextStyle::Heading,
            FontId::new(15.0, FontFamily::Proportional),
        ),
        (
            TextStyle::Body,
            FontId::new(UI_SIZE, FontFamily::Proportional),
        ),
        (
            TextStyle::Monospace,
            FontId::new(code_size(), FontFamily::Monospace),
        ),
        (
            TextStyle::Button,
            FontId::new(UI_SIZE, FontFamily::Proportional),
        ),
        (
            TextStyle::Small,
            FontId::new(10.5, FontFamily::Proportional),
        ),
    ]
    .into();

    ctx.set_style_of(egui::Theme::Dark, style.clone());
    ctx.set_global_style(style);
}

/// Style for the inside of a pull-down menu. The reference app uses a light
/// menu even with the dark workspace, so menu text, hover rows and separators
/// are all overridden here instead of relying on the global dark visuals.
pub fn menu_style(style: &mut egui::Style) {
    let v = &mut style.visuals;
    v.override_text_color = None;
    v.window_fill = MENU_BG;
    v.window_stroke = Stroke::new(1.0, MENU_LINE);
    v.menu_corner_radius = CornerRadius::same(0);
    v.window_corner_radius = CornerRadius::same(2);
    v.extreme_bg_color = Color32::WHITE;
    v.selection.bg_fill = MENU_ACTIVE;
    v.selection.stroke = Stroke::new(1.0, ACCENT);

    v.widgets.noninteractive.bg_fill = MENU_BG;
    v.widgets.noninteractive.weak_bg_fill = Color32::TRANSPARENT;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, MENU_LINE);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, MENU_DIM);

    v.widgets.inactive.bg_fill = Color32::TRANSPARENT;
    v.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    v.widgets.inactive.bg_stroke = Stroke::NONE;
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, MENU_TEXT);

    v.widgets.hovered.bg_fill = MENU_HOVER;
    v.widgets.hovered.weak_bg_fill = MENU_HOVER;
    v.widgets.hovered.bg_stroke = Stroke::NONE;
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, Color32::BLACK);

    v.widgets.active.bg_fill = MENU_ACTIVE;
    v.widgets.active.weak_bg_fill = MENU_ACTIVE;
    v.widgets.active.bg_stroke = Stroke::NONE;
    v.widgets.active.fg_stroke = Stroke::new(1.0, Color32::BLACK);

    v.widgets.open.bg_fill = MENU_ACTIVE;
    v.widgets.open.weak_bg_fill = MENU_ACTIVE;
    v.widgets.open.bg_stroke = Stroke::NONE;
    v.widgets.open.fg_stroke = Stroke::new(1.0, Color32::BLACK);

    style.spacing.button_padding = Vec2::new(9.0, 3.0);
    style.spacing.menu_margin = egui::Margin::same(4);
    style.spacing.item_spacing = Vec2::new(6.0, 2.0);
}

/// Config handed to [`egui::MenuBar`] so every pull-down (and nested submenu)
/// picks up the light menu style.
pub fn menu_config() -> egui::containers::menu::MenuConfig {
    egui::containers::menu::MenuConfig::new()
        .style(menu_style)
        .submenu_gap(0.0)
}

/// The dark top-level menu-bar buttons (the menus they open stay light).
pub fn menu_bar_style(style: &mut egui::Style) {
    let v = &mut style.visuals;
    v.override_text_color = Some(TEXT);
    v.widgets.inactive.bg_fill = Color32::TRANSPARENT;
    v.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    v.widgets.inactive.bg_stroke = Stroke::NONE;
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.hovered.bg_fill = Color32::from_rgb(0x46, 0x46, 0x46);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x46, 0x46, 0x46);
    v.widgets.hovered.bg_stroke = Stroke::NONE;
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    v.widgets.open.bg_fill = ACCENT_SOFT;
    v.widgets.open.weak_bg_fill = ACCENT_SOFT;
    v.widgets.open.bg_stroke = Stroke::NONE;
    v.widgets.open.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    style.spacing.button_padding = Vec2::new(8.0, 3.0);
}

fn install_fonts(ctx: &Context) {
    let mut defs = FontDefinitions::default();
    let fonts = std::env::var("WINDIR")
        .map(|w| format!("{w}\\Fonts"))
        .unwrap_or_else(|_| "C:\\Windows\\Fonts".to_string());

    let mut add = |key: &str, file: &str| -> bool {
        let path = format!("{fonts}\\{file}");
        match std::fs::read(&path) {
            Ok(bytes) => {
                defs.font_data
                    .insert(key.to_string(), Arc::new(FontData::from_owned(bytes)));
                true
            }
            Err(_) => false,
        }
    };

    let ui = add("ui", "segoeui.ttf");
    let serif = add("serif", "georgia.ttf");
    let serif_bold = add("serif-bold", "georgiab.ttf");
    let sans = add("sans", "arial.ttf");
    let sans_bold = add("sans-bold", "arialbd.ttf");
    let black = add("black", "ariblk.ttf");
    let mono = add("mono", "consola.ttf");
    let ui_bold = add("ui-bold", "segoeuib.ttf");

    let fallback = "Ubuntu-Light".to_string();

    if ui {
        defs.families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "ui".into());
    }
    if mono {
        defs.families
            .entry(FontFamily::Monospace)
            .or_default()
            .insert(0, "mono".into());
    }

    let mut family = |name: &str, key: &str, ok: bool| {
        if ok {
            defs.families.insert(
                FontFamily::Name(name.into()),
                vec![key.to_string(), fallback.clone()],
            );
        }
    };
    family("serif", "serif", serif);
    family("serif-bold", "serif-bold", serif_bold);
    family("sans", "sans", sans);
    family("sans-bold", "sans-bold", sans_bold);
    family("black", "black", black);
    family("ui-bold", "ui-bold", ui_bold);

    // Keep an explicit name for the default sans, so the preview painter can
    // ask for bold UI text without synthesising it.
    if sans {
        defs.families.insert(
            FontFamily::Name("sans-plain".into()),
            vec!["sans".to_string(), fallback.clone()],
        );
    }

    ctx.set_fonts(defs);
}
