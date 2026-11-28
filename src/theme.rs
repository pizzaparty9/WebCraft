//! Dark authoring theme for the native WebCraft workspace.
//!
//! The window is drawn without native decorations, so every surface here is
//! painted by egui itself: chrome, panels, gutters, tabs and the status bar.

use std::sync::{Arc, Mutex};

use egui::{
    Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle,
    Vec2,
};

pub const CHROME: Color32 = Color32::from_rgb(0x32, 0x32, 0x32);
pub const CHROME_DARK: Color32 = Color32::from_rgb(0x32, 0x32, 0x32);
pub const PANEL: Color32 = Color32::from_rgb(0x2d, 0x2d, 0x2d);
pub const PANEL_ALT: Color32 = Color32::from_rgb(0x26, 0x26, 0x26);
pub const TAB_BAR: Color32 = Color32::from_rgb(0x26, 0x26, 0x26);
pub const TAB_ACTIVE: Color32 = Color32::from_rgb(0x32, 0x32, 0x32);
pub const CODE_BG: Color32 = Color32::from_rgb(0x1f, 0x1f, 0x1f);
pub const CODE_GUTTER: Color32 = Color32::from_rgb(0x24, 0x24, 0x24);
pub const LINE_HILITE: Color32 = Color32::from_rgb(0x28, 0x2c, 0x31);
pub const BORDER: Color32 = Color32::from_rgb(0x1a, 0x1a, 0x1a);
pub const BORDER_SOFT: Color32 = Color32::from_rgb(0x45, 0x45, 0x45);
pub const TEXT: Color32 = Color32::from_rgb(0xd2, 0xd2, 0xd2);
pub const TEXT_DIM: Color32 = Color32::from_rgb(0x8f, 0x8f, 0x8f);
pub const TEXT_FAINT: Color32 = Color32::from_rgb(0x6c, 0x6c, 0x6c);
pub const ACCENT: Color32 = Color32::from_rgb(0x3f, 0x84, 0xc6);
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(0x2b, 0x4d, 0x6b);
pub const SELECT_ROW: Color32 = Color32::from_rgb(0x2f, 0x54, 0x76);
pub const HOVER_ROW: Color32 = Color32::from_rgb(0x3a, 0x3a, 0x3a);
pub const MAGENTA: Color32 = Color32::from_rgb(0xb4, 0x3a, 0x8c);
pub const GREEN: Color32 = Color32::from_rgb(0x69, 0xa8, 0x5a);
pub const PREVIEW_BACKDROP: Color32 = Color32::from_rgb(0xc9, 0xc9, 0xc9);
pub const WELCOME_BG: Color32 = Color32::from_rgb(0x1e, 0x1e, 0x1e);
pub const WELCOME_PANEL: Color32 = Color32::from_rgb(0x23, 0x23, 0x23);
pub const WELCOME_SIDE: Color32 = Color32::from_rgb(0x1a, 0x1a, 0x1a);
pub const WELCOME_LINE: Color32 = Color32::from_rgb(0x33, 0x33, 0x33);
pub const WELCOME_SOFT: Color32 = Color32::from_rgb(0xa6, 0xa6, 0xa6);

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
    v.window_stroke = Stroke::new(1.0, BORDER);
    v.window_corner_radius = CornerRadius::same(3);
    v.menu_corner_radius = CornerRadius::same(3);
    v.selection.bg_fill = ACCENT_SOFT;
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.hyperlink_color = ACCENT;
    v.striped = false;

    let radius = CornerRadius::same(2);
    v.widgets.noninteractive.bg_fill = PANEL;
    v.widgets.noninteractive.weak_bg_fill = PANEL;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.noninteractive.corner_radius = radius;

    v.widgets.inactive.bg_fill = Color32::from_rgb(0x3c, 0x3c, 0x3c);
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(0x3a, 0x3a, 0x3a);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(0x50, 0x50, 0x50));
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.inactive.corner_radius = radius;

    v.widgets.hovered.bg_fill = Color32::from_rgb(0x48, 0x48, 0x48);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x46, 0x46, 0x46);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(0x5e, 0x5e, 0x5e));
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    v.widgets.hovered.corner_radius = radius;

    v.widgets.active.bg_fill = Color32::from_rgb(0x2e, 0x5a, 0x82);
    v.widgets.active.weak_bg_fill = Color32::from_rgb(0x2e, 0x5a, 0x82);
    v.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
    v.widgets.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    v.widgets.active.corner_radius = radius;

    v.widgets.open.bg_fill = Color32::from_rgb(0x3a, 0x3a, 0x3a);
    v.widgets.open.weak_bg_fill = Color32::from_rgb(0x3a, 0x3a, 0x3a);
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
        (TextStyle::Heading, FontId::new(15.0, FontFamily::Proportional)),
        (TextStyle::Body, FontId::new(UI_SIZE, FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::new(code_size(), FontFamily::Monospace)),
        (TextStyle::Button, FontId::new(UI_SIZE, FontFamily::Proportional)),
        (TextStyle::Small, FontId::new(10.5, FontFamily::Proportional)),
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
