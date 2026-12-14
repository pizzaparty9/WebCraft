#![windows_subsystem = "windows"]
//! WebCraft — a native Rust visual authoring workspace.
//!
//! The HTML/CSS engine is linked directly into this window: the source editor
//! and the live canvas share one parser, one DOM and one set of byte offsets,
//! so selecting in either direction is exact.
//!
//! Everything is painted by egui; the window has no native decorations.

// The source is grouped by what each part does. The `#[path]` attributes keep
// the module names stable (so `crate::code`, `crate::panels`, … still work)
// while the files themselves live in tidy folders.
//
//   editor/   source code view, DOM and live page preview
//   ui/       window chrome, menus, panels, dialogs and theme
//   site/     local site, FTP and export tools
//   assist/   AI helper and chat
//   support/  preferences and activity feed

#[path = "editor/code.rs"]
mod code;
#[path = "editor/dom.rs"]
mod dom;
#[path = "editor/preview.rs"]
mod preview;

#[path = "ui/chrome.rs"]
mod chrome;
#[path = "ui/dialogs.rs"]
mod dialogs;
#[path = "ui/panels.rs"]
mod panels;
#[path = "ui/plan.rs"]
mod plan;
#[path = "ui/property_bar.rs"]
mod property_bar;
#[path = "ui/theme.rs"]
mod theme;
#[path = "ui/welcome.rs"]
mod welcome;

#[path = "site/export.rs"]
mod export;
#[path = "site/ftp.rs"]
mod ftp;
#[path = "site/php.rs"]
mod php;
#[path = "site/sample_site.rs"]
mod sample_site;
#[path = "site/site.rs"]
mod site;

#[path = "assist/ai.rs"]
mod ai;
#[path = "assist/chat.rs"]
mod chat;
#[path = "assist/stream.rs"]
mod stream;

#[path = "support/feed.rs"]
mod feed;
#[path = "support/prefs.rs"]
mod prefs;
#[path = "support/snippets.rs"]
mod snippets;

use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use dw_engine::api_dom;
use eframe::egui;
use egui::{Context, Key, Modifiers};

pub const APP_NAME: &str = "WebCraft";

/// A stable handle to one element in the live canvas arena.
///
/// The number is simply the element's slot in [`dom::DomTree`], so it is unique
/// even when the source repeats `<div>`, `<p>` or `<h3>` dozens of times. Two
/// different nodes can never share an id, and a click therefore always maps to
/// exactly one source span. The arena keeps parent/child links by id instead of
/// by tag name or pointer, which avoids collisions and reference cycles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NodeId(pub usize);

/// Walk the live DOM from the document root and return the deepest element
/// whose computed rectangle contains `pos`.
///
/// Children are stored in paint order, so walking them backwards tests the
/// topmost sibling first. The first child subtree that reports a hit wins; if
/// none does, the node itself is the hit. The virtual document root is only a
/// container and is never returned as a selection.
pub fn hit_test(node_id: NodeId, tree: &dom::DomTree, pos: egui::Pos2) -> Option<NodeId> {
    let node = tree.node(node_id)?;
    if !node.rect.contains(pos) {
        return None;
    }
    for child in node.children.iter().rev() {
        if let Some(hit) = hit_test(*child, tree, pos) {
            return Some(hit);
        }
    }
    if node.tag == "#document" {
        None
    } else {
        Some(node_id)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Welcome,
    Editor,
}

/// Every modal dialog the workspace can open (egui window, one at a time).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Dialog {
    None,
    NewDocument,
    OpenDocument,
    FindInFiles,
    PageProperties,
    Lint,
    CheckLinks,
    PutSite,
    ManageSites,
    Git,
    RolloverImage,
    PhotoshopImport,
    NewCssRule,
    Templates,
    BuildPlan,
    Preferences,
    CustomizeWorkspace,
    CustomizeToolbar,
    SaveWorkspace,
    ManageWorkspaces,
    DefineServers,
    ConnectServer,
    AiAssistant,
    AiBuildLocation,
    AiSettings,
    Shortcuts,
    QuickTag,
    RenameFile,
    NewFile,
    ImportSite,
    InsertTable,
    FormBuilder,
    Snippet,
}

/// One row of the Form Builder. A field becomes a labelled, accessible input,
/// select, textarea or choice inside the generated form.
#[derive(Clone)]
pub struct FormFieldDraft {
    /// 0 text, 1 email, 2 textarea, 3 select, 4 checkbox, 5 radio, 6 tel,
    /// 7 number, 8 url.
    pub kind: u8,
    pub label: String,
    pub name: String,
    pub placeholder: String,
    /// Comma-separated choices, used by select/radio.
    pub options: String,
    pub required: bool,
}

impl Default for FormFieldDraft {
    fn default() -> Self {
        Self {
            kind: 0,
            label: String::new(),
            name: String::new(),
            placeholder: String::new(),
            options: String::new(),
            required: false,
        }
    }
}

/// Buffers for the open dialog; reset whenever one is opened.
pub struct DialogBufs {
    pub new_doc_name: String,
    pub new_doc_title: String,
    pub new_doc_kind: u8, // 0 html 1 php 2 css 3 js
    /// New Document dialog: 0 = New Document, 1 = Starter Templates,
    /// 2 = Site Templates.
    pub new_doc_tab: u8,
    /// Starter folder (0 Basic layouts, 1 Bootstrap, 2 Email, 3 Responsive).
    pub new_doc_folder: u8,
    /// Page chosen inside that folder.
    pub new_doc_page: u8,
    /// 0 = no framework, 1 = Bootstrap.
    pub new_doc_framework: u8,
    /// "Include a pre-built layout" in the Bootstrap framework pane.
    pub bootstrap_layout: bool,
    /// Bootstrap CSS "Use existing" instead of "Create new".
    pub bootstrap_existing: bool,
    /// Attached stylesheet path when "Use existing" is picked.
    pub bootstrap_css: String,
    pub open_doc_filter: String,
    pub find_files_query: String,
    pub find_files_case: bool,
    pub find_files_results: Vec<(PathBuf, usize, String)>, // file, line, line text
    pub page_title: String,
    pub page_bg: String,
    pub page_color: String,
    pub page_font: String,
    pub lint: Vec<(u8, String, usize, usize)>,
    pub links: Vec<(String, usize, bool)>, // href, offset, placeholder?
    pub git_branch: usize,                 // 0 main, 1 spring-edit
    pub git_message: String,
    pub roll_normal: String,
    pub roll_highlight: String,
    pub roll_link: String,
    pub roll_alt: String,
    pub rule_sel: String,
    pub rule_prop: String,
    pub rule_value: String,
    /// Breakpoint (a full `@media` condition) the New CSS Rule dialog writes
    /// into; empty means the top level.
    pub rule_media: String,
    pub from_template_title: String,
    pub from_template_pick: i64,
    pub ws_name: String,
    pub rename_target: Option<PathBuf>,
    pub rename_buf: String,
    pub new_file_name: String,
    pub mkdir_buf: String,
    pub put_server: String,
    pub put_folder: String,
    pub template_mark_label: String,
    pub ps_src: String,
    pub ps_name: String,
    pub ps_layout: u8, // 0 table, 1 absolute, 2 background
    pub ps_files: Vec<(String, u32, u32)>,
    pub ps_html: Option<String>,
    pub ps_scanned: bool,
    pub pref_cat: usize,
    /// Folder the person typed or pasted into the Import Site dialog.
    pub import_path: String,
    /// (pages, styles, scripts, images, other, bytes) for the typed folder.
    pub import_stats: Option<(usize, usize, usize, usize, usize, u64)>,
    /// What went wrong with the typed folder, if anything.
    pub import_note: Option<String>,

    // ---- Insert > Table builder
    pub table_rows: usize,
    pub table_cols: usize,
    pub table_header_row: bool,
    pub table_header_col: bool,
    pub table_border: usize,
    pub table_pad: usize,
    pub table_spacing: usize,
    pub table_width: String,
    /// 0 left, 1 centre, 2 right.
    pub table_align: u8,
    pub table_caption: String,
    pub table_summary: String,
    pub table_class: String,
    pub table_striped: bool,
    pub table_hover: bool,
    pub table_responsive: bool,

    // ---- Insert > Form builder
    pub form_name: String,
    pub form_action: String,
    pub form_class: String,
    /// 0 get, 1 post.
    pub form_method: u8,
    pub form_submit: String,
    pub form_fields: Vec<FormFieldDraft>,

    // ---- Edit > Quick Tag Editor
    /// The selected element's opening tag, edited as text.
    pub quick_tag: String,
    pub quick_tag_node: Option<usize>,
    /// A parse problem shown under the tag box.
    pub quick_tag_note: String,

    // ---- Snippets > New / Edit snippet (reference picture 122)
    pub snip_name: String,
    pub snip_description: String,
    pub snip_trigger: String,
    /// True = wrap the selected code; false = insert the block.
    pub snip_wrap: bool,
    pub snip_before: String,
    pub snip_after: String,
    /// Index being edited; None creates a new snippet.
    pub snip_edit: Option<usize>,
}

impl Default for DialogBufs {
    fn default() -> Self {
        Self {
            new_doc_name: "untitled".into(),
            new_doc_title: "Untitled".into(),
            new_doc_kind: 0,
            new_doc_tab: 0,
            new_doc_folder: 0,
            new_doc_page: 0,
            new_doc_framework: 0,
            bootstrap_layout: true,
            bootstrap_existing: false,
            bootstrap_css: String::new(),
            open_doc_filter: String::new(),
            find_files_query: String::new(),
            find_files_case: false,
            find_files_results: Vec::new(),
            page_title: String::new(),
            page_bg: String::new(),
            page_color: String::new(),
            page_font: "Georgia".into(),
            lint: Vec::new(),
            links: Vec::new(),
            git_branch: 0,
            git_message: "Update the stylesheet".into(),
            roll_normal: String::new(),
            roll_highlight: String::new(),
            roll_link: String::new(),
            roll_alt: String::new(),
            rule_sel: "".into(),
            rule_prop: "color".into(),
            rule_value: "#000000".into(),
            rule_media: String::new(),
            from_template_title: "New page".into(),
            from_template_pick: -1,
            ws_name: "My workspace".into(),
            rename_target: None,
            rename_buf: String::new(),
            new_file_name: String::new(),
            mkdir_buf: "new-folder".into(),
            put_server: "Local preview (sftp://localhost)".into(),
            put_folder: "/public_html/webcraft".into(),
            template_mark_label: String::new(),
            ps_src: String::new(),
            ps_name: "slices".into(),
            ps_layout: 0,
            ps_files: Vec::new(),
            ps_html: None,
            ps_scanned: false,
            pref_cat: 0,
            import_path: String::new(),
            import_stats: None,
            import_note: None,
            table_rows: 3,
            table_cols: 3,
            table_header_row: true,
            table_header_col: false,
            table_border: 1,
            table_pad: 8,
            table_spacing: 0,
            table_width: "100%".into(),
            table_align: 0,
            table_caption: String::new(),
            table_summary: String::new(),
            table_class: "data-table".into(),
            table_striped: true,
            table_hover: true,
            table_responsive: true,
            form_name: "contact".into(),
            form_action: "#".into(),
            form_class: "contact-form".into(),
            form_method: 1,
            form_submit: "Send message".into(),
            form_fields: vec![
                FormFieldDraft {
                    kind: 0,
                    label: "Name".into(),
                    name: "name".into(),
                    placeholder: "Your name".into(),
                    options: String::new(),
                    required: true,
                },
                FormFieldDraft {
                    kind: 1,
                    label: "Email".into(),
                    name: "email".into(),
                    placeholder: "you@example.com".into(),
                    options: String::new(),
                    required: true,
                },
                FormFieldDraft {
                    kind: 2,
                    label: "Message".into(),
                    name: "message".into(),
                    placeholder: "How can we help?".into(),
                    options: String::new(),
                    required: true,
                },
            ],
            quick_tag: String::new(),
            quick_tag_node: None,
            quick_tag_note: String::new(),
            snip_name: "Untitled Snippet".into(),
            snip_description: String::new(),
            snip_trigger: String::new(),
            snip_wrap: true,
            snip_before: String::new(),
            snip_after: String::new(),
            snip_edit: None,
        }
    }
}

/// What a saved workspace remembers: view mode and panel visibility.
#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WorkspaceSnapshot {
    pub mode: u8, // 0 code 1 split 2 design
    pub show_files: bool,
    pub show_dom: bool,
    pub show_props: bool,
    pub show_right: bool,
    pub show_rail: bool,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct SavedWorkspace {
    pub name: String,
    pub snapshot: WorkspaceSnapshot,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct FloatEntry {
    pub panel: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Default for FloatEntry {
    fn default() -> Self {
        Self {
            panel: String::new(),
            x: 96.0,
            y: 96.0,
            w: 330.0,
            h: 430.0,
        }
    }
}

/// The dock panels that can be torn off into floating windows.
pub const FLOAT_PANELS: [(&str, &str); 11] = [
    ("files", "Files"),
    ("cc_libraries", "CC Libraries"),
    ("insert", "Insert"),
    ("css_designer", "CSS Designer"),
    ("ap_elements", "AP Elements"),
    ("dom", "DOM"),
    ("remote", "Remote Server"),
    ("assets", "Assets"),
    ("files_bottom", "Files"),
    ("live_built", "Live / Built"),
    ("snippets", "Snippets"),
];

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub accent: usize,    // index into ACCENTS
    pub code_size: usize, // 0 small 1 medium 2 large
    pub gutter: usize,    // 0..5 swatch index, 6 custom
    pub gutter_custom: [u8; 3],
    pub rulers: bool,
    pub show_rail: bool,
    pub show_right: bool,
    /// Last main-window outer position/size in points, so the workspace can
    /// reopen on the monitor it was left on.
    pub window_pos: Option<[f32; 2]>,
    pub window_size: Option<[f32; 2]>,
    /// Rail button indexes hidden from the Customize Toolbar dialog.
    pub rail_hidden: Vec<usize>,
    pub workspace: String,               // active workspace name
    pub templates: Vec<String>,          // files marked as master templates (absolute paths)
    pub floats: Vec<FloatEntry>,         // panels torn off into floating windows
    pub opts: crate::prefs::PrefOptions, // Preferences window values
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            accent: 0,
            code_size: 1,
            gutter: 0,
            gutter_custom: [0x24, 0x24, 0x24],
            rulers: true,
            show_rail: true,
            show_right: true,
            window_pos: None,
            window_size: None,
            rail_hidden: Vec::new(),
            workspace: "Standard".into(),
            templates: Vec::new(),
            floats: Vec::new(),
            opts: crate::prefs::PrefOptions::default(),
        }
    }
}

pub const ACCENTS: [(u8, u8, u8); 6] = [
    (0x3f, 0x84, 0xc6),
    (0x2e, 0x9e, 0x6b),
    (0xb5, 0x57, 0x3a),
    (0x7a, 0x4a, 0x8c),
    (0xc6, 0x9a, 0x3f),
    (0x8c, 0x8c, 0x8c),
];

pub const GUTTER_SWATCHES: [(u8, u8, u8); 6] = [
    (0x24, 0x24, 0x24),
    (0x1e, 0x3a, 0x56),
    (0x2b, 0x3b, 0x2b),
    (0x3b, 0x2b, 0x45),
    (0x44, 0x33, 0x1e),
    (0x4a, 0x20, 0x20),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WelcomeTab {
    Recent,
    QuickStart,
    Sites,
    Templates,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Starter {
    Blank,
    Portfolio,
    Shop,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Code,
    Split,
    SplitH,
    Design,
}

pub struct RecentRow {
    pub path: PathBuf,
    pub label: String,
    pub site: String,
    pub age: String,
    pub size: String,
    pub kind: String,
}

pub struct Tab {
    pub path: PathBuf,
    pub name: String,
    pub kind: u8, // 0 html, 1 css, 2 javascript
    pub text: String,
    pub saved: String,
    /// Colour runs for the code view. Rebuilt only when the text or the
    /// document changes, never on every painted frame: a long stylesheet used
    /// to re-tokenise the whole file 60 times a second and froze the window.
    pub tokens: Vec<dw_engine::NToken>,
    /// True while `tokens` no longer matches `text`.
    pub tokens_stale: bool,
}

/// Documents larger than this skip colour tokenising and re-parsing while the
/// person types. The text still edits normally; the live view catches up when
/// the paste or the burst of typing settles.
pub const LARGE_DOC: usize = 480_000;

impl Tab {
    pub fn dirty(&self) -> bool {
        self.text != self.saved
    }
}

#[derive(Clone)]
pub struct FileRow {
    pub name: String,
    pub path: PathBuf,
    pub depth: usize,
    pub dir: bool,
    pub kind: u8,
    /// File size on disk, shown as the row's metadata.
    pub size: u64,
    /// HTML pages only: elements html5ever found in this file. Kept for the
    /// site index and hover title, never painted as a row badge.
    pub elements: usize,
    /// Folders only: how many entries sit inside.
    pub child_count: usize,
    /// HTML pages only: the document title.
    pub title: String,
}

/// A text editor floating over the live view, so words can be changed in place.
#[derive(Clone)]
pub struct InlineEdit {
    pub node: usize,
    pub text: String,
    pub rect: egui::Rect,
    pub font: f32,
    pub focus: bool,
}

/// Rendered output and notes for one PHP page, kept between repaints.
pub struct PhpPreview {
    path: PathBuf,
    key: u64,
    html: String,
    notices: Vec<String>,
}

pub struct App {
    pub screen: Screen,
    pub welcome_tab: WelcomeTab,
    pub welcome_top_tab: u8,
    pub welcome_bottom_tab: u8,
    pub recent_filter: String,
    pub site_name: String,
    pub recents: Vec<PathBuf>,
    /// Home rows the person removed while the list was showing the fallback
    /// site files. They stay hidden for this session; files on disk are never
    /// touched.
    pub hidden_recents: HashSet<PathBuf>,
    pub logo: Option<egui::TextureHandle>,

    pub show_new_site: bool,
    pub new_name: String,
    pub new_starter: Starter,
    pub new_location: PathBuf,

    pub tabs: Vec<Tab>,
    pub active: usize,
    pub root: PathBuf,
    pub files: Vec<FileRow>,
    pub site: site::SiteScan,
    pub collapsed_dirs: HashSet<PathBuf>,
    /// Server-side pages whose "no testing server" notice the person closed.
    pub php_notice_hidden: HashSet<PathBuf>,
    /// One-page cache for the in-process PHP renderer, so the live canvas can
    /// paint sixty times a second without re-running the template each frame.
    pub php_preview: RefCell<Option<PhpPreview>>,
    /// Bumped whenever an editor reload happens, so an included file that was
    /// edited in another tab is picked up by the PHP preview.
    pub edit_generation: u64,
    pub mode: Mode,

    pub dom: Vec<dw_engine::NNode>,
    pub dom_errors: Vec<(usize, String)>,
    pub selected: Option<usize>,
    pub hovered: Option<usize>,
    pub reveal: Option<(usize, usize)>,
    pub scroll_line: Option<usize>,

    pub show_files: bool,
    pub show_dom: bool,
    pub show_props: bool,
    pub file_filter: String,
    pub dom_filter: String,
    pub collapsed_nodes: HashSet<usize>,

    pub find_open: bool,
    pub find_text: String,
    pub find_index: usize,
    pub find_case: bool,
    pub replace_text: String,
    pub replace_open: bool,
    pub search_query: String,

    // ---- design view extras
    pub zoom: f32,  // 0.5..2.0 user zoom (1.0 = fit)
    pub device: u8, // 0 desktop 1 tablet 2 phone
    pub rulers: bool,
    pub guides: Vec<(f32, bool)>, // page-px offset, true = vertical
    /// Some(vertical) while a guide is being pulled out of a ruler strip.
    pub guide_draft: Option<bool>,
    /// Some((index, original)) while an existing guide is being dragged around.
    pub guide_drag: Option<(usize, f32)>,
    pub visual_aids: bool, // dashed outlines around every box
    pub layout_grid: bool, // 8px grid overlay
    pub fullscreen_design: bool,
    pub live_mode: bool, // hide the inspect outlines (plain Live view)
    pub snap_to_guides: bool,
    /// Round canvas moves and resizes to a 10 px grid (the footer "10px" toggle).
    pub snap_grid: bool,

    // ---- panel groups
    pub right_tab: u8,  // 0 Files, 1 CC Libraries, 2 Insert, 3 CSS Designer
    pub bottom_tab: u8, // 0 DOM, 1 Assets, 2 Snippets
    pub show_rail: bool,
    pub show_right: bool,

    // ---- dialogs
    pub dialog: Dialog,
    pub d: DialogBufs,
    /// A server-and-model check running on a background thread. The number
    /// is the status colour to show (1 ok, 3 problem).
    pub ai_test: Option<std::sync::mpsc::Receiver<Result<(u8, String), String>>>,
    pub ftp: ftp::FtpState,
    pub ai: ai::AiState,
    /// The floating AI chat conversation (separate from the site builder).
    pub chat: chat::ChatState,

    // ---- workspaces & prefs
    pub prefs: Prefs,
    pub workspaces: Vec<SavedWorkspace>,

    // ---- css designer
    pub css_filter_current: bool, // true = only props for the selected element
    pub css_filter: String,       // Selectors filter in the CSS Designer
    pub css_rule_sel: Option<usize>,
    /// Breakpoint selected in the CSS Designer's @Media list; None shows rules
    /// from every source and breakpoint.
    pub css_media_filter: Option<String>,
    /// Breakpoint the CSS RULE block writes into (empty = top level).
    pub css_media_target: String,
    /// Text typed into the "new breakpoint" row.
    pub css_media_input: String,
    pub css_media_input_open: bool,
    /// Snippets the person saved, kept between runs.
    pub snippets: snippets::SnippetStore,
    pub swatch_fill: bool, // fill mode vs text mode for palette swatches
    pub css_editing_prop: Option<String>, // prop being edited inline (prompt-free)
    pub saved_html_cache: Option<(PathBuf, String)>,

    // ---- file ops
    pub templates: Vec<PathBuf>,

    pub resize: Option<preview::ResizeState>,
    pub context_node: Option<usize>, // element chosen by right-click in preview
    pub context_pos: Option<egui::Pos2>, // screen position for the floating menu

    /// QA hook: start the inline text editor once when WEBCRAFT_EDIT=1.
    pub qa_inline_started: bool,
    pub caret: (usize, usize),
    pub last_caret_char: usize,
    pub ctx: Option<egui::Context>,
    pub preview_scale: f32,
    pub preview_page: (f32, f32),
    pub preview_boxes: Vec<preview::HitBox>,
    /// Runtime DOM arena rebuilt with the live view; mouse hit-testing walks
    /// this tree from its document root.
    pub live_dom: dom::DomTree,
    pub ap_cache: Vec<(usize, String, String, String)>,
    pub drag: Option<preview::DragState>,
    pub textures: HashMap<String, Option<egui::TextureHandle>>,
    /// Small decoded previews for the Files panel, keyed by path. A picture is
    /// decoded and uploaded once, never inside the paint loop.
    pub thumbnails: HashMap<PathBuf, Option<egui::TextureHandle>>,
    pub inline_edit: Option<InlineEdit>,

    pub pos_position: String,
    pub pos_left: String,
    pub pos_top: String,
    pub pos_w: String,
    pub pos_h: String,

    // ---- bottom property inspector (HTML / CSS tabs)
    pub prop_tab: u8,
    pub bar_collapsed: bool,
    pub bar_font: String,
    pub bar_font_size: String,
    pub bar_color: String,
    pub bar_bg: String,
    pub bar_margin: String,
    pub bar_padding: String,
    pub bar_href: String,
    pub bar_title: String,
    pub bar_target: String,
    pub bar_li: String,
    pub bar_weight: String,
    pub bar_align: String,
    pub bar_line_height: String,
    pub bar_letter: String,
    pub bar_transform: String,
    pub bar_valign: String,
    /// Inline "Go to line" strip above the code editor.
    pub goto_open: bool,
    pub goto_text: String,
    pub panel_split: f32,
    /// Fraction of the editor width used by the code pane in Split Vertically.
    pub split_v: f32,
    /// Fraction of the editor height used by the design pane in Split Horizontally.
    pub split_h: f32,
    /// Row the Files panel should scroll to after Site › Locate in Site.
    pub file_scroll: Option<PathBuf>,

    pub id_buf: String,
    pub class_buf: String,
    pub text_buf: String,
    pub attr_name: String,
    pub attr_value: String,

    pub css_sel: String,
    pub css_prop: String,
    pub css_value: String,

    pub about: bool,

    /// The Build Plan screen: search text, the "only missing" filter and the
    /// latest audit/self-test result.
    pub plan_filter: String,
    pub plan_only_missing: bool,
    pub plan_report: Option<plan::Report>,

    pub toast: Option<(String, f64)>,
    pub undo: Vec<(usize, String, String)>,
    pub redo: Vec<(usize, String, String)>,
    pub last_edit: f64,
    /// True while the last text edit belongs to the current Ctrl+Z group, so a
    /// run of keystrokes collapses into one history entry.
    pub typing_group: bool,
    /// Bumped whenever a stylesheet may have changed, so the linked-CSS cache
    /// can be refreshed without touching disk every frame.
    pub css_generation: u64,
    /// Cached Related Files list; the strip is drawn every frame, but parsing
    /// the document with html5ever each frame is wasteful.
    pub related_cache: Option<RelatedCache>,
    pub float_persist_at: f64,
    /// A very large document waits for a pause in typing before it is parsed
    /// again, so a pasted page never blocks the window.
    pub parse_pending: bool,
}

pub struct RelatedCache {
    path: PathBuf,
    root: PathBuf,
    kind: u8,
    hash: u64,
    generation: u64,
    files_len: usize,
    value: Vec<(PathBuf, u8)>,
}

fn text_hash(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

fn sample_dir() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir());
    base.join("WebCraft").join("Northlight")
}

/// Locate the Silverlake Wine test workspace used to exercise site loading.
/// The folder normally sits beside the app (or a few levels above the
/// executable), so a freshly started build can mount a real multi-file site
/// without a file picker. `WEBCRAFT_TEST_SITE` overrides the search.
fn test_workspace_dir() -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var("WEBCRAFT_TEST_SITE") {
        let dir = PathBuf::from(explicit);
        if dir.join("index.html").is_file() {
            return Some(dir);
        }
    }
    let mut bases: Vec<PathBuf> = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        bases.push(cwd);
    }
    if let Ok(exe) = std::env::current_exe() {
        let mut cur = exe.parent().map(Path::to_path_buf);
        for _ in 0..6 {
            let Some(dir) = cur else { break };
            bases.push(dir.clone());
            cur = dir.parent().map(Path::to_path_buf);
        }
    }
    for base in bases {
        for name in ["silverlakewine.com", "silverlakewine"] {
            let dir = base.join(name);
            if dir.join("index.html").is_file() {
                return Some(dir);
            }
        }
    }
    None
}

/// Bump when the bundled sample pages change so existing installs pick up the
/// new content instead of keeping an old copy in LOCALAPPDATA.
const SAMPLE_VERSION: &str = "6";

fn write_demo_site(dir: &std::path::Path, title: &str, tagline: &str, accent: &str) {
    let _ = std::fs::create_dir_all(dir);
    let html = format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n  <meta charset=\"utf-8\">\n  <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n  <title>{title}</title>\n  <link rel=\"stylesheet\" href=\"styles.css\">\n</head>\n<body>\n  <header class=\"site-head\">\n    <p class=\"wordmark\">{title}</p>\n    <nav><a href=\"#\">Work</a><a href=\"#\">About</a><a href=\"#\">Contact</a></nav>\n  </header>\n  <main>\n    <p class=\"kicker\">Independent studio</p>\n    <h1>{tagline}</h1>\n    <p class=\"lede\">A small collection of recent projects, notes and things worth sharing.</p>\n    <a class=\"button\" href=\"#\">See the work</a>\n  </main>\n  <footer>{title} &mdash; made by hand.</footer>\n</body>\n</html>\n"
    );
    let css = format!(
        ":root {{ color-scheme: dark; }}\n* {{ box-sizing: border-box; }}\nbody {{ margin: 0; background: #17191a; color: #e8e6e1; font-family: Georgia, serif; }}\n.site-head {{ display: flex; justify-content: space-between; align-items: center; padding: 28px 8vw; border-bottom: 1px solid #2c2f31; }}\n.wordmark {{ margin: 0; font-size: 20px; letter-spacing: 3px; text-transform: uppercase; color: {accent}; }}\nnav a {{ margin-left: 22px; color: #b9b6ae; text-decoration: none; font-size: 12px; letter-spacing: 1px; }}\nmain {{ max-width: 760px; padding: 14vh 8vw; }}\n.kicker {{ margin: 0 0 18px; font-size: 10px; letter-spacing: 3px; text-transform: uppercase; color: #8f8b82; }}\nh1 {{ margin: 0 0 24px; font-size: clamp(36px, 6vw, 64px); font-weight: normal; line-height: 1.05; }}\n.lede {{ max-width: 440px; font-size: 15px; line-height: 1.8; color: #b9b6ae; }}\n.button {{ display: inline-block; margin-top: 24px; padding: 10px 20px; border: 1px solid {accent}; color: {accent}; text-decoration: none; font-size: 11px; letter-spacing: 2px; text-transform: uppercase; }}\nfooter {{ padding: 24px 8vw; border-top: 1px solid #2c2f31; color: #7c7972; font-size: 11px; }}\n"
    );
    let _ = std::fs::write(dir.join("index.html"), html);
    let _ = std::fs::write(dir.join("styles.css"), css);
}

fn make_older(path: &std::path::Path, seconds: u64) {
    use std::time::{Duration, SystemTime};
    if let Ok(file) = std::fs::OpenOptions::new().write(true).open(path) {
        if let Some(t) = SystemTime::now().checked_sub(Duration::from_secs(seconds)) {
            let _ = file.set_modified(t);
        }
    }
}

/// Three neutral demo sites so a fresh install opens with a plausible recent
/// list instead of an empty table.
fn ensure_demo_sites(config: &std::path::Path) -> Vec<PathBuf> {
    let quiet = config.join("Quiet Studio");
    let brew = config.join("Brew & Bloom");
    if !quiet.join("index.html").exists() {
        write_demo_site(
            &quiet,
            "Quiet Studio",
            "Design for places that slow you down.",
            "#84a98c",
        );
    }
    if !brew.join("index.html").exists() {
        write_demo_site(
            &brew,
            "Brew & Bloom",
            "Small-batch tea, roasted nearby.",
            "#c98b63",
        );
    }
    vec![
        quiet.join("index.html"),
        quiet.join("styles.css"),
        brew.join("index.html"),
        brew.join("styles.css"),
    ]
}

fn config_dir() -> PathBuf {
    std::env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir())
        .join("WebCraft")
}

fn recents_path() -> PathBuf {
    config_dir().join("recent.txt")
}

fn default_projects_dir() -> PathBuf {
    std::env::var("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir())
        .join("Documents")
}

fn load_logo(ctx: &Context) -> Option<egui::TextureHandle> {
    let bytes = include_bytes!("../assets/stag.png");
    let image = image::load_from_memory(bytes).ok()?.to_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
    Some(ctx.load_texture("webcraft-stag", color, egui::TextureOptions::LINEAR))
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::apply(&cc.egui_ctx);

        let root = sample_dir();
        let _ = std::fs::create_dir_all(&root);
        let html_path = root.join("index.html");
        let css_path = root.join("screen.css");
        let version_path = root.join(".sample-version");
        let current = std::fs::read_to_string(&version_path)
            .unwrap_or_default()
            .trim()
            .to_string();
        if current != SAMPLE_VERSION || !html_path.exists() || !css_path.exists() {
            let _ = std::fs::write(&html_path, sample_site::SAMPLE_HTML);
            let _ = std::fs::write(&css_path, sample_site::SAMPLE_CSS);
            let _ = std::fs::write(&version_path, SAMPLE_VERSION);
        }
        let mut demo_files = vec![css_path.clone(), html_path.clone()];
        demo_files.extend(ensure_demo_sites(&config_dir()));

        let mut app = Self {
            screen: Screen::Welcome,
            welcome_tab: WelcomeTab::Recent,
            welcome_top_tab: 0,
            welcome_bottom_tab: 0,
            recent_filter: String::new(),
            site_name: root
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "Local site".into()),
            recents: Vec::new(),
            hidden_recents: HashSet::new(),
            logo: load_logo(&cc.egui_ctx),
            show_new_site: false,
            new_name: "my-first-site".into(),
            new_starter: Starter::Blank,
            new_location: default_projects_dir(),
            tabs: Vec::new(),
            active: 0,
            root: root.clone(),
            files: Vec::new(),
            site: site::SiteScan::default(),
            collapsed_dirs: HashSet::new(),
            php_notice_hidden: HashSet::new(),
            php_preview: RefCell::new(None),
            edit_generation: 0,
            mode: Mode::Split,
            dom: Vec::new(),
            dom_errors: Vec::new(),
            selected: None,
            hovered: None,
            reveal: None,
            scroll_line: None,
            show_files: true,
            show_dom: true,
            show_props: false,
            file_filter: String::new(),
            dom_filter: String::new(),
            collapsed_nodes: HashSet::new(),
            find_open: false,
            find_text: String::new(),
            find_index: 0,
            find_case: false,
            replace_text: String::new(),
            replace_open: false,
            search_query: String::new(),
            zoom: 1.0,
            device: 0,
            rulers: true,
            guides: Vec::new(),
            guide_draft: None,
            guide_drag: None,
            visual_aids: false,
            layout_grid: false,
            fullscreen_design: false,
            live_mode: false,
            snap_to_guides: true,
            snap_grid: false,
            right_tab: 0,
            bottom_tab: 0,
            show_rail: true,
            show_right: true,
            dialog: Dialog::None,
            d: DialogBufs::default(),
            ai_test: None,
            ftp: ftp::FtpState::load(&config_dir()),
            ai: ai::AiState::load(&config_dir()),
            chat: chat::ChatState::default(),
            prefs: Prefs::default(),
            workspaces: Vec::new(),
            css_filter_current: false,
            css_filter: String::new(),
            css_rule_sel: None,
            css_media_filter: None,
            css_media_target: String::new(),
            css_media_input: String::new(),
            css_media_input_open: false,
            snippets: snippets::SnippetStore::load(&config_dir()),
            swatch_fill: false,
            css_editing_prop: None,
            saved_html_cache: None,
            templates: Vec::new(),
            resize: None,
            context_node: None,
            context_pos: None,
            qa_inline_started: false,
            caret: (1, 1),
            last_caret_char: 0,
            ctx: None,
            preview_scale: 1.0,
            preview_page: (1000.0, 1100.0),
            preview_boxes: Vec::new(),
            live_dom: dom::DomTree::default(),
            ap_cache: Vec::new(),
            drag: None,
            textures: HashMap::new(),
            thumbnails: HashMap::new(),
            inline_edit: None,
            pos_position: "static".into(),
            pos_left: String::new(),
            pos_top: String::new(),
            pos_w: String::new(),
            pos_h: String::new(),
            prop_tab: 0,
            bar_collapsed: false,
            bar_font: String::new(),
            bar_font_size: String::new(),
            bar_color: String::new(),
            bar_bg: String::new(),
            bar_margin: String::new(),
            bar_padding: String::new(),
            bar_href: String::new(),
            bar_title: String::new(),
            bar_target: String::new(),
            bar_li: String::new(),
            bar_weight: String::new(),
            bar_align: String::new(),
            bar_line_height: String::new(),
            bar_letter: String::new(),
            bar_transform: String::new(),
            bar_valign: String::new(),
            goto_open: false,
            goto_text: String::new(),
            panel_split: 0.46,
            split_v: 0.448,
            split_h: 0.57,
            file_scroll: None,
            id_buf: String::new(),
            class_buf: String::new(),
            text_buf: String::new(),
            attr_name: String::new(),
            attr_value: String::new(),
            css_sel: "body".to_string(),
            css_prop: "background-color".to_string(),
            css_value: "#3B3C2D".to_string(),
            about: false,
            plan_filter: String::new(),
            plan_only_missing: false,
            plan_report: None,
            toast: None,
            undo: Vec::new(),
            redo: Vec::new(),
            last_edit: 0.0,
            typing_group: false,
            css_generation: 1,
            related_cache: None,
            float_persist_at: 0.0,
            parse_pending: false,
        };

        app.open_path(html_path.clone());
        app.open_path(css_path.clone());
        app.active = 0;
        app.scan_files();
        app.reload();

        app.recents = std::fs::read_to_string(recents_path())
            .map(|s| {
                s.lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .map(PathBuf::from)
                    .filter(|p| p.exists())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if app.recents.is_empty() {
            let ages = [
                6 * 3600u64,
                7 * 3600,
                15 * 3600,
                16 * 3600,
                8 * 86400,
                8 * 86400 + 3600,
            ];
            for (i, path) in demo_files.iter().take(ages.len()).enumerate() {
                make_older(path, ages[i]);
                app.recents.push(path.clone());
            }
            app.save_recents();
        }

        app.prefs = load_prefs();
        app.workspaces = load_workspaces();
        app.templates = app
            .prefs
            .templates
            .iter()
            .map(PathBuf::from)
            .filter(|p| p.exists())
            .collect();
        app.rulers = app.prefs.rulers;
        app.show_rail = app.prefs.show_rail;
        app.show_right = app.prefs.show_right;
        apply_chrome_prefs(&cc.egui_ctx, &app.prefs);
        let ws = app.prefs.workspace.clone();
        app.apply_workspace_by_name(&ws);
        // A site opened here must not be replaced by the launch test workspace.
        let mut opened_a_site = false;
        // "Show Start Screen" off: go straight back to the last document.
        if !app.prefs.opts.show_start_screen {
            if let Some(first) = app.recents.first().cloned() {
                app.open_document_in_site(first);
                opened_a_site = true;
            }
        }
        if std::env::var("WEBCRAFT_SCREEN").as_deref() == Ok("editor") {
            app.screen = Screen::Editor;
        }
        // QA hook: open a site folder without the native picker.
        if let Ok(dir) = std::env::var("WEBCRAFT_OPEN_DIR") {
            if !dir.trim().is_empty() {
                app.open_folder(PathBuf::from(dir));
                opened_a_site = true;
            }
        }
        // QA hook: behave exactly as a click on a recent row does.
        if let Ok(path) = std::env::var("WEBCRAFT_OPEN_RECENT") {
            if !path.trim().is_empty() {
                app.open_document_in_site(PathBuf::from(path));
                opened_a_site = true;
            }
        }
        // A real test workspace beside the build is mounted on launch, so the
        // file tree, code view and live canvas are already showing a full
        // multi-file site instead of the blank starter page.
        if !opened_a_site && std::env::var("WEBCRAFT_NO_TEST_SITE").as_deref() != Ok("1") {
            if let Some(dir) = test_workspace_dir() {
                app.open_folder(dir);
            }
        }
        match std::env::var("WEBCRAFT_HOME_TAB").as_deref() {
            Ok("quickstart") => app.welcome_tab = WelcomeTab::QuickStart,
            Ok("templates") => app.welcome_tab = WelcomeTab::Templates,
            Ok("sites") => app.welcome_tab = WelcomeTab::Sites,
            _ => {}
        }
        // Dev/QA hooks: boot straight into a specific mode or dialog.
        match std::env::var("WEBCRAFT_MODE").as_deref() {
            Ok("design") => app.mode = Mode::Design,
            Ok("code") => app.mode = Mode::Code,
            Ok("split-h") => app.mode = Mode::SplitH,
            _ => {}
        }
        // QA hook: boot into the editor with a DOM node already selected so
        // the inspectors/property bar render their populated state.
        if let Ok(v) = std::env::var("WEBCRAFT_SELECT") {
            if let Ok(n) = v.parse::<usize>() {
                app.screen = Screen::Editor;
                app.select_node(n, false);
            }
        }
        // QA hook: select the first element with a given tag.
        if let Ok(tag) = std::env::var("WEBCRAFT_SELECT_TAG") {
            if let Some(id) = app
                .dom
                .iter()
                .position(|n| n.kind == 0 && n.tag.eq_ignore_ascii_case(tag.trim()))
            {
                app.screen = Screen::Editor;
                app.select_node(id, false);
            }
        }
        // QA hook: select the first text block and apply alignment, so the
        // property bar and live page can be checked without synthetic keys.
        if let Ok(align) = std::env::var("WEBCRAFT_ALIGN") {
            if let Some(id) = app.dom.iter().position(|n| {
                n.kind == 0
                    && !n.void
                    && !matches!(
                        n.tag.as_str(),
                        "html" | "head" | "body" | "script" | "style" | "title" | "meta" | "link"
                    )
            }) {
                app.screen = Screen::Editor;
                app.select_node(id, false);
                app.align_selected(align.trim());
            }
        }
        // QA hook: pick the first table cell and run a row/column edit so the
        // result can be captured without synthetic menu clicks.
        if let Ok(op) = std::env::var("WEBCRAFT_TABLE") {
            if let Some(cell) = app.dom.iter().position(|n| {
                n.kind == 0
                    && (n.tag.eq_ignore_ascii_case("td") || n.tag.eq_ignore_ascii_case("th"))
            }) {
                app.screen = Screen::Editor;
                app.select_node(cell, false);
                match op.trim() {
                    "insert-row-above" => app.table_insert_row(true),
                    "insert-row-below" => app.table_insert_row(false),
                    "delete-row" => app.table_delete_row(),
                    "insert-col" => app.table_insert_col(),
                    "delete-col" => app.table_delete_col(),
                    _ => {}
                }
                if let Ok(dump) = std::env::var("WEBCRAFT_TABLE_DUMP") {
                    let _ = std::fs::write(dump, app.html_text());
                }
            }
        }
        if std::env::var("WEBCRAFT_RULERS").as_deref() == Ok("1") {
            app.rulers = true;
        }
        match std::env::var("WEBCRAFT_BOTTOM").as_deref() {
            Ok(v) => {
                app.bottom_tab = v.parse().unwrap_or(0).min(2);
                app.show_dom = true;
            }
            _ => {}
        }
        match std::env::var("WEBCRAFT_RIGHT").as_deref() {
            Ok(v) => {
                app.right_tab = v.parse().unwrap_or(0).min(3);
            }
            _ => {}
        }
        if std::env::var("WEBCRAFT_FTP").as_deref() == Ok("connect") {
            app.dialog = Dialog::ConnectServer;
            app.ftp.connect(0.0);
        }
        if let Ok(dir) = std::env::var("WEBCRAFT_AI_DIR") {
            if !dir.trim().is_empty() {
                app.ai.save_dir = dir;
            }
        }
        if std::env::var("WEBCRAFT_AIBUILD").as_deref() == Ok("1") {
            app.ai.prompt = "a waxed canvas goods shop".into();
            app.ai_build();
        }
        // QA hook: open the floating AI chat on launch.
        if std::env::var("WEBCRAFT_CHAT").as_deref() == Ok("1") {
            app.chat.open = true;
        }
        // QA hook: a reply that is still arriving, for layout captures.
        if std::env::var("WEBCRAFT_AILIVE").as_deref() == Ok("1") {
            let (tx, rx) = std::sync::mpsc::channel();
            std::mem::forget(tx);
            app.chat.open = true;
            app.chat.messages.push(chat::ChatMessage {
                role: 0,
                text: "Rewrite the hero so it fits the rest of the page.".into(),
                thinking: String::new(),
                took: None,
            });
            app.chat.pending = Some(rx);
            app.chat.started = Some(std::time::Instant::now());
            app.chat.connected = true;
            app.chat.phase = 2;
            app.chat.live_think = "The page uses a narrow measure and a warm accent. I will keep both, drop the heading one step and let the paragraph breathe.".into();
            app.chat.live_text = "Here is the calmer hero:\n\n```html\n<section class=\"hero\">\n  <h1>A quieter start</h1>\n  <p>Room to breathe, and the same clear way forward.".into();
        }
        // QA hook: the assistant building, mid-stream, for layout captures.
        if std::env::var("WEBCRAFT_AIBUILDLIVE").as_deref() == Ok("1") {
            let (tx, rx) = std::sync::mpsc::channel();
            std::mem::forget(tx);
            app.dialog = Dialog::AiAssistant;
            app.ai.prompt = "a neighbourhood coffee roastery".into();
            app.ai.pending = Some(rx);
            app.ai.started = Some(std::time::Instant::now());
            app.ai.live_phase = 2;
            app.ai.live_think = "A roastery site needs warmth without noise: cream paper, a deep roast brown, one accent. Four pages, one stylesheet.".into();
            app.ai.live_text = "===FILE: index.html===\n<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n  <title>Ember & Oat</title>\n".into();
        }
        // QA hook: a sample finished reply with thinking, for layout captures.
        if std::env::var("WEBCRAFT_CHATDEMO").as_deref() == Ok("1") {
            app.chat.open = true;
            app.chat.messages.push(chat::ChatMessage {
                role: 0,
                text: "Make the hero calmer and keep the navigation where it is.".into(),
                thinking: String::new(),
                took: None,
            });
            app.chat.messages.push(chat::ChatMessage {
                role: 1,
                text: "Here is a calmer hero. The heading is smaller, the paragraph is wider, and the button keeps the same accent colour.\n\n```html\n<section class=\"hero\">\n  <h1>A quieter start</h1>\n  <p>Room to breathe, and the same clear way forward.</p>\n</section>\n```".into(),
                thinking: "The page already has a .hero section, so I only need to adjust its type scale. I will keep the existing button and navigation untouched.".into(),
                took: Some(41),
            });
        }
        match std::env::var("WEBCRAFT_DIALOG").as_deref() {
            Ok("ai") => app.dialog = Dialog::AiAssistant,
            Ok("aisave") => {
                app.ai.prompt = "a neighbourhood coffee roastery".into();
                app.open_ai_build_location();
            }
            Ok("aisettings") => app.dialog = Dialog::AiSettings,
            Ok("ftp") => app.dialog = Dialog::ConnectServer,
            Ok("servers") => app.dialog = Dialog::DefineServers,
            Ok("put") => app.dialog = Dialog::PutSite,
            Ok("git") => app.dialog = Dialog::Git,
            Ok("lint") => app.run_lint(),
            Ok("links") => app.check_links(),
            Ok("shortcuts") => app.dialog = Dialog::Shortcuts,
            Ok("snippet") => {
                app.open_snippet_dialog(None);
                if let Ok(name) = std::env::var("WEBCRAFT_SNIPPET_NAME") {
                    app.d.snip_name = name;
                }
                if let Ok(before) = std::env::var("WEBCRAFT_SNIPPET_BEFORE") {
                    app.d.snip_before = before;
                }
                if std::env::var("WEBCRAFT_SNIPPET_WRAP").as_deref() == Ok("1") {
                    app.d.snip_wrap = true;
                }
                if std::env::var("WEBCRAFT_SNIPPET_SAVE").as_deref() == Ok("1") {
                    app.save_snippet();
                }
            }
            Ok("quicktag") => {
                if app.selected.is_none() {
                    if let Some(id) = app.dom.iter().position(|n| {
                        n.kind == 0
                            && !n.void
                            && !matches!(n.tag.as_str(), "html" | "head" | "body")
                            && !n.children.is_empty()
                    }) {
                        app.select_node(id, false);
                    }
                }
                app.open_quick_tag_editor();
            }
            Ok("newdoc") => {
                app.dialog = Dialog::NewDocument;
                if std::env::var("WEBCRAFT_NEWDOC_FW").as_deref() == Ok("1") {
                    app.d.new_doc_framework = 1;
                }
            }
            Ok("newdoc-starters") => {
                app.dialog = Dialog::NewDocument;
                app.d.new_doc_tab = 1;
            }
            Ok("newdoc-sites") => {
                app.dialog = Dialog::NewDocument;
                app.d.new_doc_tab = 2;
            }
            Ok("page") => app.open_page_properties(),
            Ok("templates") => app.dialog = Dialog::Templates,
            Ok("plan") => app.open_build_plan(),
            Ok("prefs") => {
                app.dialog = Dialog::Preferences;
                if let Ok(v) = std::env::var("WEBCRAFT_PREFS_CAT") {
                    app.d.pref_cat = v
                        .parse()
                        .unwrap_or(0)
                        .min(crate::prefs::CATEGORIES.len() - 1);
                }
            }
            Ok("workspaces") => app.dialog = Dialog::ManageWorkspaces,
            Ok("customize") => app.dialog = Dialog::CustomizeWorkspace,
            Ok("import") => app.open_import_dialog(),
            Ok("photoshop") => {
                app.dialog = Dialog::PhotoshopImport;
                if let Ok(dir) = std::env::var("WEBCRAFT_PS_DIR") {
                    app.photoshop_scan(PathBuf::from(dir));
                }
                if std::env::var("WEBCRAFT_PS_IMPORT").as_deref() == Ok("1") {
                    app.photoshop_import();
                    app.mode = Mode::Design;
                }
            }
            _ => {}
        }
        if std::env::var("WEBCRAFT_SLICE").as_deref() == Ok("1") {
            if let Some(id) = app
                .dom
                .iter()
                .position(|n| n.tag.eq_ignore_ascii_case("img"))
            {
                app.select_node(id, false);
                app.convert_image_to_slice();
            }
        }
        if std::env::var("WEBCRAFT_CLOSE_ALL").as_deref() == Ok("1") {
            // QA hook: close every document at launch to land on the welcome
            // screen, the same path File › Close All uses.
            app.close_all_tabs();
        }
        app
    }

    // ------------------------------------------------------------- welcome

    pub fn save_recents(&self) {
        let _ = std::fs::create_dir_all(config_dir());
        let text = self
            .recents
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join("\n");
        let _ = std::fs::write(recents_path(), text);
    }

    pub fn push_recent(&mut self, path: &Path) {
        let path = path.to_path_buf();
        self.recents.retain(|p| p != &path);
        self.recents.insert(0, path);
        self.recents.truncate(14);
        self.save_recents();
    }

    pub fn recent_rows(&self) -> Vec<RecentRow> {
        let mut rows = Vec::new();
        let mut seen = HashSet::new();
        let mut add = |path: &Path, rows: &mut Vec<RecentRow>| {
            if !path.is_file() || !seen.insert(path.to_path_buf()) {
                return;
            }
            let name = path
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            let site = path
                .parent()
                .and_then(|p| p.file_name())
                .map(|s| s.to_string_lossy().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Local site".into());
            let size = std::fs::metadata(path)
                .map(|m| human_size(m.len()))
                .unwrap_or_else(|_| "—".into());
            let age = std::fs::metadata(path)
                .and_then(|m| m.modified())
                .map(human_age)
                .unwrap_or_else(|_| "—".into());
            let kind = path
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_else(|| "txt".into());
            rows.push(RecentRow {
                path: path.to_path_buf(),
                label: format!("{site}/{name}"),
                site,
                age,
                size,
                kind,
            });
        };
        for path in &self.recents {
            add(path, &mut rows);
        }
        if rows.is_empty() {
            for row in self.files.iter().filter(|f| !f.dir && f.kind <= 1) {
                if self.hidden_recents.contains(&row.path) {
                    continue;
                }
                add(&row.path, &mut rows);
            }
        }
        rows
    }

    pub fn create_site(&mut self) {
        let name = self.new_name.trim();
        let folder = if name.is_empty() {
            "my-first-site"
        } else {
            name
        };
        let slug: String = folder
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        let mut dir = self.new_location.join(&slug);
        let mut n = 2;
        while dir.exists() {
            dir = self.new_location.join(format!("{slug}-{n}"));
            n += 1;
        }
        if std::fs::create_dir_all(&dir).is_err() {
            self.toast("Could not create the site folder");
            return;
        }
        let (html, css, title) = crate::welcome::starter_files(folder, self.new_starter);
        let _ = std::fs::write(dir.join("index.html"), html);
        let _ = std::fs::write(dir.join("styles.css"), css);
        self.root = dir.clone();
        self.site_name = slug.clone();
        self.tabs.clear();
        self.scan_files();
        self.open_path(dir.join("index.html"));
        self.push_recent(&dir.join("index.html"));
        self.screen = Screen::Editor;
        self.show_new_site = false;
        self.toast(format!("Created {title}"));
    }

    // ------------------------------------------------------------- documents

    pub fn related_files(&mut self) -> Vec<(std::path::PathBuf, u8)> {
        let Some(tab) = self.tabs.get(self.active) else {
            return Vec::new();
        };
        let (path, kind, hash) = (tab.path.clone(), tab.kind, text_hash(&tab.text));
        if let Some(c) = &self.related_cache {
            if c.path == path
                && c.root == self.root
                && c.kind == kind
                && c.hash == hash
                && c.generation == self.css_generation
                && c.files_len == self.files.len()
            {
                return c.value.clone();
            }
        }
        let mut out: Vec<(std::path::PathBuf, u8)> = Vec::new();
        match kind {
            0 => {
                // Ask html5ever what this page actually links to instead of
                // listing every stylesheet in the site. Inline @import rules
                // count too, which is how the Silverlake page loads its CSS.
                out = site::related_files(&tab.text, &tab.path, &self.root);
            }
            1 | 2 => {
                for f in &self.files {
                    if f.dir || f.kind != 0 {
                        continue;
                    }
                    out.push((f.path.clone(), 0));
                }
            }
            _ => {}
        }
        self.related_cache = Some(RelatedCache {
            path,
            root: self.root.clone(),
            kind,
            hash,
            generation: self.css_generation,
            files_len: self.files.len(),
            value: out.clone(),
        });
        out
    }

    pub fn html_index(&self) -> Option<usize> {
        self.tabs.iter().position(|t| t.kind == 0)
    }

    pub fn preview_index(&self) -> Option<usize> {
        match self.tabs.get(self.active) {
            Some(t) if t.kind == 0 => Some(self.active),
            _ => self.html_index(),
        }
    }

    pub fn preview_html(&self) -> String {
        self.preview_index()
            .and_then(|i| self.tabs.get(i))
            .map(|t| t.text.clone())
            .unwrap_or_default()
    }

    /// The page the live view should paint when it is PHP: run the template in
    /// process and return the HTML the visitor would receive. Plain pages pass
    /// through unchanged. The last render is cached, keyed by the file text,
    /// so repaints do not re-run side-effect-free template code every frame.
    pub fn preview_render_html(&self) -> String {
        let Some(i) = self.preview_index() else {
            return String::new();
        };
        let Some(tab) = self.tabs.get(i) else {
            return String::new();
        };
        let path = tab.path.clone();
        let text = tab.text.clone();
        if !php::is_php_page(&path) && !php::contains_php(&text) {
            return text;
        }
        let mut hasher = DefaultHasher::new();
        path.hash(&mut hasher);
        text.hash(&mut hasher);
        self.edit_generation.hash(&mut hasher);
        let key = hasher.finish();
        if let Some(cached) = self.php_preview.borrow().as_ref() {
            if cached.path == path && cached.key == key {
                return cached.html.clone();
            }
        }
        let root = if path.starts_with(&self.root) {
            self.root.clone()
        } else {
            path.parent()
                .map(|p| p.to_path_buf())
                .unwrap_or_else(|| self.root.clone())
        };
        let rendered = php::render(&text, &path, &root);
        let html = rendered.html.clone();
        *self.php_preview.borrow_mut() = Some(PhpPreview {
            path,
            key,
            html: html.clone(),
            notices: rendered.notices,
        });
        html
    }

    /// The active document, when it is PHP (by extension or by an embedded
    /// block). The live view renders these instead of showing placeholders.
    pub fn php_page_path(&self) -> Option<PathBuf> {
        self.preview_index()
            .and_then(|i| self.tabs.get(i))
            .filter(|t| php::is_php_page(&t.path) || php::contains_php(&t.text))
            .map(|t| t.path.clone())
    }

    /// Things the in-process renderer could not do (database calls, full
    /// regular expressions, file writes). Empty when the whole page ran.
    pub fn php_preview_notices(&self) -> Vec<String> {
        let _ = self.preview_render_html();
        self.php_preview
            .borrow()
            .as_ref()
            .map(|c| c.notices.clone())
            .unwrap_or_default()
    }

    /// The document the live view is showing, when it is a server-side page.
    /// PHP is rendered in process; ASP/JSP/CFM pages still keep their HTML half
    /// and show the testing-server notice.
    pub fn preview_server_path(&self) -> Option<PathBuf> {
        self.preview_index()
            .and_then(|i| self.tabs.get(i))
            .filter(|t| site::is_server_page(&t.path) && !php::is_php_page(&t.path))
            .map(|t| t.path.clone())
    }

    /// Stylesheet text the live view should apply: the page's linked stylesheets
    /// (read from disk), every open CSS file, and the contents of any inline
    /// `<style>` blocks in the active document.
    pub fn composite_css(&self) -> String {
        let html = self.preview_render_html();
        let doc_path = self
            .preview_index()
            .and_then(|i| self.tabs.get(i))
            .map(|t| t.path.as_path());
        let (linked, _) = crate::preview::linked_stylesheets_cached(
            &html,
            doc_path,
            &self.root,
            self.css_generation,
        );
        let mut css = linked;
        for tab in self.tabs.iter().filter(|t| t.kind == 1) {
            css.push_str(&tab.text);
            css.push('\n');
        }
        css.push_str(&inline_styles(&html));
        css
    }

    pub fn reload(&mut self) {
        self.edit_generation = self.edit_generation.wrapping_add(1);
        // A pasted page can be hundreds of kilobytes. Parsing it on every
        // keystroke is what made the window stop responding, so large
        // documents wait for a short pause and are parsed once.
        if self.preview_html().len() > LARGE_DOC {
            self.parse_pending = true;
            return;
        }
        self.parse_pending = false;
        self.reload_now();
    }

    fn reload_now(&mut self) {
        let mut html = self.preview_html();
        // The DOM inspector works on the markup half of a server page. PHP,
        // JSP/ASP, ColdFusion and SSI blocks are blanked with the same byte
        // length so they do not turn into fake elements, while the live canvas
        // still gets the rendered page separately.
        if self
            .preview_index()
            .and_then(|i| self.tabs.get(i))
            .map(|t| php::is_php_page(&t.path) || site::contains_server_code(&t.text))
            .unwrap_or(false)
        {
            html = site::mask_server_code(&html);
        }
        let (nodes, errors) = api_dom(&html);
        self.dom = nodes;
        self.dom_errors = errors;
        if let Some(id) = self.selected {
            if id >= self.dom.len() {
                self.selected = None;
                self.show_props = true;
            }
        }
        // Recompute the AP list once per parse, not once per painted frame.
        self.ap_cache = self.ap_elements();
    }

    pub fn html_text(&self) -> String {
        self.preview_html()
    }

    /// The single transaction path for canvas/layer mutations. Every visual
    /// edit (drag, resize, duplicate, delete, inspector change) lands here, so
    /// one history entry and one source change are recorded per user action.
    pub fn set_html(&mut self, text: String) {
        if let Some(i) = self.preview_index() {
            let before = self.tabs[i].text.clone();
            if before == text {
                return;
            }
            self.push_undo(i, &before, &text);
            self.tabs[i].text = text;
            self.tabs[i].tokens_stale = true;
            self.reload();
        }
    }

    pub fn select_node(&mut self, id: usize, reveal: bool) {
        if id >= self.dom.len() {
            return;
        }
        self.selected = Some(id);
        let node = &self.dom[id];
        self.id_buf = attr(node, "id").unwrap_or_default();
        self.class_buf = attr(node, "class").unwrap_or_default();
        self.text_buf = node.text.clone();
        if let Some(v) =
            attr(node, "class").and_then(|c| c.split_whitespace().next().map(str::to_string))
        {
            self.css_sel = format!(".{v}");
        } else if let Some(v) = attr(node, "id") {
            self.css_sel = format!("#{v}");
        } else if node.kind == 0 {
            self.css_sel = node.tag.clone();
        }
        if reveal {
            self.reveal = Some((node.start, node.open_end.max(node.start + 1)));
            let html = self.html_text();
            self.scroll_line = Some(line_of(&html, node.start));
        }
        self.load_position_buffers(id);
    }

    /// Edit › Select Parent Tag.
    pub fn select_parent_element(&mut self) {
        let Some(id) = self.selected else { return };
        let parent = self.dom.get(id).map(|n| n.parent).unwrap_or(-1);
        if parent >= 0 {
            self.select_node(parent as usize, true);
        } else {
            self.toast("The selection is already at the top of the document.");
        }
    }

    /// Edit › Select Child (first child element).
    pub fn select_first_child(&mut self) {
        let Some(id) = self.selected else { return };
        if let Some(&child) = self.dom.get(id).and_then(|n| n.children.first()) {
            self.select_node(child, true);
        } else {
            self.toast("That element has no child elements.");
        }
    }

    /// Fill the position fields from inline styles, then matched CSS rules.
    pub fn load_position_buffers(&mut self, id: usize) {
        let Some(node) = self.dom.get(id).cloned() else {
            return;
        };
        let css = self.composite_css();
        let mut pairs: Vec<(String, String)> = Vec::new();
        if let Some(v) = attr(&node, "id") {
            pairs.extend(dw_engine::api_css_props(&css, &format!("#{v}")));
        }
        if let Some(v) = attr(&node, "class") {
            for class in v.split_whitespace() {
                pairs.extend(dw_engine::api_css_props(&css, &format!(".{class}")));
            }
        }
        pairs.extend(dw_engine::api_css_props(&css, &node.tag));
        pairs.extend(dw_engine::api_inline_style(&node));

        let mut position = String::from("static");
        let mut left = String::new();
        let mut top = String::new();
        let mut width = String::new();
        let mut height = String::new();
        let mut font = String::new();
        let mut font_size = String::new();
        let mut color = String::new();
        let mut bg = String::new();
        let mut margin = String::new();
        let mut padding = String::new();
        let mut align = String::new();
        let mut weight = String::new();
        let mut line_height = String::new();
        let mut letter = String::new();
        let mut transform = String::new();
        let mut valign = String::new();
        for (prop, value) in pairs {
            match prop.to_ascii_lowercase().as_str() {
                "position" => position = value,
                "left" => left = value,
                "top" => top = value,
                "width" => width = value,
                "height" => height = value,
                "font-family" => font = value,
                "font-size" => font_size = value,
                "color" => color = value,
                "background-color" | "background" => {
                    if bg.is_empty() {
                        bg = value;
                    }
                }
                "margin" => margin = value,
                "padding" => padding = value,
                "text-align" => align = value,
                "font-weight" => weight = value,
                "line-height" => line_height = value,
                "letter-spacing" => letter = value,
                "text-transform" => transform = value,
                "vertical-align" => valign = value,
                _ => {}
            }
        }
        self.pos_position = position;
        self.pos_left = left;
        self.pos_top = top;
        self.pos_w = width;
        self.pos_h = height;
        self.bar_font = font;
        self.bar_font_size = font_size;
        self.bar_color = color;
        self.bar_bg = bg;
        self.bar_margin = margin;
        self.bar_padding = padding;
        self.bar_align = align;
        self.bar_weight = weight;
        self.bar_line_height = line_height;
        self.bar_letter = letter;
        self.bar_transform = transform;
        self.bar_valign = valign;
        self.bar_href = attr(&node, "href").unwrap_or_default();
        self.bar_title = attr(&node, "title").unwrap_or_default();
        self.bar_target = attr(&node, "target").unwrap_or_default();
        self.bar_li = if node.tag.eq_ignore_ascii_case("li") {
            attr(&node, "value").unwrap_or_default()
        } else {
            String::new()
        };
    }

    /// Resolved position plus any explicit left/top for an element.
    fn element_position(&self, id: usize) -> (String, Option<f32>, Option<f32>) {
        let css = self.composite_css();
        self.element_position_css(id, &css)
    }

    fn element_position_css(&self, id: usize, css: &str) -> (String, Option<f32>, Option<f32>) {
        let Some(node) = self.dom.get(id) else {
            return ("static".into(), None, None);
        };
        let mut pairs: Vec<(String, String)> = Vec::new();
        if let Some(v) = attr(node, "id") {
            pairs.extend(dw_engine::api_css_props(css, &format!("#{v}")));
        }
        if let Some(v) = attr(node, "class") {
            for class in v.split_whitespace() {
                pairs.extend(dw_engine::api_css_props(css, &format!(".{class}")));
            }
        }
        pairs.extend(dw_engine::api_css_props(css, &node.tag));
        pairs.extend(dw_engine::api_inline_style(node));
        let mut position = String::from("static");
        let mut left = None;
        let mut top = None;
        for (prop, value) in pairs {
            match prop.to_ascii_lowercase().as_str() {
                "position" => position = value,
                "left" => left = px_value(&value),
                "top" => top = px_value(&value),
                _ => {}
            }
        }
        (position, left, top)
    }

    /// Every absolutely positioned element, in document order.
    pub fn ap_elements(&self) -> Vec<(usize, String, String, String)> {
        let css = self.composite_css();
        let mut out = Vec::new();
        for (id, node) in self.dom.iter().enumerate() {
            if node.kind != 0 {
                continue;
            }
            let (position, left, top) = self.element_position_css(id, &css);
            if position == "absolute" || position == "fixed" {
                let name = attr(node, "id").unwrap_or_else(|| format!("<{}>", node.tag));
                let left = left
                    .map(|v| format!("{v:.0}px"))
                    .unwrap_or_else(|| "auto".into());
                let top = top
                    .map(|v| format!("{v:.0}px"))
                    .unwrap_or_else(|| "auto".into());
                out.push((id, name, left, top));
            }
        }
        out
    }

    pub fn node_label(&self, id: usize) -> String {
        let Some(n) = self.dom.get(id) else {
            return String::new();
        };
        if n.kind == 1 {
            return "#text".into();
        }
        let mut s = n.tag.clone();
        if let Some(v) = attr(n, "id") {
            s.push('#');
            s.push_str(&v);
        }
        if let Some(v) = attr(n, "class") {
            if let Some(first) = v.split_whitespace().next() {
                s.push('.');
                s.push_str(first);
            }
        }
        if n.kind == 2 {
            s = format!("#{}", n.tag);
        }
        s
    }

    pub fn node_chain(&self, id: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let mut cur = Some(id);
        let mut guard = 0;
        while let Some(n) = cur {
            if let Some(node) = self.dom.get(n) {
                if node.kind == 0 {
                    out.push(n);
                }
                cur = if node.parent >= 0 {
                    Some(node.parent as usize)
                } else {
                    None
                };
            } else {
                break;
            }
            guard += 1;
            if guard > 40 {
                break;
            }
        }
        out.reverse();
        out
    }

    pub fn node_path(&self, id: usize) -> String {
        let mut parts = Vec::new();
        let mut cur = Some(id);
        let mut guard = 0;
        while let Some(n) = cur {
            if let Some(node) = self.dom.get(n) {
                if node.kind == 0 {
                    parts.push(node.tag.clone());
                }
                cur = if node.parent >= 0 {
                    Some(node.parent as usize)
                } else {
                    None
                };
            } else {
                break;
            }
            guard += 1;
            if guard > 40 {
                break;
            }
        }
        parts.reverse();
        parts.join(" › ")
    }

    pub fn apply_attributes(&mut self) {
        let Some(id) = self.selected else { return };
        let mut html = self.html_text();
        let node = self.dom.get(id).cloned();
        let Some(node) = node else { return };
        let old_id = attr(&node, "id").unwrap_or_default();
        let old_class = attr(&node, "class").unwrap_or_default();
        let new_id = self.id_buf.trim().to_string();
        let new_class = self.class_buf.trim().to_string();
        if new_id != old_id {
            if new_id.is_empty() {
                html = dw_engine::api_set_attr(&html, id, "id", "");
            } else {
                html = dw_engine::api_set_attr(&html, id, "id", &new_id);
            }
        }
        if new_class != old_class {
            html = dw_engine::api_set_attr(&html, id, "class", &new_class);
        }
        self.set_html(html);
        self.toast("Attributes updated");
    }

    /// True when the element's source span contains PHP, JSP/ASP, ColdFusion
    /// or SSI code. Visual text edits refuse to replace those blocks.
    fn node_holds_server_code(&self, id: usize) -> bool {
        let Some(node) = self.dom.get(id) else {
            return false;
        };
        let text = self.html_text();
        text.get(node.start..node.end)
            .map(site::contains_server_code)
            .unwrap_or(false)
    }

    pub fn apply_text(&mut self) {
        let Some(id) = self.selected else { return };
        if self.node_holds_server_code(id) {
            self.toast("Server code is preserved here — edit the block in Code view");
            return;
        }
        let html = dw_engine::api_set_text(&self.html_text(), id, &self.text_buf);
        self.set_html(html);
        self.toast("Text content updated");
    }

    /// Write the X/Y/W/H fields into the element's inline style.
    pub fn apply_position(&mut self) {
        let Some(id) = self.selected else {
            self.toast("Select an element first");
            return;
        };
        let mut html = self.html_text();
        for (prop, value) in [
            ("position", self.pos_position.as_str()),
            ("left", self.pos_left.as_str()),
            ("top", self.pos_top.as_str()),
            ("width", self.pos_w.as_str()),
            ("height", self.pos_h.as_str()),
        ] {
            let value = value.trim();
            if value.is_empty() {
                continue;
            }
            html = dw_engine::api_style_set(&html, id, prop, value);
        }
        self.set_html(html);
        self.load_position_buffers(id);
        self.toast("Position updated");
    }

    /// Move the selected element by a page-space delta, using its current
    /// positioning mode so normal flow elements stay in flow.
    pub fn move_selected_by(&mut self, dx: f32, dy: f32) {
        let Some(id) = self.selected else { return };
        let (position, left, top) = self.element_position(id);
        let absolute = position == "absolute" || position == "fixed";
        let (base_left, base_top) = if absolute {
            let page = self
                .preview_boxes
                .iter()
                .find(|b| b.node == id)
                .map(|b| b.page_rect)
                .unwrap_or(egui::Rect::NOTHING);
            let parent = self.dom.get(id).map(|n| n.parent).unwrap_or(-1);
            let origin = if parent >= 0 {
                self.preview_boxes
                    .iter()
                    .find(|b| b.node == parent as usize)
                    .map(|b| b.page_rect.min)
                    .unwrap_or(egui::Pos2::ZERO)
            } else {
                egui::Pos2::ZERO
            };
            (
                left.unwrap_or(page.left() - origin.x),
                top.unwrap_or(page.top() - origin.y),
            )
        } else {
            (left.unwrap_or(0.0), top.unwrap_or(0.0))
        };
        let mode = match position.as_str() {
            "absolute" => 1,
            "fixed" => 2,
            _ => 0,
        };
        let html = dw_engine::api_move(&self.html_text(), id, dx, dy, mode, base_left, base_top);
        self.set_html(html);
        self.load_position_buffers(id);
        self.toast(format!("Moved {dx:.0}px × {dy:.0}px"));
    }

    /// Convert the selected element into an absolutely positioned AP Div,
    /// keeping the size and place it currently occupies on the page.
    pub fn make_ap_div(&mut self) {
        let Some(id) = self.selected else {
            self.toast("Select an element first");
            return;
        };
        let page = self
            .preview_boxes
            .iter()
            .find(|b| b.node == id)
            .map(|b| b.page_rect);
        let parent = self.dom.get(id).map(|n| n.parent).unwrap_or(-1);
        let origin = if parent >= 0 {
            self.preview_boxes
                .iter()
                .find(|b| b.node == parent as usize)
                .map(|b| b.page_rect.min)
                .unwrap_or(egui::Pos2::ZERO)
        } else {
            egui::Pos2::ZERO
        };
        let (left, top, width, height) = page
            .map(|r| {
                (
                    r.left() - origin.x,
                    r.top() - origin.y,
                    r.width(),
                    r.height(),
                )
            })
            .unwrap_or((24.0, 24.0, 280.0, 168.0));
        let html = dw_engine::api_make_ap(&self.html_text(), id, left, top, width, height);
        self.set_html(html);
        self.load_position_buffers(id);
        self.toast("Element is now an AP Div");
    }

    /// Add a new AP Div at the end of <body>, ready to drag.
    pub fn new_ap_div(&mut self) {
        let Some(body) = self
            .dom
            .iter()
            .position(|n| n.kind == 0 && n.tag.eq_ignore_ascii_case("body"))
        else {
            self.toast("This page has no body element");
            return;
        };
        let mut used = HashSet::new();
        for node in &self.dom {
            if let Some(v) = attr(node, "id") {
                used.insert(v);
            }
        }
        let mut num = 1;
        while used.contains(&format!("apDiv{num}")) {
            num += 1;
        }
        let name = format!("apDiv{num}");
        let left = 48 + (num - 1) * 18;
        let top = 48 + (num - 1) * 18;
        let snippet = format!(
            "<div id=\"{name}\" class=\"ap-div\" style=\"position:absolute;left:{left}px;top:{top}px;width:280px;height:168px;background:#ffffff;border:1px solid #c9bfae;box-shadow:0 8px 22px rgba(34,32,29,.16);padding:14px;box-sizing:border-box;z-index:{};\"><p style=\"margin:0 0 6px;font-weight:bold;\">{name}</p><p style=\"margin:0;font-size:12px;line-height:1.45;\">Drag this panel to position it. Its coordinates are written into the page source.</p></div>",
            num + 1
        );
        let html = dw_engine::api_insert_html(&self.html_text(), body, &snippet, true);
        self.set_html(html);
        if let Some(id) = self
            .dom
            .iter()
            .position(|n| n.kind == 0 && attr(n, "id").as_deref() == Some(name.as_str()))
        {
            self.select_node(id, true);
        }
        self.toast(format!("{name} added — drag it in the live view"));
    }

    /// Text that sits directly inside an element, suitable for inline editing.
    pub fn element_text(&self, id: usize) -> String {
        let Some(node) = self.dom.get(id) else {
            return String::new();
        };
        let mut out = String::new();
        for child in &node.children {
            let n = &self.dom[*child];
            if n.kind == 1 {
                out.push_str(&n.text);
            } else if n.kind == 0 && n.tag == "br" {
                out.push('\n');
            }
        }
        decode_entities(&out)
    }

    /// Only edit in place when the element holds nothing but text and breaks,
    /// so nested markup is never destroyed by a small word change.
    pub fn is_text_editable(&self, id: usize) -> bool {
        let Some(node) = self.dom.get(id) else {
            return false;
        };
        !node.children.is_empty()
            && node.children.iter().all(|c| {
                let n = &self.dom[*c];
                n.kind == 1 || (n.kind == 0 && n.tag == "br")
            })
    }

    /// The CSS font-size that applies to an element, in screen pixels at the
    /// current preview zoom, so the inline editor matches the page's type.
    fn inline_font_size(&self, id: usize) -> Option<f32> {
        let node = self.dom.get(id)?;
        let css = self.composite_css();
        let selectors = [
            attr(node, "id").map(|v| format!("#{v}")),
            attr(node, "class").and_then(|v| v.split_whitespace().next().map(|c| format!(".{c}"))),
            Some(node.tag.clone()),
        ];
        let mut size = None;
        for selector in selectors.into_iter().flatten() {
            for (prop, value) in dw_engine::api_css_props(&css, &selector) {
                if prop.eq_ignore_ascii_case("font-size") {
                    size = crate::px_value(&value);
                }
            }
        }
        for (prop, value) in dw_engine::api_inline_style(node) {
            if prop.eq_ignore_ascii_case("font-size") {
                size = crate::px_value(&value);
            }
        }
        size.map(|s| (s * self.preview_scale).clamp(11.0, 48.0))
    }

    pub fn begin_inline_edit(&mut self, id: usize, rect: egui::Rect) {
        if !self.is_text_editable(id) {
            self.select_node(id, false);
            self.toast("Nested markup: edit its text in the Properties panel");
            return;
        }
        self.select_node(id, false);
        let font = self
            .inline_font_size(id)
            .unwrap_or_else(|| (rect.height() * 0.65).clamp(11.0, 24.0));
        self.inline_edit = Some(InlineEdit {
            node: id,
            text: self.element_text(id),
            rect,
            font,
            focus: true,
        });
    }

    pub fn commit_inline_edit(&mut self) {
        let Some(edit) = self.inline_edit.take() else {
            return;
        };
        if self.node_holds_server_code(edit.node) {
            self.toast("Server code is preserved — edit this block in Code view");
            return;
        }
        let text = escape_html(&edit.text).replace('\n', "<br />");
        let html = dw_engine::api_set_inner(&self.html_text(), edit.node, &text);
        self.set_html(html);
        self.load_position_buffers(edit.node);
        self.toast("Text updated");
    }

    pub fn cancel_inline_edit(&mut self) {
        self.inline_edit = None;
    }

    /// Pick a picture, copy it into the site and point the selected <img> at it.
    pub fn replace_selected_image(&mut self) {
        let Some(id) = self.selected else {
            return;
        };
        if self
            .dom
            .get(id)
            .map(|n| !n.tag.eq_ignore_ascii_case("img"))
            .unwrap_or(true)
        {
            self.toast("Select an image first");
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .set_directory(&self.root)
            .add_filter("Images", &["png", "jpg", "jpeg", "webp", "gif"])
            .pick_file()
        else {
            return;
        };
        let assets = self.root.join("Assets");
        if std::fs::create_dir_all(&assets).is_err() {
            self.toast("Could not create the Assets folder");
            return;
        }
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "image.png".into());
        let dest = assets.join(&name);
        if std::fs::copy(&path, &dest).is_err() {
            self.toast("Could not copy the image into the site");
            return;
        }
        let rel = format!("Assets/{name}");
        let html = dw_engine::api_set_attr(&self.html_text(), id, "src", &rel);
        self.set_html(html);
        self.textures.clear();
        self.scan_files();
        self.toast(format!("Image replaced with {name}"));
    }

    /// Turn an `<img>` into a `<div>` painted with the same picture as a CSS
    /// background, so text and overlays can sit on top of the slice.
    pub fn convert_image_to_slice(&mut self) {
        let Some(id) = self.selected else { return };
        let html = self.html_text();
        let Some(node) = self.dom.get(id) else { return };
        if !node.tag.eq_ignore_ascii_case("img") {
            self.toast("Select an image first");
            return;
        }
        if node.end <= node.start || node.end > html.len() {
            return;
        }
        let src = attr(node, "src").unwrap_or_default();
        if src.trim().is_empty() {
            self.toast("This image has no source to reuse");
            return;
        }
        let mut w = attr(node, "width").and_then(|v| px_value(&v));
        let mut h = attr(node, "height").and_then(|v| px_value(&v));
        if w.is_none() || h.is_none() {
            let base = self
                .tabs
                .get(self.active)
                .and_then(|t| t.path.parent().map(|p| p.to_path_buf()))
                .unwrap_or_else(|| self.root.clone());
            let relative = base.join(src.trim_start_matches('/'));
            if let Ok((iw, ih)) = image::image_dimensions(&relative) {
                w.get_or_insert(iw as f32);
                h.get_or_insert(ih as f32);
            }
        }
        let (start, end) = (node.start, node.end);
        let class = attr(node, "class").filter(|c| !c.trim().is_empty());
        let mut style =
            String::from("display:block;background-repeat:no-repeat;background-position:left top;");
        if let Some(w) = w {
            style.push_str(&format!("width:{}px;", w.round() as i32));
        }
        if let Some(h) = h {
            style.push_str(&format!("height:{}px;", h.round() as i32));
        }
        style.push_str(&format!("background-image:url('{}');", src.trim()));
        let class_attr = match class {
            Some(c) => format!(" class=\"{c}\""),
            None => String::new(),
        };
        let replacement = format!("<div{class_attr} style=\"{style}\"></div>");
        let updated = format!("{}{}{}", &html[..start], replacement, &html[end..]);
        self.set_html(updated);
        self.toast("Image is now an editable CSS background slice");
    }

    pub fn add_attribute(&mut self) {
        let Some(id) = self.selected else { return };
        let name = self.attr_name.trim();
        if name.is_empty() {
            self.toast("Give the attribute a name first");
            return;
        }
        let html = dw_engine::api_set_attr(&self.html_text(), id, name, self.attr_value.trim());
        self.set_html(html);
        self.attr_name.clear();
        self.attr_value.clear();
        self.toast("Attribute added");
    }

    pub fn delete_selected(&mut self) {
        let Some(id) = self.selected else { return };
        if id == 0 {
            self.toast("The root element cannot be deleted");
            return;
        }
        let parent = self.dom.get(id).map(|n| n.parent).unwrap_or(-1);
        let html = dw_engine::api_remove_node(&self.html_text(), id);
        self.set_html(html);
        if parent >= 0 {
            let p = parent as usize;
            if p < self.dom.len() {
                self.select_node(p, true);
            }
        } else {
            self.selected = None;
        }
        self.toast("Element deleted");
    }

    pub fn duplicate_selected(&mut self) {
        let Some(id) = self.selected else { return };
        let html = dw_engine::api_duplicate(&self.html_text(), id);
        self.set_html(html);
        self.toast("Element duplicated");
    }

    // -------------------------------------------------------- table editing

    /// The row that contains the selection, walking up through cells and text.
    fn nearest_row(&self) -> Option<usize> {
        let mut id = self.selected?;
        loop {
            let node = self.dom.get(id)?;
            if node.kind == 0 && node.tag.eq_ignore_ascii_case("tr") {
                return Some(id);
            }
            if node.parent < 0 {
                return None;
            }
            id = node.parent as usize;
        }
    }

    /// The cell (td/th) that contains the selection.
    fn nearest_cell(&self) -> Option<usize> {
        let mut id = self.selected?;
        loop {
            let node = self.dom.get(id)?;
            if node.kind == 0
                && (node.tag.eq_ignore_ascii_case("td") || node.tag.eq_ignore_ascii_case("th"))
            {
                return Some(id);
            }
            if node.parent < 0 {
                return None;
            }
            id = node.parent as usize;
        }
    }

    /// The table a row belongs to.
    fn table_of_row(&self, row: usize) -> Option<usize> {
        let mut id = self.dom.get(row)?.parent;
        while id >= 0 {
            let node = self.dom.get(id as usize)?;
            if node.kind == 0 && node.tag.eq_ignore_ascii_case("table") {
                return Some(id as usize);
            }
            id = node.parent;
        }
        None
    }

    /// Every row of `table`, in document order, skipping nested tables.
    fn table_rows(&self, table: usize) -> Vec<usize> {
        let mut rows = Vec::new();
        let mut stack = vec![table];
        while let Some(id) = stack.pop() {
            let Some(node) = self.dom.get(id) else {
                continue;
            };
            for &child in &node.children {
                let Some(n) = self.dom.get(child) else {
                    continue;
                };
                if n.kind != 0 {
                    continue;
                }
                if n.tag.eq_ignore_ascii_case("table") {
                    continue;
                }
                if n.tag.eq_ignore_ascii_case("tr") {
                    rows.push(child);
                }
                stack.push(child);
            }
        }
        rows.sort_by_key(|&id| self.dom.get(id).map(|n| n.start).unwrap_or(0));
        rows
    }

    /// The cells of one row, in document order.
    fn row_cells(&self, row: usize) -> Vec<usize> {
        self.dom
            .get(row)
            .map(|node| {
                node.children
                    .iter()
                    .copied()
                    .filter(|&c| {
                        let n = &self.dom[c];
                        n.kind == 0
                            && (n.tag.eq_ignore_ascii_case("td")
                                || n.tag.eq_ignore_ascii_case("th"))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Whitespace before `offset` on its line, used to indent inserted rows.
    fn line_indent_at(&self, html: &str, offset: usize) -> String {
        let offset = offset.min(html.len());
        let start = html[..offset].rfind('\n').map(|i| i + 1).unwrap_or(0);
        html[start..offset]
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect()
    }

    /// Put the selection on the `tr` (or td/th) that contains `offset` after a
    /// source edit has renumbered the nodes.
    fn focus_tag_at(&mut self, offset: usize, tags: &[&str]) {
        let html = self.html_text();
        if offset >= html.len() {
            return;
        }
        let mut id = dw_engine::api_select_at(&html, offset);
        loop {
            let Some(node) = self.dom.get(id) else { return };
            if node.kind == 0 && tags.iter().any(|t| node.tag.eq_ignore_ascii_case(t)) {
                self.select_node(id, true);
                return;
            }
            if node.parent < 0 {
                return;
            }
            id = node.parent as usize;
        }
    }

    /// Format › Table › Insert Row Above / Below.
    pub fn table_insert_row(&mut self, above: bool) {
        let Some(row_id) = self.nearest_row() else {
            self.toast("Click inside a table first");
            return;
        };
        let html = self.html_text();
        let Some(row) = self.dom.get(row_id).cloned() else {
            return;
        };
        let cells = self.row_cells(row_id);
        let count = cells.len().max(1);
        let is_first_row = self
            .table_of_row(row_id)
            .map(|t| self.table_rows(t).first() == Some(&row_id))
            .unwrap_or(false);
        // Copy the neighbouring row's cell tag, but a new row under a header
        // row is a data row, so it uses td.
        let tag = cells
            .first()
            .and_then(|&c| self.dom.get(c))
            .map(|c| c.tag.clone())
            .filter(|t| t.eq_ignore_ascii_case("th"))
            .filter(|_| above || !is_first_row)
            .unwrap_or_else(|| "td".to_string());
        let indent = self.line_indent_at(&html, row.start);
        let mut body = String::from("<tr>");
        for _ in 0..count {
            body.push('<');
            body.push_str(&tag);
            body.push_str(">&nbsp;</");
            body.push_str(&tag);
            body.push('>');
        }
        body.push_str("</tr>");
        let at = if above { row.start } else { row.end };
        let at = at.min(html.len());
        // Above: close the new row and re-open the indent for the old row.
        // Below: start a new line before the new row.
        let insert = if above {
            format!("{body}\n{indent}")
        } else {
            format!("\n{indent}{body}")
        };
        let probe = if above {
            at + 1
        } else {
            at + 1 + indent.len() + 1
        };
        let mut out = html;
        out.insert_str(at, &insert);
        self.set_html(out);
        self.focus_tag_at(probe, &["tr"]);
        self.toast(if above {
            "Row inserted above"
        } else {
            "Row inserted below"
        });
    }

    /// Format › Table › Delete Row. The last remaining row is kept.
    pub fn table_delete_row(&mut self) {
        let Some(row_id) = self.nearest_row() else {
            self.toast("Click inside a table first");
            return;
        };
        if let Some(table) = self.table_of_row(row_id) {
            if self.table_rows(table).len() <= 1 {
                self.toast("A table needs at least one row");
                return;
            }
        }
        let html = self.html_text();
        let Some(row) = self.dom.get(row_id).cloned() else {
            return;
        };
        // Take the newline and indentation with a row that sits on its own line
        // so deleting does not leave a blank line behind.
        let start = html[..row.start.min(html.len())]
            .rfind('\n')
            .filter(|&nl| html[nl + 1..row.start].trim().is_empty())
            .unwrap_or(row.start);
        let mut out = html;
        out.replace_range(start..row.end.min(out.len()), "");
        self.set_html(out);
        self.focus_tag_at(start, &["tr", "table"]);
        self.toast("Row deleted");
    }

    /// Format › Table › Insert Column. A cell is added after the selected
    /// column in every row, keeping the table rectangular.
    pub fn table_insert_col(&mut self) {
        let Some(cell_id) = self.nearest_cell() else {
            self.toast("Click inside a table cell first");
            return;
        };
        let Some(row_id) = self.nearest_row() else {
            return;
        };
        let Some(table) = self.table_of_row(row_id) else {
            return;
        };
        let index = self
            .row_cells(row_id)
            .iter()
            .position(|&c| c == cell_id)
            .unwrap_or(0);
        let html = self.html_text();
        let mut edits: Vec<(usize, String)> = Vec::new();
        for row in self.table_rows(table) {
            let cells = self.row_cells(row);
            if cells.len() > index {
                let anchor = self.dom[cells[index]].clone();
                let tag = if anchor.tag.eq_ignore_ascii_case("th") {
                    "th"
                } else {
                    "td"
                };
                edits.push((anchor.end, format!("<{tag}>&nbsp;</{tag}>")));
            } else if let Some(node) = self.dom.get(row) {
                edits.push((node.inner_end, "<td>&nbsp;</td>".to_string()));
            }
        }
        if edits.is_empty() {
            return;
        }
        edits.sort_by_key(|(at, _)| *at);
        let mut out = html;
        for (at, text) in edits.into_iter().rev() {
            if at <= out.len() {
                out.insert_str(at, &text);
            }
        }
        let anchor = self
            .row_cells(row_id)
            .get(index)
            .copied()
            .unwrap_or(cell_id);
        let probe = self.dom.get(anchor).map(|n| n.start).unwrap_or(0);
        self.set_html(out);
        self.focus_tag_at(probe, &["td", "th"]);
        self.toast("Column inserted to the right");
    }

    /// Format › Table › Delete Column. The table's last column is kept.
    pub fn table_delete_col(&mut self) {
        let Some(cell_id) = self.nearest_cell() else {
            self.toast("Click inside a table cell first");
            return;
        };
        let Some(row_id) = self.nearest_row() else {
            return;
        };
        let Some(table) = self.table_of_row(row_id) else {
            return;
        };
        let index = self
            .row_cells(row_id)
            .iter()
            .position(|&c| c == cell_id)
            .unwrap_or(0);
        let rows = self.table_rows(table);
        if rows.iter().all(|&r| self.row_cells(r).len() <= 1) {
            self.toast("A table needs at least one column");
            return;
        }
        let html = self.html_text();
        let mut ranges: Vec<(usize, usize)> = Vec::new();
        for row in rows {
            let cells = self.row_cells(row);
            if let Some(&target) = cells.get(index) {
                if let Some(node) = self.dom.get(target) {
                    ranges.push((node.start, node.end));
                }
            }
        }
        if ranges.is_empty() {
            return;
        }
        let mut out = html;
        ranges.sort_by_key(|(start, _)| *start);
        for (start, end) in ranges.into_iter().rev() {
            if end <= out.len() {
                out.replace_range(start..end, "");
            }
        }
        let probe = self.dom.get(cell_id).map(|n| n.start).unwrap_or(0);
        self.set_html(out);
        self.focus_tag_at(probe, &["td", "th", "table"]);
        self.toast("Column deleted");
    }

    pub fn insert_html(&mut self, snippet: &str) {
        let id = match self.selected {
            Some(id) if self.dom.get(id).map(|n| n.kind == 0).unwrap_or(false) => id,
            _ => self
                .dom
                .iter()
                .position(|n| n.kind == 0 && n.tag.eq_ignore_ascii_case("body"))
                .or_else(|| self.dom.iter().position(|n| n.kind == 0))
                .unwrap_or(0),
        };
        let html = dw_engine::api_insert_html(&self.html_text(), id, snippet, true);
        self.set_html(html);
        self.toast("Element inserted");
    }

    /// Write the CSS panel's property into the rule that actually wins for the
    /// selected element (specificity-aware), falling back to an inline style or
    /// the first stylesheet — mirrors the website's cascade fix.
    pub fn apply_css(&mut self) {
        let selector = self.css_sel.trim().to_string();
        let prop = self.css_prop.trim().to_string();
        let value = self.css_value.trim().to_string();
        if selector.is_empty() || prop.is_empty() {
            self.toast("Selector and property are required");
            return;
        }
        if let Some(id) = self.selected {
            let mut winner: Option<(usize, dw_engine::NRule, (u32, u32, u32))> = None;
            for (i, tab) in self.tabs.iter().enumerate().filter(|&(_, t)| t.kind == 1) {
                for rule in dw_engine::api_css_rules(&tab.text) {
                    if crate::preview::selector_matches(&self.dom, id, &rule.selector) {
                        let spec = specificity_of(&rule.selector);
                        let better = winner.as_ref().map(|(_, _, s)| spec > *s).unwrap_or(true);
                        if better {
                            winner = Some((i, rule, spec));
                        }
                    }
                }
            }
            match winner {
                Some((i, rule, _)) => {
                    match replace_decl_value_in_body(
                        &self.tabs[i].text,
                        rule.start,
                        rule.end,
                        &prop,
                        &value,
                    ) {
                        Some(next) => {
                            self.tabs[i].text = next;
                            self.tabs[i].tokens_stale = true;
                            self.active = i;
                        }
                        None => {
                            self.tabs[i].text = dw_engine::api_css_set(
                                &self.tabs[i].text,
                                &rule.selector,
                                &prop,
                                &value,
                            );
                            self.tabs[i].tokens_stale = true;
                            self.active = i;
                        }
                    }
                    self.reload();
                    self.toast(format!("{selector} {{ {prop}: {value} }}"));
                    return;
                }
                None => {
                    let html = dw_engine::api_style_class_set(&self.html_text(), id, &prop, &value);
                    self.set_html(html);
                    self.toast(format!("{prop}: {value} (class first)"));
                    return;
                }
            }
        }
        let Some(i) = self.tabs.iter().position(|t| t.kind == 1) else {
            self.toast("No stylesheet is open — the class rule is used instead");
            if let Some(id) = self.selected {
                let html = dw_engine::api_style_class_set(&self.html_text(), id, &prop, &value);
                self.set_html(html);
            }
            return;
        };
        self.tabs[i].text = dw_engine::api_css_set(&self.tabs[i].text, &selector, &prop, &value);
        self.tabs[i].tokens_stale = true;
        self.active = i;
        self.reload();
        self.toast(format!("{selector} {{ {prop}: {value} }}"));
    }

    /// Mobile-first helper: apply the CSS panel's declaration inside a
    /// `min-width` media query. Uses the open stylesheet when there is one,
    /// otherwise the selected element's generated class rule.
    pub fn apply_css_media(&mut self, min_width: &str) {
        let selector = self.css_sel.trim().to_string();
        let prop = self.css_prop.trim().to_string();
        let value = self.css_value.trim().to_string();
        if prop.is_empty() || value.is_empty() {
            self.toast("Property and value are required");
            return;
        }
        if let Some(i) = self.tabs.iter().position(|t| t.kind == 1) {
            self.tabs[i].text = dw_engine::api_css_media_set(
                &self.tabs[i].text,
                &selector,
                min_width,
                &prop,
                &value,
            );
            self.tabs[i].tokens_stale = true;
            self.active = i;
            self.reload();
            self.toast(format!(
                "{selector} @media (min-width: {min_width}) {{ {prop}: {value} }}"
            ));
            return;
        }
        if let Some(id) = self.selected {
            let class_ready = self
                .dom
                .get(id)
                .and_then(|n| attr(n, "class"))
                .map(|c| !c.trim().is_empty())
                .unwrap_or(false);
            if !class_ready {
                self.toast("Add a class to the element before adding a breakpoint rule");
                return;
            }
            let html =
                dw_engine::api_style_class_media(&self.html_text(), id, min_width, &prop, &value);
            self.set_html(html);
            self.toast(format!(
                "@media (min-width: {min_width}) {{ .class {{ {prop}: {value}; }} }}"
            ));
            return;
        }
        self.toast("Select an element with a class or open a stylesheet");
    }

    pub fn css_props_for_selection(&self) -> Vec<(String, String)> {
        let Some(id) = self.selected else {
            return Vec::new();
        };
        let Some(node) = self.dom.get(id) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let css = self.composite_css();
        if let Some(v) = attr(node, "id") {
            out.extend(dw_engine::api_css_props(&css, &format!("#{v}")));
        }
        if let Some(v) = attr(node, "class") {
            for class in v.split_whitespace() {
                out.extend(dw_engine::api_css_props(&css, &format!(".{class}")));
            }
        }
        out.extend(dw_engine::api_css_props(&css, &node.tag));
        out
    }

    // ------------------------------------------------------------- files

    pub fn scan_files(&mut self) {
        // Walk the site once with the native loader. It returns the folders and
        // files in tree order and parses every HTML page with html5ever, so the
        // Files panel rows can carry an element count and a page title.
        let scan = site::scan_site(&self.root);
        let rows = scan
            .files
            .iter()
            .map(|file| FileRow {
                name: file.name.clone(),
                path: file.path.clone(),
                depth: file.depth,
                dir: file.dir,
                kind: file.kind,
                size: file.size,
                elements: file.elements,
                child_count: file.child_count,
                title: file.title.clone(),
            })
            .collect();
        self.site = scan;
        self.files = rows;
    }

    /// Site › Locate in Site: open the Files panel on the current document,
    /// expand every folder above it and scroll its row into view.
    pub fn locate_in_site(&mut self) {
        let Some(path) = self.tabs.get(self.active).map(|t| t.path.clone()) else {
            self.toast("Open a page first, then Locate in Site can find its file.");
            return;
        };
        if !path.starts_with(&self.root) {
            self.toast("The open file is outside the site folder.");
            return;
        }
        self.reveal_in_files(&path);
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        self.toast(format!("Located {name} in the Files panel"));
    }

    /// Show the Files tab and bring one document's row into view: expand the
    /// folders above it, clear any filter hiding it, and scroll to it once.
    pub fn reveal_in_files(&mut self, path: &Path) {
        self.show_files = true;
        self.show_right = true;
        self.right_tab = 0;
        self.file_filter.clear();
        self.collapsed_dirs.retain(|dir| !path.starts_with(dir));
        self.file_scroll = Some(path.to_path_buf());
    }

    /// Open a document that may live in another project. Its folder becomes the
    /// workspace, so the Files panel lists that project instead of staying on
    /// the previous or sample site, and the opened page is revealed in the tree.
    pub fn open_document_in_site(&mut self, path: PathBuf) {
        let root = site::root_for_document(&path, &self.root);
        if root != self.root {
            self.open_folder(root);
        } else if !self.files.iter().any(|f| f.path == path) {
            self.scan_files();
        }
        self.open_path(path.clone());
        self.push_recent(&path);
        self.reveal_in_files(&path);
        self.screen = Screen::Editor;
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| path.display().to_string());
        self.toast(format!(
            "{} · {} · {} files in the Files panel",
            self.site_name, name, self.site.total_files
        ));
    }

    /// Site › Get: pull every file from the connected server into the
    /// simulated transfer queue. Without a connection this opens the server
    /// dialog instead of pretending something happened.
    pub fn get_site(&mut self) {
        if !self.ftp.connected {
            self.dialog = Dialog::ConnectServer;
            self.toast("Connect to a server first, then Get can download its files.");
            return;
        }
        fn walk(nodes: &[ftp::RemoteNode], prefix: &str, out: &mut Vec<String>) {
            for node in nodes {
                let path = format!("{prefix}/{}", node.name);
                if node.dir {
                    walk(&node.children, &path, out);
                } else {
                    out.push(path);
                }
            }
        }
        let mut files = Vec::new();
        if let Some(tree) = &self.ftp.remote_tree {
            walk(tree, "", &mut files);
        }
        if files.is_empty() {
            self.toast("The server has no files to get.");
            return;
        }
        let count = files.len();
        self.ftp.selected_remote = files.into_iter().collect();
        self.ftp.download_selected();
        self.dialog = Dialog::ConnectServer;
        self.toast(format!("Getting {count} file(s) from the server"));
    }

    pub fn open_path(&mut self, path: PathBuf) {
        if let Some(i) = self.tabs.iter().position(|t| t.path == path) {
            self.active = i;
            self.scroll_line = Some(1);
            return;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            self.toast(format!("Could not open {}", path.display()));
            return;
        };
        let text = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
        let kind = kind_of(&path);
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| path.display().to_string());
        self.tabs.push(Tab {
            path,
            name,
            kind,
            saved: text.clone(),
            text,
            tokens: Vec::new(),
            tokens_stale: true,
        });
        self.active = self.tabs.len() - 1;
        // A fresh document starts at line 1. Without this the shared code
        // scroll area can keep the previous file's offset and clip line 1.
        self.scroll_line = Some(1);
        self.reload();
        self.find_index = 0;
    }

    pub fn open_folder_dialog(&mut self) {
        let Some(dir) = rfd::FileDialog::new()
            .set_directory(&self.root)
            .pick_folder()
        else {
            return;
        };
        self.open_folder(dir);
    }

    /// Open the Import Site dialog with the current site's folder already in
    /// the path box, so the person can either import it as it stands or type
    /// and paste a different folder.
    pub fn open_import_dialog(&mut self) {
        self.d = crate::DialogBufs::default();
        if self.root.is_dir() {
            self.d.import_path = self.root.display().to_string();
        }
        self.import_scan();
        self.dialog = crate::Dialog::ImportSite;
    }

    /// Count what the typed folder holds without changing the workspace. The
    /// dialog shows this as a short summary before the site is imported.
    pub fn import_scan(&mut self) {
        self.d.import_stats = None;
        self.d.import_note = None;
        let raw = self.d.import_path.trim().trim_matches('"').to_string();
        if raw.is_empty() {
            return;
        }
        let path = PathBuf::from(raw);
        if !path.exists() {
            self.d.import_note = Some("That folder is not on this computer.".into());
            return;
        }
        if !path.is_dir() {
            self.d.import_note =
                Some("That is a file. Point at the folder that holds the site.".into());
            return;
        }
        let (mut pages, mut styles, mut scripts, mut images, mut other, mut bytes) =
            (0usize, 0usize, 0usize, 0usize, 0usize, 0u64);
        for entry in walkdir::WalkDir::new(&path)
            .max_depth(14)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            if !entry.file_type().is_file() {
                continue;
            }
            bytes += entry.metadata().map(|m| m.len()).unwrap_or(0);
            let ext = entry
                .path()
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            match ext.as_str() {
                "html" | "htm" | "xhtml" | "php" | "asp" | "aspx" | "shtml" => pages += 1,
                "css" | "scss" | "less" => styles += 1,
                "js" | "mjs" | "ts" => scripts += 1,
                "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "svg" | "avif" => {
                    images += 1
                }
                _ => other += 1,
            }
        }
        if pages == 0 {
            self.d.import_note = Some(
                "This folder has no HTML pages yet — it is imported anyway, but nothing can be previewed."
                    .into(),
            );
        }
        self.d.import_stats = Some((pages, styles, scripts, images, other, bytes));
    }

    /// Import the folder named in the dialog: rescan it, open its home page and
    /// switch to the editor.
    pub fn import_site(&mut self) {
        let raw = self.d.import_path.trim().trim_matches('"').to_string();
        if raw.is_empty() {
            self.d.import_note = Some("Type or paste the folder path first.".into());
            return;
        }
        let path = PathBuf::from(raw);
        if !path.is_dir() {
            self.import_scan();
            return;
        }
        self.open_folder(path);
        self.screen = crate::Screen::Editor;
        self.dialog = crate::Dialog::None;
        let pages = self
            .files
            .iter()
            .filter(|f| !f.dir && site::is_page_path(&f.path))
            .count();
        let assets = self.files.iter().filter(|f| !f.dir).count();
        self.toast(format!(
            "Imported {} — {pages} page{} and {assets} file{}",
            self.site_name,
            if pages == 1 { "" } else { "s" },
            if assets == 1 { "" } else { "s" }
        ));
    }

    pub fn open_folder(&mut self, dir: PathBuf) {
        // Switching sites closes the previous site's saved documents so their
        // stylesheets no longer leak into the new page's live view.
        if self.root != dir {
            let old_root = self.root.clone();
            self.tabs
                .retain(|t| !t.path.starts_with(&old_root) || t.dirty());
            // A workspace change invalidates every node id from the old arena,
            // so reset the DOM, selection, drag and undo history even when no
            // old tab had to be dropped. Without this, a pick of a folder that
            // holds no pages would leave stale node ids selectable.
            self.undo.clear();
            self.redo.clear();
            self.selected = None;
            self.drag = None;
            self.inline_edit = None;
            self.dom_filter.clear();
            self.active = self.tabs.len().saturating_sub(1);
            self.dom.clear();
        }
        self.root = dir;
        self.php_notice_hidden.clear();
        self.site_name = self
            .root
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "Local site".into());
        self.scan_files();
        // The Files panel opens with the site's folders closed, as in the
        // reference workspace; the top-level pages stay visible.
        self.collapsed_dirs = self
            .files
            .iter()
            .filter(|f| f.dir)
            .map(|f| f.path.clone())
            .collect();
        // A folder opens on its home page: index.php wins for PHP sites, then
        // index.html, other usual defaults, and finally the first real page
        // instead of a data or system file.
        let opened = if let Some(home) = site::home_page(&self.root, &self.site.files) {
            self.open_path(home.clone());
            Some(home)
        } else {
            None
        };
        self.reload();
        self.screen = Screen::Editor;
        // Landing in a project always brings its file view with it: the Files
        // tab is selected, the right dock is shown and the opened home page is
        // revealed. The imported/picked folder must never leave the panel on
        // the previous or sample site.
        if let Some(path) = &opened {
            self.reveal_in_files(path);
        } else {
            self.show_files = true;
            self.show_right = true;
            self.right_tab = 0;
        }
        if let Some(path) = opened {
            self.push_recent(&path);
        }
        self.toast(format!(
            "{} · {} files · {} pages parsed with html5ever",
            self.site_name, self.site.total_files, self.site.pages
        ));
    }

    pub fn open_file_dialog(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .set_directory(&self.root)
            .add_filter(
                "Web files",
                &["html", "htm", "xhtml", "php", "phtml", "css", "js"],
            )
            .pick_file()
        else {
            return;
        };
        self.open_path(path.clone());
        self.push_recent(&path);
        self.screen = Screen::Editor;
    }

    // ------------------------------------------------- photoshop slice import

    /// Read a Photoshop “Save for Web” export folder: its slices and HTML.
    pub fn photoshop_scan(&mut self, dir: PathBuf) {
        self.d.ps_src = dir.display().to_string();
        self.d.ps_files.clear();
        self.d.ps_html = None;
        self.d.ps_scanned = true;
        let mut entries: Vec<PathBuf> = std::fs::read_dir(&dir)
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.path())
                    .filter(|p| p.is_file())
                    .collect()
            })
            .unwrap_or_default();
        entries.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
        for path in entries {
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            let name = path
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            if matches!(ext.as_str(), "html" | "htm" | "xhtml") {
                if self.d.ps_html.is_none() {
                    self.d.ps_html = Some(name);
                }
            } else if matches!(
                ext.as_str(),
                "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp"
            ) {
                let (w, h) = image::image_dimensions(&path).unwrap_or((0, 0));
                self.d.ps_files.push((name, w, h));
            }
        }
        let typed = self.d.ps_name.trim();
        if typed.is_empty() || typed == "slices" {
            if let Some(folder) = dir.file_name() {
                self.d.ps_name = package_slug(&folder.to_string_lossy());
            }
        }
    }

    /// Copy the export into the site and open the page it describes.
    pub fn photoshop_import(&mut self) {
        let src = PathBuf::from(self.d.ps_src.trim());
        if !src.is_dir() {
            self.toast("Choose the folder PhotoCraft exported to first.");
            return;
        }
        if !self.d.ps_scanned {
            self.photoshop_scan(src.clone());
        }
        if self.d.ps_files.is_empty() && self.d.ps_html.is_none() {
            self.toast("No slices or HTML were found in that folder.");
            return;
        }
        let base = package_slug(&self.d.ps_name);
        let dest = unique_dir(&self.root, &base);
        if let Err(err) = copy_tree(&src, &dest) {
            self.toast(format!("Import failed: {err}"));
            return;
        }
        let page = match self.d.ps_html.clone().or_else(|| first_html(&dest)) {
            Some(name) => dest.join(name),
            None => {
                let html = build_slice_page(&base, self.d.ps_layout, &self.d.ps_files);
                let path = dest.join("index.html");
                if let Err(err) = std::fs::write(&path, html) {
                    self.toast(format!("Could not write the page: {err}"));
                    return;
                }
                path
            }
        };
        self.scan_files();
        self.open_path(page.clone());
        self.push_recent(&page);
        self.screen = Screen::Editor;
        self.dialog = Dialog::None;
        self.toast(format!(
            "Imported {} slice(s) into {}",
            self.d.ps_files.len(),
            base
        ));
    }

    pub fn save_active(&mut self) {
        let i = self.active;
        let outcome: Result<String, String> = {
            let Some(tab) = self.tabs.get_mut(i) else {
                return;
            };
            match std::fs::write(&tab.path, &tab.text) {
                Ok(()) => {
                    tab.saved = tab.text.clone();
                    Ok(tab.name.clone())
                }
                Err(e) => Err(e.to_string()),
            }
        };
        match outcome {
            Ok(name) => self.toast(format!("Saved {name}")),
            Err(e) => self.toast(format!("Save failed: {e}")),
        }
    }

    pub fn save_all(&mut self) {
        let mut saved = 0;
        for tab in self.tabs.iter_mut().filter(|t| t.dirty()) {
            if std::fs::write(&tab.path, &tab.text).is_ok() {
                tab.saved = tab.text.clone();
                saved += 1;
            }
        }
        self.toast(if saved == 0 {
            "Nothing to save".to_string()
        } else {
            format!("Saved {saved} file(s)")
        });
    }

    /// File › Save As… — writes the active tab to a new path and retargets it.
    pub fn save_as(&mut self) {
        let i = self.active;
        let Some(tab) = self.tabs.get(i) else { return };
        let title = tab.name.clone();
        let text = tab.text.clone();
        let ext = match tab.kind {
            1 => "css",
            2 => "js",
            _ => "html",
        };
        let start = tab
            .path
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| self.root.clone());
        let Some(mut path) = rfd::FileDialog::new()
            .set_directory(&start)
            .set_file_name(&title)
            .add_filter("Web files", &["html", "htm", "css", "js"])
            .save_file()
        else {
            return;
        };
        if path.extension().is_none() {
            path.set_extension(ext);
        }
        match std::fs::write(&path, &text) {
            Ok(()) => {
                if let Some(tab) = self.tabs.get_mut(i) {
                    tab.path = path.clone();
                    tab.name = path
                        .file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_else(|| path.display().to_string());
                    tab.saved = text;
                }
                self.scan_files();
                self.push_recent(&path);
                self.toast(format!("Saved as {}", path.display()));
            }
            Err(e) => self.toast(format!("Save failed: {e}")),
        }
    }

    /// File › Export › Site as ZIP… — writes a complete archive of the open
    /// site, including pages, styles, scripts and assets. This is the native
    /// equivalent of the browser build's "Export site" action: FTP deployment
    /// stays simulated, but the archive is real and can be uploaded anywhere.
    pub fn export_site_zip(&mut self) {
        if !self.root.is_dir() {
            self.toast("Open a site folder before exporting");
            return;
        }
        let default_name = format!("{}.zip", package_slug(&self.site_name));
        let Some(mut dest) = rfd::FileDialog::new()
            .set_directory(&self.root)
            .set_file_name(&default_name)
            .add_filter("ZIP archive", &["zip"])
            .save_file()
        else {
            return;
        };
        if dest.extension().is_none() {
            dest.set_extension("zip");
        }
        match crate::export::export_site_zip(&self.root, &dest) {
            Ok((count, bytes)) => self.toast(format!(
                "Exported {count} file(s), {}, to {}",
                human_size(bytes),
                dest.display()
            )),
            Err(e) => self.toast(format!("Export failed: {e}")),
        }
    }

    /// File › Close All (stops if the person cancels an unsaved prompt).
    pub fn close_all_tabs(&mut self) {
        while !self.tabs.is_empty() {
            let before = self.tabs.len();
            self.close_tab(0);
            if self.tabs.len() == before {
                break;
            }
        }
        self.settle_after_tab_close();
    }

    /// Keep the active index valid after documents are removed, and return to
    /// the welcome screen once no document is left. This mirrors the way a
    /// visual web editor falls back to its start page when the last project is
    /// closed, instead of leaving an empty editor behind.
    pub fn settle_after_tab_close(&mut self) {
        if self.tabs.is_empty() {
            self.active = 0;
            self.screen = Screen::Welcome;
        } else if self.active >= self.tabs.len() {
            self.active = self.tabs.len() - 1;
        }
    }

    // ---------------------------------------------------------- code selection

    fn code_selection_range(&self) -> Option<(usize, usize)> {
        let ctx = self.ctx.clone()?;
        let state = egui::text_edit::TextEditState::load(&ctx, egui::Id::new("dw_code_editor"))?;
        let range = state.cursor.char_range()?;
        let a = range.primary.index.0.min(range.secondary.index.0);
        let b = range.primary.index.0.max(range.secondary.index.0);
        if a == b { None } else { Some((a, b)) }
    }

    /// Wrap the code-view selection in a tag (heading, paragraph…). With no
    /// selection, inserts an empty snippet at the cursor instead.
    pub fn wrap_selection_with(&mut self, tag: &str) {
        let i = self.active;
        let Some(tab) = self.tabs.get(i) else { return };
        let text = tab.text.clone();
        let before = tab.text.clone();
        match self.code_selection_range() {
            Some((a, b)) => {
                let selected: String = text.chars().skip(a).take(b - a).collect();
                let byte_a = crate::char_to_byte(&text, a);
                let byte_b = crate::char_to_byte(&text, b);
                let mut new_text = String::new();
                new_text.push_str(&text[..byte_a]);
                new_text.push('<');
                new_text.push_str(tag);
                new_text.push('>');
                new_text.push_str(&selected);
                new_text.push_str("</");
                new_text.push_str(tag);
                new_text.push('>');
                new_text.push_str(&text[byte_b..]);
                self.tabs[i].text = new_text;
                self.push_undo(i, &before, &self.tabs[i].text.clone());
                if self.tabs[i].kind == 0 {
                    self.reload();
                }
                self.toast(format!("Wrapped in <{tag}>"));
            }
            None => {
                self.insert_snippet(match tag {
                    "p" => "Paragraph",
                    "ul" | "ol" => "List",
                    _ => return,
                });
            }
        }
    }

    /// Turn the selected lines into an unordered or ordered list.
    pub fn wrap_list_with(&mut self, ordered: bool) {
        let i = self.active;
        let Some(tab) = self.tabs.get(i) else { return };
        let text = tab.text.clone();
        let before = tab.text.clone();
        match self.code_selection_range() {
            Some((a, b)) => {
                let selected: String = text.chars().skip(a).take(b - a).collect();
                let byte_a = crate::char_to_byte(&text, a);
                let byte_b = crate::char_to_byte(&text, b);
                let container = if ordered { "ol" } else { "ul" };
                let mut items = String::new();
                for line in selected.lines() {
                    let trimmed = line.trim();
                    if !trimmed.is_empty() {
                        items.push_str("  <li>");
                        items.push_str(trimmed);
                        items.push_str("</li>\n");
                    }
                }
                if items.is_empty() {
                    items = "  <li>Item</li>\n".to_string();
                }
                let wrapped = format!("<{container}>\n{items}</{container}>");
                let mut new_text = String::new();
                new_text.push_str(&text[..byte_a]);
                new_text.push_str(&wrapped);
                new_text.push_str(&text[byte_b..]);
                self.tabs[i].text = new_text;
                self.push_undo(i, &before, &self.tabs[i].text.clone());
                if self.tabs[i].kind == 0 {
                    self.reload();
                }
                self.toast(format!("Listed with <{container}>"));
            }
            None => {
                if ordered {
                    self.insert_html("<ol>\n  <li>First item</li>\n  <li>Second item</li>\n</ol>");
                } else {
                    self.insert_snippet("List");
                }
            }
        }
    }

    /// Heading helper: retag the selected live block in place, wrap a code
    /// selection, or insert a new heading when nothing is selected.
    pub fn heading_snippet(&mut self, level: u8) {
        let tag = format!("h{}", level.clamp(1, 6));
        if self.code_selection_range().is_some() {
            self.wrap_selection_with(&tag);
            return;
        }
        let can_retag = self
            .selected
            .and_then(|id| self.dom.get(id))
            .map(|n| n.kind == 0 && !n.void && !n.tag.eq_ignore_ascii_case(&tag))
            .unwrap_or(false);
        if can_retag {
            self.set_paragraph_format(&tag);
        } else {
            self.insert_html(&format!("<{tag}>New heading</{tag}>"));
        }
    }

    /// Edit › Code › Toggle Comment (Ctrl+/).
    ///
    /// Wraps the selected lines in the comment syntax for the open file type:
    /// `<!-- -->` for HTML/PHP, `/* */` for CSS, `// ` per line for JavaScript.
    /// Running it again removes the markers.
    pub fn toggle_comment(&mut self) {
        let i = self.active;
        let Some(tab) = self.tabs.get(i) else {
            self.toast("Open a document first");
            return;
        };
        let kind = tab.kind;
        let text = tab.text.clone();
        let before = text.clone();

        // Character range: the selection, or the caret's line.
        let (ca, cb) = if let Some(range) = self.code_selection_range() {
            range
        } else {
            let caret = self.last_caret_char.min(text.chars().count());
            let line_start = text
                .chars()
                .take(caret)
                .collect::<String>()
                .rfind('\n')
                .map(|b| text[..b].chars().count() + 1)
                .unwrap_or(0);
            let after: String = text.chars().skip(caret).collect();
            let line_end = after
                .find('\n')
                .map(|b| caret + after[..b].chars().count())
                .unwrap_or(text.chars().count());
            (line_start, line_end)
        };
        let ba = crate::char_to_byte(&text, ca);
        let bb = crate::char_to_byte(&text, cb);
        // Grow to whole lines so markers sit on their own boundaries.
        let start = text[..ba].rfind('\n').map(|p| p + 1).unwrap_or(0);
        let end = text[bb..].find('\n').map(|p| bb + p).unwrap_or(text.len());
        let block = &text[start..end];
        if block.trim().is_empty() {
            self.toast("Nothing to comment on this line");
            return;
        }
        let trimmed = block.trim();
        let was_commented = match kind {
            1 => trimmed.starts_with("/*") && trimmed.ends_with("*/"),
            2 => block
                .lines()
                .filter(|l| !l.trim().is_empty())
                .all(|l| l.trim_start().starts_with("//")),
            _ => trimmed.starts_with("<!--") && trimmed.ends_with("-->"),
        };

        let replacement = match kind {
            1 => {
                if trimmed.starts_with("/*") && trimmed.ends_with("*/") {
                    let inner = &trimmed[2..trimmed.len() - 2];
                    format!("{}", inner.trim_matches('\n'))
                } else {
                    format!("/*{block}*/")
                }
            }
            2 => {
                let all_prefixed = block
                    .lines()
                    .filter(|l| !l.trim().is_empty())
                    .all(|l| l.trim_start().starts_with("//"));
                if all_prefixed {
                    block
                        .lines()
                        .map(|l| {
                            if let Some(pos) = l.find("//") {
                                let mut line = String::new();
                                line.push_str(&l[..pos]);
                                line.push_str(l[pos + 2..].trim_start_matches(' '));
                                line
                            } else {
                                l.to_string()
                            }
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                } else {
                    block
                        .lines()
                        .map(|l| {
                            if l.trim().is_empty() {
                                l.to_string()
                            } else {
                                let indent = &l[..l.len() - l.trim_start().len()];
                                format!("{indent}// {}", l.trim_start())
                            }
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                }
            }
            _ => {
                if trimmed.starts_with("<!--") && trimmed.ends_with("-->") {
                    let inner = &trimmed[4..trimmed.len() - 3];
                    inner.trim_matches('\n').to_string()
                } else if block.contains('\n') {
                    format!("<!--\n{block}\n-->")
                } else {
                    format!("<!-- {block} -->")
                }
            }
        };

        let mut new_text = String::with_capacity(text.len() + 32);
        new_text.push_str(&text[..start]);
        new_text.push_str(&replacement);
        new_text.push_str(&text[end..]);
        self.tabs[i].text = new_text;
        self.push_undo(i, &before, &self.tabs[i].text.clone());
        self.tabs[i].tokens_stale = true;
        if kind == 0 {
            self.reload();
        }
        self.toast(if was_commented {
            "Comment removed"
        } else {
            "Comment added"
        });
    }

    /// Edit › Code › Trim Trailing Spaces / Normalize Line Endings.
    pub fn text_cleanup(&mut self, normalize_endings: bool) {
        let i = self.active;
        let Some(tab) = self.tabs.get(i) else { return };
        let before = tab.text.clone();
        let mut next = if normalize_endings {
            before.replace("\r\n", "\n").replace('\r', "\n")
        } else {
            before
                .lines()
                .map(str::trim_end)
                .collect::<Vec<_>>()
                .join("\n")
        };
        // A document that used CRLF keeps its final newline.
        if before.ends_with('\n') && !next.ends_with('\n') {
            next.push('\n');
        }
        if next == before {
            self.toast(if normalize_endings {
                "Line endings already normal"
            } else {
                "No trailing spaces found"
            });
            return;
        }
        self.tabs[i].text = next;
        self.push_undo(i, &before, &self.tabs[i].text.clone());
        self.tabs[i].tokens_stale = true;
        if self.tabs[i].kind == 0 {
            self.reload();
        }
        self.toast(if normalize_endings {
            "Line endings normalized"
        } else {
            "Trailing spaces trimmed"
        });
    }

    /// Insert a chat reply at the code caret (used by the AI chat window).
    pub fn insert_editor_text(&mut self, reply: &str) {
        if self.tabs.is_empty() {
            self.toast("Open a document before inserting");
            return;
        }
        let i = self.active;
        let before = self.tabs[i].text.clone();
        let byte = crate::char_to_byte(&before, self.last_caret_char);
        let mut next = String::with_capacity(before.len() + reply.len());
        next.push_str(&before[..byte]);
        next.push_str(reply);
        next.push_str(&before[byte..]);
        self.tabs[i].text = next;
        self.push_undo(i, &before, &self.tabs[i].text.clone());
        self.tabs[i].tokens_stale = true;
        if self.tabs[i].kind == 0 {
            self.reload();
        }
        self.toast("Reply inserted at the cursor");
    }

    pub fn copy_code_selection(&mut self) {
        let Some((a, b)) = self.code_selection_range() else {
            self.toast("Nothing selected in the code view");
            return;
        };
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let chars: String = tab.text.chars().skip(a).take(b - a).collect();
        if let Some(ctx) = &self.ctx {
            ctx.copy_text(chars);
        }
        self.toast("Copied to the clipboard");
    }

    pub fn cut_code_selection(&mut self) {
        let Some((a, b)) = self.code_selection_range() else {
            self.toast("Nothing selected in the code view");
            return;
        };
        let i = self.active;
        let Some(tab) = self.tabs.get(i) else { return };
        let chars: String = tab.text.chars().skip(a).take(b - a).collect();
        if let Some(ctx) = &self.ctx {
            ctx.copy_text(chars);
        }
        let byte_a = crate::char_to_byte(&tab.text, a);
        let byte_b = crate::char_to_byte(&tab.text, b);
        let before = tab.text.clone();
        let mut new_text = before.clone();
        new_text.replace_range(byte_a..byte_b, "");
        self.tabs[i].text = new_text;
        self.push_undo(i, &before, &self.tabs[i].text.clone());
        if self.tabs[i].kind == 0 {
            self.reload();
        }
        self.toast("Cut to the clipboard");
    }

    pub fn select_all_code(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let total = tab.text.chars().count();
        let Some(ctx) = self.ctx.clone() else {
            return;
        };
        let mut state = egui::text_edit::TextEditState::load(&ctx, egui::Id::new("dw_code_editor"))
            .unwrap_or_default();
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(total),
            )));
        state.store(&ctx, egui::Id::new("dw_code_editor"));
        ctx.request_repaint();
        self.toast("Selected all");
    }

    pub fn reload_disk(&mut self) {
        let i = self.active;
        let Some(tab) = self.tabs.get(i) else { return };
        if let Ok(bytes) = std::fs::read(&tab.path) {
            let text = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
            self.tabs[i].text = text.clone();
            self.tabs[i].saved = text;
            self.tabs[i].tokens_stale = true;
            self.reload();
            self.toast("Reloaded from disk");
        }
    }

    pub fn close_tab(&mut self, i: usize) {
        if i >= self.tabs.len() {
            return;
        }
        if self.tabs[i].dirty() {
            let answer = rfd::MessageDialog::new()
                .set_title("Unsaved changes")
                .set_description(format!("Close {} without saving?", self.tabs[i].name))
                .set_buttons(rfd::MessageButtons::YesNo)
                .show();
            if answer != rfd::MessageDialogResult::Yes {
                return;
            }
        }
        self.tabs.remove(i);
        self.settle_after_tab_close();
        self.reload();
    }

    pub fn undo(&mut self) {
        if let Some((i, before, after)) = self.undo.pop() {
            if let Some(tab) = self.tabs.get_mut(i) {
                tab.text = before.clone();
                tab.tokens_stale = true;
                let is_html = tab.kind == 0;
                self.active = i;
                self.redo.push((i, before, after));
                if is_html {
                    self.reload();
                }
                self.typing_group = false;
                self.toast("Undo");
            }
        }
    }

    pub fn find_next(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        if self.find_text.is_empty() {
            return;
        }
        let hits = dw_engine::api_find(&tab.text, &self.find_text, self.find_case);
        if hits.is_empty() {
            self.toast("No matches");
            return;
        }
        let i = self.find_index.min(hits.len() - 1);
        let (start, end, _) = hits[i];
        self.find_index = (i + 1) % hits.len();
        self.reveal = Some((start, end));
        self.scroll_line = Some(line_of(&tab.text, start));
        self.toast(format!("Match {} of {}", i + 1, hits.len()));
    }

    /// Find › Find Previous (Shift+F3).
    pub fn find_previous(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        if self.find_text.is_empty() {
            return;
        }
        let hits = dw_engine::api_find(&tab.text, &self.find_text, self.find_case);
        if hits.is_empty() {
            self.toast("No matches");
            return;
        }
        let len = hits.len();
        let i = (self.find_index + len - 2) % len;
        let (start, end, _) = hits[i];
        self.find_index = (i + 1) % len;
        self.reveal = Some((start, end));
        self.scroll_line = Some(line_of(&tab.text, start));
        self.toast(format!("Match {} of {}", i + 1, len));
    }

    pub fn replace_one(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        if self.find_text.is_empty() {
            return;
        }
        let text = tab.text.clone();
        let hits = dw_engine::api_find(&text, &self.find_text, self.find_case);
        if hits.is_empty() {
            self.toast("No matches");
            return;
        }
        let i = self.find_index.min(hits.len() - 1);
        let (start, end, _) = hits[i];
        let i = self.active;
        let before = self.tabs[i].text.clone();
        self.tabs[i]
            .text
            .replace_range(start..end, &self.replace_text);
        self.push_undo(i, &before, &self.tabs[i].text.clone());
        self.find_index = 0;
        if self.tabs[i].kind == 0 {
            self.reload();
        }
        self.toast("Replaced 1 occurrence");
    }

    pub fn replace_all(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        if self.find_text.is_empty() {
            return;
        }
        let text = tab.text.clone();
        let hits = dw_engine::api_find(&text, &self.find_text, self.find_case);
        if hits.is_empty() {
            self.toast("No matches");
            return;
        }
        let count = hits.len();
        let mut new_text = text.clone();
        for (start, end, _) in hits.into_iter().rev() {
            new_text.replace_range(start..end, &self.replace_text);
        }
        let i = self.active;
        let before = self.tabs[i].text.clone();
        self.tabs[i].text = new_text;
        self.push_undo(i, &before, &self.tabs[i].text.clone());
        self.find_index = 0;
        if self.tabs[i].kind == 0 {
            self.reload();
        }
        self.toast(format!("Replaced {count} occurrence(s)"));
    }

    pub fn toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), 0.0));
    }

    // ------------------------------------------------------------- shortcuts

    fn shortcuts(&mut self, ctx: &Context) {
        let ctrl = |ctx: &Context, key: Key| ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, key));
        let ctrl_shift = |ctx: &Context, key: Key| {
            ctx.input_mut(|i| i.consume_key(Modifiers::CTRL | Modifiers::SHIFT, key))
        };
        let ctrl_alt = |ctx: &Context, key: Key| {
            ctx.input_mut(|i| i.consume_key(Modifiers::CTRL | Modifiers::ALT, key))
        };
        let alt = |ctx: &Context, key: Key| ctx.input_mut(|i| i.consume_key(Modifiers::ALT, key));

        if ctrl(ctx, Key::S) {
            self.save_active();
        }
        if ctrl_shift(ctx, Key::S) {
            self.save_all();
        }
        if ctrl(ctx, Key::O) {
            // A site is opened by its folder, matching the welcome tip and
            // the File > Open… menu; Ctrl+Shift+O is the single-file route.
            self.open_folder_dialog();
        }
        if ctrl_shift(ctx, Key::O) {
            self.open_file_dialog();
        }
        if ctrl_alt(ctx, Key::O) {
            self.open_folder_dialog();
        }
        if ctrl_alt(ctx, Key::B) {
            self.open_build_plan();
        }
        if ctrl(ctx, Key::N) {
            self.dialog = Dialog::NewDocument;
        }
        if ctrl(ctx, Key::F) {
            self.find_open = true;
        }
        if ctrl_shift(ctx, Key::F) {
            self.d = DialogBufs::default();
            self.dialog = Dialog::FindInFiles;
        }
        if ctrl(ctx, Key::T) {
            self.open_quick_tag_editor();
        }
        if ctrl(ctx, Key::W) {
            self.close_tab(self.active);
        }
        if ctrl(ctx, Key::Z) {
            self.undo();
        }
        if ctrl(ctx, Key::Y) {
            self.redo();
        }
        if ctrl_shift(ctx, Key::Z) {
            self.redo();
        }
        if ctrl(ctx, Key::B) {
            self.toggle_text_style("bold");
        }
        if ctrl(ctx, Key::I) {
            self.toggle_text_style("italic");
        }
        if ctrl(ctx, Key::U) {
            // Dreamweaver keeps Ctrl+U for Preferences; underline stays on the
            // Format > Style menu without a shortcut.
            self.d = crate::DialogBufs::default();
            self.dialog = Dialog::Preferences;
        }
        if ctrl(ctx, Key::D) {
            self.duplicate_selected();
        }
        if ctrl(ctx, Key::J) {
            self.open_page_properties();
        }
        if ctrl(ctx, Key::G) {
            self.goto_text = self.caret.0.max(1).to_string();
            self.goto_open = true;
            self.find_open = false;
        }
        if ctrl(ctx, Key::Slash) {
            self.toggle_comment();
        }
        // Text formatting from the keyboard, mirroring Dreamweaver's format
        // shortcuts without taking Ctrl+1..3 away from the view switcher.
        if ctrl_alt(ctx, Key::Num1) {
            self.set_paragraph_format("h1");
        }
        if ctrl_alt(ctx, Key::Num2) {
            self.set_paragraph_format("h2");
        }
        if ctrl_alt(ctx, Key::Num3) {
            self.set_paragraph_format("h3");
        }
        if ctrl_alt(ctx, Key::Num4) {
            self.set_paragraph_format("h4");
        }
        if ctrl_alt(ctx, Key::Num5) {
            self.set_paragraph_format("h5");
        }
        if ctrl_alt(ctx, Key::Num6) {
            self.set_paragraph_format("h6");
        }
        if ctrl_alt(ctx, Key::Num0) {
            self.set_paragraph_format("p");
        }
        if ctrl_alt(ctx, Key::CloseBracket) {
            self.indent_selected(1);
        }
        if ctrl_alt(ctx, Key::OpenBracket) {
            self.indent_selected(-1);
        }
        if ctrl(ctx, Key::OpenBracket) {
            self.select_parent_element();
        }
        if ctrl(ctx, Key::CloseBracket) {
            self.select_first_child();
        }
        if ctrl_shift(ctx, Key::Period) {
            self.bump_font_size(1);
        }
        if ctrl_shift(ctx, Key::Comma) {
            self.bump_font_size(-1);
        }
        // Format › Align, using Dreamweaver's Ctrl+Shift key family.
        if ctrl_shift(ctx, Key::L) {
            self.align_selected("left");
        }
        if ctrl_shift(ctx, Key::C) {
            self.align_selected("center");
        }
        if ctrl_shift(ctx, Key::R) {
            self.align_selected("right");
        }
        if ctrl_shift(ctx, Key::J) {
            self.align_selected("justify");
        }
        if ctrl(ctx, Key::H) {
            self.find_open = true;
            self.replace_open = true;
        }
        if ctrl_alt(ctx, Key::D) {
            self.new_ap_div();
        }
        if ctrl_alt(ctx, Key::R) {
            self.rulers = !self.rulers;
            self.persist_chrome();
        }
        if ctrl_alt(ctx, Key::T) {
            self.open_table_dialog();
        }
        if ctrl_alt(ctx, Key::F) {
            self.open_form_dialog();
        }
        if ctrl_alt(ctx, Key::A) {
            self.ai.status_kind = 0;
            self.dialog = Dialog::AiAssistant;
        }
        if ctrl_alt(ctx, Key::C) {
            self.chat.open = !self.chat.open;
        }
        if ctrl_alt(ctx, Key::S) {
            self.dialog = Dialog::ConnectServer;
        }
        if ctrl_shift(ctx, Key::U) {
            self.dialog = Dialog::PutSite;
        }
        if ctrl_shift(ctx, Key::D) {
            self.get_site();
        }
        // Code / Split / Design — Ctrl+1..3 and Alt+1..3.
        if ctrl(ctx, Key::Num1) || alt(ctx, Key::Num1) {
            self.mode = Mode::Code;
        }
        if ctrl(ctx, Key::Num2) || alt(ctx, Key::Num2) {
            self.mode = Mode::Split;
        }
        if ctrl_shift(ctx, Key::Num2) {
            self.mode = Mode::SplitH;
        }
        if ctrl(ctx, Key::Num3) || alt(ctx, Key::Num3) {
            self.mode = Mode::Design;
        }
        // Zoom.
        if ctrl(ctx, Key::Equals) || ctrl(ctx, Key::Plus) {
            self.set_zoom(self.zoom + 0.25);
        }
        if ctrl(ctx, Key::Minus) {
            self.set_zoom(self.zoom - 0.25);
        }
        if ctrl(ctx, Key::Num0) {
            self.set_zoom(1.0);
        }
        if alt(ctx, Key::F12) {
            self.live_mode = !self.live_mode;
            self.toast(if self.live_mode {
                "Live view (outlines hidden)"
            } else {
                "Inspect mode (outlines shown)"
            });
        }
        if ctx.input(|i| i.key_pressed(Key::F3)) {
            if ctx.input(|i| i.modifiers.shift) {
                self.find_index = self.find_index.saturating_sub(2);
            }
            self.find_next();
        }
        if ctx.input(|i| i.key_pressed(Key::F5)) {
            self.reload();
        }
        if ctx.input(|i| i.key_pressed(Key::F12)) {
            self.open_browser();
        }
        if ctx.input(|i| i.key_pressed(Key::F11)) {
            self.fullscreen_design = !self.fullscreen_design;
            if self.fullscreen_design {
                self.mode = Mode::Design;
            }
        }
        if ctx.input(|i| i.key_pressed(Key::F9)) && ctx.input(|i| i.modifiers.shift) {
            self.show_dom = true;
            self.bottom_tab = 2;
            self.toast("Snippets panel");
        }
        // Selected-element keys: Enter starts typing in the live page, Delete
        // removes the element. Both stay out of the way of a focused text box.
        let editing_keys = self.inline_edit.is_some()
            || ctx.memory(|m| m.focused().is_some())
            || self.dialog != Dialog::None
            || self.find_open
            || self.goto_open;
        if !editing_keys && self.screen == Screen::Editor {
            if self.mode != Mode::Code && ctx.input(|i| i.key_pressed(Key::Delete)) {
                self.delete_selected();
            }
            if self.mode != Mode::Code && ctx.input(|i| i.key_pressed(Key::Enter)) {
                if let Some(id) = self.selected {
                    if let Some(b) = self.preview_boxes.iter().rev().find(|b| b.node == id) {
                        let rect = b.rect;
                        self.begin_inline_edit(id, rect);
                    }
                }
            }
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            if self.fullscreen_design {
                self.fullscreen_design = false;
            }
        }
        let any_modal = self.dialog != Dialog::None || self.about;
        if any_modal && ctx.input(|i| i.key_pressed(Key::Escape)) {
            if self.dialog == Dialog::ConnectServer {
                self.ftp.save_servers(&config_dir());
            }
            if self.dialog == Dialog::AiAssistant || self.dialog == Dialog::AiBuildLocation {
                self.ai.save(&config_dir());
            }
            self.dialog = if self.dialog == Dialog::AiBuildLocation {
                Dialog::AiAssistant
            } else {
                Dialog::None
            };
            self.about = false;
            // fall through: allow further state reset below
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.find_open = false;
            self.show_new_site = false;
            self.context_node = None;
        }
    }

    fn layout(&mut self, root: &mut egui::Ui) {
        egui::Panel::top("dw_title")
            .exact_size(38.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(theme::CHROME_DARK))
            .show(root, |ui| self.title_bar(ui));

        if self.screen == Screen::Editor && !self.fullscreen_design {
            egui::Panel::top("dw_doctoolbar")
                .exact_size(32.0)
                .resizable(false)
                .show_separator_line(false)
                .frame(egui::Frame::NONE.fill(theme::CHROME))
                .show(root, |ui| self.document_toolbar(ui));
        }

        if self.screen == Screen::Editor {
            egui::Panel::bottom("dw_status")
                .exact_size(25.0)
                .resizable(false)
                .show_separator_line(false)
                .frame(egui::Frame::NONE.fill(theme::CHROME))
                .show(root, |ui| self.status_bar(ui));
        }

        if self.screen == Screen::Welcome {
            if self.show_rail && !self.fullscreen_design {
                egui::Panel::left("dw_rail")
                    .exact_size(40.0)
                    .resizable(false)
                    .show_separator_line(false)
                    .frame(egui::Frame::NONE.fill(theme::CHROME))
                    .show(root, |ui| self.left_rail(ui));
            }

            egui::Panel::right("dw_welcome_site")
                .exact_size(316.0)
                .resizable(false)
                .show_separator_line(false)
                .frame(
                    egui::Frame::NONE
                        .fill(theme::WELCOME_PANEL)
                        .inner_margin(egui::Margin::ZERO),
                )
                .show(root, |ui| self.welcome_files_panel(ui));

            egui::Panel::top("dw_welcome_head")
                .exact_size(96.0)
                .resizable(false)
                .show_separator_line(false)
                .frame(
                    egui::Frame::NONE
                        .fill(theme::WELCOME_BG)
                        .inner_margin(egui::Margin::ZERO),
                )
                .show(root, |ui| self.welcome_header(ui));

            egui::Panel::left("dw_welcome_side")
                .exact_size(264.0)
                .resizable(false)
                .show_separator_line(false)
                .frame(
                    egui::Frame::NONE
                        .fill(theme::WELCOME_BG)
                        .inner_margin(egui::Margin::ZERO),
                )
                .show(root, |ui| self.welcome_sidebar(ui));

            egui::CentralPanel::no_frame()
                .frame(egui::Frame::NONE.fill(theme::WELCOME_BG))
                .show(root, |ui| self.welcome_screen(ui));
            return;
        }

        // The inspector spans the full height under the document toolbar, so
        // it is placed before the tab strip and property bar in the remaining
        // area (the reference docks it beside them, not below).
        if self.show_right && !self.fullscreen_design {
            let inspector_default = self.prefs.opts.panel_sizes[2].clamp(240.0, 600.0);
            let inspector_max = (root.available_width() * 0.58)
                .clamp(280.0, 660.0)
                .max(inspector_default.min(660.0));
            egui::Panel::right("dw_inspector")
                .resizable(true)
                .default_size(inspector_default)
                .min_size(230.0)
                .max_size(inspector_max)
                .show_separator_line(false)
                .frame(
                    egui::Frame::NONE
                        .fill(theme::PANEL_ALT)
                        .inner_margin(egui::Margin::ZERO),
                )
                .show(root, |ui| self.right_panel(ui));
        }

        if self.screen == Screen::Editor && !self.fullscreen_design {
            if self.bar_collapsed {
                egui::Panel::bottom("dw_property_bar")
                    .exact_size(23.0)
                    .resizable(false)
                    .show_separator_line(false)
                    .frame(egui::Frame::NONE.fill(theme::PANEL))
                    .show(root, |ui| self.property_bar(ui));
            } else {
                egui::Panel::bottom("dw_property_bar")
                    .resizable(true)
                    .default_size(self.prefs.opts.panel_sizes[3].clamp(128.0, 260.0))
                    .min_size(128.0)
                    .max_size(300.0)
                    .show_separator_line(false)
                    .frame(egui::Frame::NONE.fill(theme::PANEL))
                    .show(root, |ui| self.property_bar(ui));
            }
        }

        // Tabs and the related-files strip live inside the document area, so
        // they stop where the inspector begins and sit above the rail.
        if self.screen == Screen::Editor && !self.fullscreen_design {
            egui::Panel::top("dw_tabs")
                .exact_size(20.0)
                .resizable(false)
                .show_separator_line(false)
                .frame(egui::Frame::NONE.fill(theme::TAB_BAR))
                .show(root, |ui| self.document_tabs(ui));
            egui::Panel::top("dw_related")
                .exact_size(30.0)
                .resizable(false)
                .show_separator_line(false)
                .frame(egui::Frame::NONE.fill(theme::CHROME))
                .show(root, |ui| self.related_files_strip(ui));
        }

        if self.show_rail && !self.fullscreen_design {
            egui::Panel::left("dw_rail")
                .exact_size(40.0)
                .resizable(false)
                .show_separator_line(false)
                .frame(egui::Frame::NONE.fill(theme::CHROME))
                .show(root, |ui| self.left_rail(ui));
        }

        egui::CentralPanel::no_frame()
            .frame(egui::Frame::NONE.fill(theme::CODE_BG))
            .show(root, |ui| match self.mode {
                Mode::Code => self.code_pane(ui),
                Mode::Design => self.preview_pane(ui),
                Mode::Split => {
                    // Split Vertically: source on the left, design on the
                    // right, divided 50/50 by default and draggable.
                    let h = ui.available_height();
                    let total = ui.available_width();
                    let min = (total * 0.2).max(180.0);
                    let code_w = (total * self.split_v).clamp(min, (total - min).max(min));
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.allocate_ui_with_layout(
                            egui::vec2(code_w, h),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| self.code_pane(ui),
                        );
                        let (divider, resp) =
                            ui.allocate_exact_size(egui::vec2(5.0, h), egui::Sense::drag());
                        if resp.dragged() {
                            let dx = ui.input(|i| i.pointer.delta().x);
                            self.split_v = ((code_w + dx) / total).clamp(0.2, 0.8);
                        }
                        if resp.hovered() || resp.dragged() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                            ui.painter().rect_filled(divider, 0, theme::ACCENT);
                        } else {
                            ui.painter().rect_filled(
                                egui::Rect::from_center_size(divider.center(), egui::vec2(1.0, h)),
                                0,
                                theme::BORDER,
                            );
                        }
                        resp.on_hover_text("Drag to resize the Code and Design views");
                        let rest = ui.available_width();
                        ui.allocate_ui_with_layout(
                            egui::vec2(rest, h),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| self.preview_pane(ui),
                        );
                    });
                }
                Mode::SplitH => {
                    // Split Horizontally: the live design sits above the
                    // source, with a draggable divider across the window.
                    let w = ui.available_width();
                    let total = ui.available_height();
                    let min = (total * 0.25).max(140.0);
                    let design_h = (total * self.split_h).clamp(min, (total - min).max(min));
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.allocate_ui_with_layout(
                            egui::vec2(w, design_h),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| self.preview_pane(ui),
                        );
                        let (divider, resp) =
                            ui.allocate_exact_size(egui::vec2(w, 5.0), egui::Sense::drag());
                        if resp.dragged() {
                            let dy = ui.input(|i| i.pointer.delta().y);
                            self.split_h = ((design_h + dy) / total).clamp(0.25, 0.8);
                        }
                        if resp.hovered() || resp.dragged() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
                            ui.painter().rect_filled(divider, 0, theme::ACCENT);
                        } else {
                            ui.painter().rect_filled(
                                egui::Rect::from_center_size(divider.center(), egui::vec2(w, 1.0)),
                                0,
                                theme::BORDER,
                            );
                        }
                        resp.on_hover_text("Drag to resize the Design and Code views");
                        let rest = ui.available_height();
                        ui.allocate_ui_with_layout(
                            egui::vec2(w, rest),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| self.code_pane(ui),
                        );
                    });
                }
            });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.ctx = Some(ctx.clone());
        let now = ctx.input(|i| i.time);
        if let Some((_, at)) = &mut self.toast {
            if *at == 0.0 {
                *at = now;
            }
            if now - *at > 3.4 {
                self.toast = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(120));
            }
        }

        self.shortcuts(&ctx);
        self.dropped_paths(&ctx);
        self.poll_background(&ctx);

        // No document left open: the welcome screen is the only sensible
        // place to be. This catches every close path, including deleting the
        // last open page from the Files panel.
        if self.screen == Screen::Editor && self.tabs.is_empty() {
            self.screen = Screen::Welcome;
            self.active = 0;
        }

        // Large pasted documents parse once the typing pauses.
        if self.parse_pending {
            if now - self.last_edit > 0.45 {
                self.parse_pending = false;
                self.reload_now();
            } else {
                ctx.request_repaint_after(Duration::from_millis(160));
            }
        }

        // FTP: advance the fake connection + transfers and mirror finished
        // uploads into the remote pane.
        self.ftp.tick(now);
        let sizes: HashMap<String, u64> = self
            .files
            .iter()
            .filter(|f| !f.dir)
            .filter_map(|f| {
                std::fs::metadata(&f.path)
                    .ok()
                    .map(|m| (f.name.clone(), m.len()))
            })
            .collect();
        self.ftp.settle_uploads(&sizes);
        if self.ftp.connecting_until.is_some() || self.ftp.queue.iter().any(|t| t.pct < 100) {
            ctx.request_repaint_after(Duration::from_millis(80));
        }

        self.layout(ui);
        if std::env::var("WEBCRAFT_EDIT").as_deref() == Ok("1")
            && !self.qa_inline_started
            && self.inline_edit.is_none()
        {
            if let Some(id) = self.selected {
                if let Some(b) = self.preview_boxes.iter().rev().find(|b| b.node == id) {
                    let rect = b.rect;
                    self.qa_inline_started = true;
                    self.begin_inline_edit(id, rect);
                    ctx.request_repaint();
                }
            }
        }
        self.floating_panels(&ctx);
        self.chat_window(&ctx);
        self.new_site_window(&ctx);
        self.about_window(&ctx);
        self.dialog_window(&ctx);
        self.element_context_menu(&ctx);
        self.toast_overlay(&ctx);
    }

    fn on_exit(&mut self) {
        if let Some(ctx) = self.ctx.clone() {
            let rect = ctx.input(|i| i.viewport().outer_rect);
            if let Some(r) = rect {
                if r.width() > 200.0 && r.height() > 200.0 {
                    self.prefs.window_pos = Some([r.min.x, r.min.y]);
                    self.prefs.window_size = Some([r.width(), r.height()]);
                }
            }
        }
        self.persist_chrome();
        save_prefs_file(&self.prefs);
    }
}

impl App {
    fn dropped_paths(&mut self, ctx: &Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        for file in dropped {
            let path = file.path().to_path_buf();
            if path.is_dir() {
                self.open_folder(path);
            } else {
                self.open_path(path.clone());
                self.push_recent(&path);
                self.screen = Screen::Editor;
            }
        }
    }
}

// ------------------------------------------------------------- helpers

pub fn human_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes}B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1}KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1}MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

pub fn human_age(modified: SystemTime) -> String {
    let seconds = SystemTime::now()
        .duration_since(modified)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if seconds < 90 {
        "just now".into()
    } else if seconds < 3600 {
        format!("{} min ago", seconds / 60)
    } else if seconds < 86_400 {
        format!("{} hours ago", seconds / 3600)
    } else {
        format!("{} days ago", seconds / 86_400)
    }
}

pub fn kind_of(path: &Path) -> u8 {
    match path
        .extension()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default()
        .as_str()
    {
        "css" | "less" | "scss" | "sass" => 1,
        "js" | "json" => 2,
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "ico" => 4,
        _ => 0,
    }
}

/// The New Document dialog's document-type row (0 HTML … 11 PHP template)
/// mapped to the kind `create_document` uses.
pub fn document_kind_for_type(index: u8) -> u8 {
    match index {
        0 => 0,  // HTML
        1 => 2,  // CSS
        2 => 4,  // LESS
        3 => 5,  // SCSS
        4 => 6,  // Sass
        5 => 3,  // JavaScript
        6 => 7,  // JSON
        7 => 1,  // PHP
        8 => 8,  // XML
        9 => 9,  // SVG
        10 => 10, // HTML template
        11 => 11, // PHP template
        _ => 0,
    }
}

/// The file extension each document kind is created with.
pub fn document_extension(kind: u8) -> &'static str {
    match kind {
        1 => ".php",
        2 => ".css",
        3 => ".js",
        4 => ".less",
        5 => ".scss",
        6 => ".sass",
        7 => ".json",
        8 => ".xml",
        9 => ".svg",
        10 => ".html",
        11 => ".php",
        _ => ".html",
    }
}

fn escape_html_text(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn escape_php_string(text: &str) -> String {
    text.replace('\\', "\\\\").replace('\'', "\\'")
}

/// Put a snippet's before/after text around the characters `start..end` of
/// `text`, clamped to the document. Character indices, not bytes.
pub fn apply_snippet(text: &str, before: &str, after: &str, start: usize, end: usize) -> String {
    let total = text.chars().count();
    let a = start.min(end).min(total);
    let b = start.max(end).min(total);
    let byte_a = crate::char_to_byte(text, a);
    let byte_b = crate::char_to_byte(text, b);
    let mut out = String::with_capacity(text.len() + before.len() + after.len());
    out.push_str(&text[..byte_a]);
    out.push_str(before);
    out.push_str(&text[byte_a..byte_b]);
    out.push_str(after);
    out.push_str(&text[byte_b..]);
    out
}

/// The word right before the caret that could be a snippet trigger: letters,
/// digits, `_` and `-`. Returns its character start and the word.
pub fn trigger_word_before(text: &str, caret: usize) -> Option<(usize, String)> {
    let chars: Vec<char> = text.chars().collect();
    let end = caret.min(chars.len());
    let mut start = end;
    while start > 0 {
        let c = chars[start - 1];
        if c.is_alphanumeric() || c == '_' || c == '-' {
            start -= 1;
        } else {
            break;
        }
    }
    if start == end {
        return None;
    }
    Some((start, chars[start..end].iter().collect()))
}

/// The starter file a new document of `kind` begins with. Each type gets the
/// right markup for its language, so a PHP page starts with PHP, a JSON file
/// with JSON, and so on.
pub fn document_starter(kind: u8, title: &str) -> String {
    let html_title = escape_html_text(title);
    match kind {
        1 => format!(
            "<?php\n// {title}\n$title = '{php}';\n?>\n<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n  <meta charset=\"utf-8\">\n  <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n  <title><?php echo $title; ?></title>\n  <link rel=\"stylesheet\" href=\"styles.css\">\n</head>\n<body>\n  <h1><?php echo $title; ?></h1>\n  <p>Start writing here.</p>\n</body>\n</html>\n",
            php = escape_php_string(title)
        ),
        2 => "/* New stylesheet */\nbody {\n  margin: 0;\n  font-family: Georgia, serif;\n}\n".to_string(),
        3 => "// New script\nconsole.log('hello');\n".to_string(),
        4 => "// New LESS stylesheet\n@ink: #222222;\n\nbody {\n  color: @ink;\n}\n".to_string(),
        5 => "// New SCSS stylesheet\n$ink: #222222;\n\nbody {\n  color: $ink;\n}\n".to_string(),
        6 => "// New Sass stylesheet (indented syntax)\n$ink: #222222\n\nbody\n  color: $ink\n"
            .to_string(),
        7 => "{\n  \"name\": \"new-document\",\n  \"version\": 1\n}\n".to_string(),
        8 => format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<page>\n  <title>{html_title}</title>\n</page>\n"
        ),
        9 => format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"600\" height=\"400\" viewBox=\"0 0 600 400\">\n  <rect width=\"600\" height=\"400\" fill=\"#eef1f5\"/>\n  <text x=\"300\" y=\"205\" text-anchor=\"middle\" font-family=\"Georgia, serif\" font-size=\"28\" fill=\"#2f3a45\">{html_title}</text>\n</svg>\n"
        ),
        10 => format!(
            "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n  <meta charset=\"utf-8\">\n  <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n  <title>{html_title}</title>\n  <link rel=\"stylesheet\" href=\"styles.css\">\n</head>\n<body>\n  <!-- TemplateBeginEditable name=\"content\" -->\n  <h1>{html_title}</h1>\n  <p>Start writing here.</p>\n  <!-- TemplateEndEditable -->\n</body>\n</html>\n"
        ),
        11 => format!(
            "<?php\n// {title}\n$title = '{php}';\n?>\n<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n  <meta charset=\"utf-8\">\n  <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n  <title><?php echo $title; ?></title>\n  <link rel=\"stylesheet\" href=\"styles.css\">\n</head>\n<body>\n  <!-- TemplateBeginEditable name=\"content\" -->\n  <h1><?php echo $title; ?></h1>\n  <p>Start writing here.</p>\n  <!-- TemplateEndEditable -->\n</body>\n</html>\n",
            php = escape_php_string(title)
        ),
        _ => format!(
            "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n  <meta charset=\"utf-8\">\n  <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n  <title>{html_title}</title>\n  <link rel=\"stylesheet\" href=\"styles.css\">\n</head>\n<body>\n  <h1>{html_title}</h1>\n  <p>Start writing here.</p>\n</body>\n</html>\n"
        ),
    }
}

/// Lowercase a folder name so it can be used as a page package.
fn package_slug(raw: &str) -> String {
    let mut out = String::new();
    for c in raw.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if c == '-' || c == '_' {
            out.push(c);
        } else if c == ' ' || c == '.' {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "slices".to_string()
    } else {
        trimmed
    }
}

/// A folder under `root` that does not exist yet: `base`, `base-2`, `base-3`…
fn unique_dir(root: &Path, base: &str) -> PathBuf {
    let mut candidate = root.join(base);
    let mut n = 2;
    while candidate.exists() {
        candidate = root.join(format!("{base}-{n}"));
        n += 1;
    }
    candidate
}

/// Copy an exported folder (images, scripts, HTML) into the site.
fn copy_tree(src: &Path, dest: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dest)?;
    for entry in walkdir::WalkDir::new(src)
        .min_depth(1)
        .max_depth(6)
        .sort_by_file_name()
        .into_iter()
        .flatten()
    {
        let rel = entry.path().strip_prefix(src).unwrap_or(entry.path());
        let target = dest.join(rel);
        if entry.file_type().is_dir() {
            std::fs::create_dir_all(&target)?;
        } else if entry.file_type().is_file() {
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

fn first_html(dir: &Path) -> Option<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| e.path().is_file())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| {
            let lower = n.to_ascii_lowercase();
            lower.ends_with(".html") || lower.ends_with(".htm")
        })
        .collect();
    names.sort();
    names
        .iter()
        .find(|n| n.to_ascii_lowercase() == "index.html")
        .cloned()
        .or_else(|| names.first().cloned())
}

/// Build a page for an export that shipped images only. Slices are stacked in
/// export order, either in a table, as absolute layers, or as CSS backgrounds.
fn build_slice_page(title: &str, layout: u8, files: &[(String, u32, u32)]) -> String {
    let max_w = files.iter().map(|f| f.1).max().unwrap_or(0).max(320);
    let total_h: u32 = files.iter().map(|f| f.2).sum();
    let mut body = String::new();
    let mut y = 0u32;
    match layout {
        1 => {
            body.push_str(&format!(
                "<div style=\"position:relative;width:{max_w}px;height:{total_h}px;margin:0 auto;background:#ffffff;\">\n"
            ));
            for (name, w, h) in files {
                body.push_str(&format!(
                    "  <div style=\"position:absolute;left:0;top:{y}px;width:{w}px;height:{h}px;\"><img src=\"{name}\" width=\"{w}\" height=\"{h}\" alt=\"\" border=\"0\" style=\"display:block\" /></div>\n"
                ));
                y += h;
            }
            body.push_str("</div>\n");
        }
        2 => {
            body.push_str(&format!(
                "<div style=\"position:relative;width:{max_w}px;height:{total_h}px;margin:0 auto;background:#ffffff;\">\n"
            ));
            for (name, w, h) in files {
                body.push_str(&format!(
                    "  <div style=\"position:absolute;left:0;top:{y}px;width:{w}px;height:{h}px;background-image:url('{name}');background-repeat:no-repeat;\"></div>\n"
                ));
                y += h;
            }
            body.push_str("</div>\n");
        }
        _ => {
            body.push_str("<table border=\"0\" cellpadding=\"0\" cellspacing=\"0\" style=\"border-collapse:collapse;margin:0 auto;\">\n");
            for (name, w, h) in files {
                body.push_str(&format!(
                    "  <tr><td style=\"padding:0;\"><img src=\"{name}\" width=\"{w}\" height=\"{h}\" alt=\"\" border=\"0\" style=\"display:block\" /></td></tr>\n"
                ));
            }
            body.push_str("</table>\n");
        }
    }
    format!(
        "<!DOCTYPE html>\n<html>\n<head>\n<meta http-equiv=\"Content-Type\" content=\"text/html; charset=utf-8\" />\n<title>{title}</title>\n<style type=\"text/css\">\nbody {{ margin: 0; padding: 0; background: #ffffff; }}\n</style>\n</head>\n<body>\n{body}</body>\n</html>\n"
    )
}

pub fn attr(node: &dw_engine::NNode, name: &str) -> Option<String> {
    node.attrs
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case(name))
        .map(|a| a.value.clone())
}

/// Split `<h2 class="title">` into ("h2", " class=\"title\">").
fn split_open_tag(open: &str) -> Option<(String, String)> {
    let rest = open.strip_prefix('<')?;
    if rest.starts_with('/') || rest.starts_with('!') || rest.starts_with('?') {
        return None;
    }
    let stop = rest
        .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
        .unwrap_or(rest.len());
    if stop == 0 {
        return None;
    }
    Some((rest[..stop].to_string(), rest[stop..].to_string()))
}

/// Replace a node's opening tag (and its closing tag when the name changes),
/// keeping the content and every other byte of the document untouched.
fn replace_element_tag(
    html: &str,
    node: &dw_engine::NNode,
    new_open: &str,
    new_name: &str,
) -> Option<String> {
    if node.kind != 0 {
        return None;
    }
    // A void element has no closing tag, so only its opening tag is swapped.
    if node.void {
        let mut out = String::with_capacity(html.len() + new_open.len());
        out.push_str(html.get(..node.start)?);
        out.push_str(new_open);
        out.push_str(html.get(node.open_end..)?);
        return Some(out);
    }
    let close = html.get(node.inner_end..node.end)?;
    let new_close = if close.starts_with("</") {
        let after = &close[2..];
        let stop = after.find('>').unwrap_or(after.len());
        format!("</{new_name}{}", &after[stop..])
    } else {
        close.to_string()
    };
    let mut out = String::with_capacity(html.len() + new_open.len());
    out.push_str(html.get(..node.start)?);
    out.push_str(new_open);
    out.push_str(html.get(node.open_end..node.inner_end)?);
    out.push_str(&new_close);
    out.push_str(html.get(node.end..)?);
    Some(out)
}

/// Tags that never take a closing tag or page text.
fn is_void_tag(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

pub fn line_of(text: &str, offset: usize) -> usize {
    let offset = offset.min(text.len());
    text[..offset].bytes().filter(|b| *b == b'\n').count() + 1
}

pub fn char_to_byte(text: &str, index: usize) -> usize {
    text.char_indices()
        .nth(index)
        .map(|(b, _)| b)
        .unwrap_or(text.len())
}

pub fn parse_px_value(value: &str) -> f32 {
    value
        .trim()
        .trim_end_matches("px")
        .trim_end_matches('%')
        .trim()
        .parse::<f32>()
        .unwrap_or(0.0)
}

/// A length only when the value really is a number or a px length.
pub fn px_value(value: &str) -> Option<f32> {
    let v = value.trim();
    if v.ends_with("px") || v.parse::<f32>().is_ok() {
        Some(parse_px_value(v))
    } else {
        None
    }
}

pub fn decode_entities(text: &str) -> String {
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

pub fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
    out
}

/// Escape a value written between double quotes (attributes).
fn escape_attr(text: &str) -> String {
    escape_html(text).replace('"', "&quot;")
}

/// Turn a display label into a safe class/name/id token.
fn slug_attr(value: &str, fallback: &str) -> String {
    let mut out = String::new();
    for c in value.trim().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if (c == ' ' || c == '-' || c == '_') && !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_matches('-').to_string();
    if out.is_empty()
        || out
            .chars()
            .next()
            .map(|c| c.is_ascii_digit())
            .unwrap_or(false)
    {
        fallback.to_string()
    } else {
        out
    }
}

/// Keep a typed CSS length simple: digits, dot, %, px/em/rem and auto only.
fn safe_css_value(value: &str, fallback: &str) -> String {
    let v = value.trim().to_ascii_lowercase();
    if v.is_empty() {
        return fallback.to_string();
    }
    if v == "auto" {
        return v;
    }
    let (number, unit) = if let Some(n) = v.strip_suffix("rem") {
        (n, "rem")
    } else if let Some(n) = v.strip_suffix("px") {
        (n, "px")
    } else if let Some(n) = v.strip_suffix("em") {
        (n, "em")
    } else if let Some(n) = v.strip_suffix("vw") {
        (n, "vw")
    } else if let Some(n) = v.strip_suffix('%') {
        (n, "%")
    } else {
        (v.as_str(), "")
    };
    let ok = !number.is_empty()
        && number.chars().all(|c| c.is_ascii_digit() || c == '.')
        && (unit != "" || !v.is_empty());
    if ok { v } else { fallback.to_string() }
}

/// Collect the contents of `<style>` elements so the live view and the CSS
/// inspector can see inline rules too.
fn inline_styles(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let mut out = String::new();
    let mut from = 0;
    while let Some(p) = lower[from..].find("<style") {
        let start_tag = from + p;
        let Some(gt) = lower[start_tag..].find('>') else {
            break;
        };
        let body = start_tag + gt + 1;
        let Some(end) = lower[body..].find("</style>") else {
            break;
        };
        let block = &html[body..body + end];
        out.push_str(&block.replace("<!--", "").replace("-->", ""));
        out.push('\n');
        from = body + end + 8;
    }
    out
}

fn window_icon() -> std::sync::Arc<egui::IconData> {
    let bytes = include_bytes!("../assets/stag.png");
    let fallback = egui::IconData {
        rgba: vec![0x2c, 0xc8, 0x2c, 0xff],
        width: 1,
        height: 1,
    };
    let Ok(image) = image::load_from_memory(bytes) else {
        return std::sync::Arc::new(fallback);
    };
    let small = image.resize_exact(64, 64, image::imageops::FilterType::Lanczos3);
    let rgba = small.to_rgba8();
    std::sync::Arc::new(egui::IconData {
        rgba: rgba.as_raw().clone(),
        width: rgba.width(),
        height: rgba.height(),
    })
}

// ---------------------------------------------------------------- prefs & workspaces

fn prefs_path() -> PathBuf {
    config_dir().join("webcraft-prefs.json")
}

fn workspaces_path() -> PathBuf {
    config_dir().join("webcraft-workspaces.json")
}

pub fn load_prefs() -> Prefs {
    std::fs::read_to_string(prefs_path())
        .ok()
        .and_then(|s| serde_json::from_str::<Prefs>(&s).ok())
        .unwrap_or_default()
}

pub fn save_prefs_file(prefs: &Prefs) {
    let _ = std::fs::create_dir_all(config_dir());
    if let Ok(text) = serde_json::to_string_pretty(prefs) {
        let _ = std::fs::write(prefs_path(), text);
    }
}

pub fn load_workspaces() -> Vec<SavedWorkspace> {
    std::fs::read_to_string(workspaces_path())
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<SavedWorkspace>>(&s).ok())
        .unwrap_or_default()
}

pub fn save_workspaces_file(list: &[SavedWorkspace]) {
    let _ = std::fs::create_dir_all(config_dir());
    if let Ok(text) = serde_json::to_string_pretty(list) {
        let _ = std::fs::write(workspaces_path(), text);
    }
}

pub fn builtin_workspace(name: &str) -> Option<WorkspaceSnapshot> {
    match name {
        "Standard" => Some(WorkspaceSnapshot {
            mode: 1,
            show_files: true,
            show_dom: true,
            show_props: false,
            show_right: true,
            show_rail: true,
        }),
        "Developer" => Some(WorkspaceSnapshot {
            mode: 0,
            show_files: true,
            show_dom: true,
            show_props: false,
            show_right: true,
            show_rail: true,
        }),
        "Designer" => Some(WorkspaceSnapshot {
            mode: 2,
            show_files: true,
            show_dom: true,
            show_props: true,
            show_right: true,
            show_rail: true,
        }),
        "Coder" => Some(WorkspaceSnapshot {
            mode: 0,
            show_files: false,
            show_dom: false,
            show_props: false,
            show_right: false,
            show_rail: true,
        }),
        _ => None,
    }
}

pub fn workspace_names(saved: &[SavedWorkspace]) -> Vec<String> {
    let mut names: Vec<String> = ["Standard", "Developer", "Designer", "Coder"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    for w in saved {
        if !names.iter().any(|n| n == &w.name) {
            names.push(w.name.clone());
        }
    }
    names
}

/// Apply prefs that must be visible before the UI boots (accent, code size, gutter).
pub fn apply_chrome_prefs(ctx: &Context, prefs: &Prefs) {
    let (r, g, b) = ACCENTS[prefs.accent.min(ACCENTS.len() - 1)];
    let accent = egui::Color32::from_rgb(r, g, b);
    ctx.set_theme(egui::ThemePreference::Dark);
    let mut style = (*ctx.global_style()).clone();
    style.visuals.selection.bg_fill = accent.gamma_multiply(0.55);
    style.visuals.selection.stroke = egui::Stroke::new(1.0, accent);
    style.visuals.hyperlink_color = accent;
    ctx.set_global_style(style);
    theme::set_code_size(match prefs.code_size {
        0 => 10.5,
        2 => 15.0,
        _ => 12.5,
    });
    let gutter = if prefs.gutter >= GUTTER_SWATCHES.len() {
        let [r, g, b] = prefs.gutter_custom;
        egui::Color32::from_rgb(r, g, b)
    } else {
        let (r, g, b) = GUTTER_SWATCHES[prefs.gutter];
        egui::Color32::from_rgb(r, g, b)
    };
    theme::set_gutter_bg(gutter);
}

impl App {
    // ---------------------------------------------------------- background

    pub fn poll_background(&mut self, ctx: &Context) {
        // Chat reply in flight.
        self.chat_poll(ctx);
        // AI build reply streaming in.
        let mut ai_events: Vec<stream::StreamEvent> = Vec::new();
        let mut ai_disconnected = false;
        if let Some(rx) = &self.ai.pending {
            loop {
                match rx.try_recv() {
                    Ok(event) => ai_events.push(event),
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        ai_disconnected = true;
                        break;
                    }
                }
            }
        }
        let mut ai_done: Option<Result<(), String>> = None;
        for event in ai_events {
            match event {
                stream::StreamEvent::Connected => {
                    self.ai.push_log("Connected — waiting for the first token.");
                }
                stream::StreamEvent::Think(text) => {
                    self.ai.live_think.push_str(&text);
                    self.ai.live_phase = 1;
                }
                stream::StreamEvent::Text(text) => {
                    self.ai.live_text.push_str(&text);
                    self.ai.live_phase = 2;
                }
                stream::StreamEvent::Done => {
                    ai_done = Some(Ok(()));
                    break;
                }
                stream::StreamEvent::Error(message) => {
                    ai_done = Some(Err(message));
                    break;
                }
            }
        }
        if ai_disconnected && ai_done.is_none() {
            ai_done = Some(Err("The AI request ended without a reply.".into()));
        }
        if let Some(result) = ai_done {
            let secs = self.ai.started.map(|s| s.elapsed().as_secs()).unwrap_or(0);
            let text = std::mem::take(&mut self.ai.live_text);
            let thinking = std::mem::take(&mut self.ai.live_think);
            self.ai.pending = None;
            self.ai.started = None;
            self.ai.live_phase = 0;
            match result {
                Ok(()) if !text.trim().is_empty() => {
                    self.ai.push_log(format!(
                        "Reply received after {secs} s ({} characters of HTML/CSS).",
                        text.chars().count()
                    ));
                    let files = ai::AiState::parse_files(&text);
                    let dest = self
                        .ai
                        .pending_dir
                        .take()
                        .unwrap_or_else(|| self.root.clone());
                    self.apply_ai_files(files, &dest);
                }
                Ok(()) => {
                    self.ai.push_log(format!(
                        "The model finished after {secs} s without writing a website."
                    ));
                    self.ai.status =
                        "The model finished without writing a website. Try a shorter description."
                            .into();
                    self.ai.status_kind = 3;
                }
                Err(message) => {
                    if !thinking.trim().is_empty() {
                        self.ai.push_log(format!(
                            "The model had written {} characters of thinking before it stopped.",
                            thinking.chars().count()
                        ));
                    }
                    self.ai.push_log(format!("Request failed: {message}"));
                    self.ai.status = message;
                    self.ai.status_kind = 3;
                }
            }
            ctx.request_repaint();
        } else if self.ai.pending.is_some() {
            if let Some(s) = self.ai.started {
                let secs = s.elapsed().as_secs();
                let wait = ai::wait_words(self.ai.timeout_secs);
                self.ai.status = match self.ai.live_phase {
                    1 => format!(
                        "Thinking… {secs} s · {} characters so far (waits up to {wait} of silence)",
                        self.ai.live_think.chars().count()
                    ),
                    2 => format!(
                        "Writing the site… {secs} s · {} characters so far (waits up to {wait} of silence)",
                        self.ai.live_text.chars().count() + self.ai.live_think.chars().count()
                    ),
                    _ => format!(
                        "Waiting for the model… {secs} s (allows up to {wait} of silence; the window stays usable)"
                    ),
                };
            }
            ctx.request_repaint_after(Duration::from_millis(80));
        }
        // Model-list request from the AI windows.
        if self.ai.model_pending.is_some() {
            match self.ai.poll_models() {
                Some(Ok(_)) => {
                    self.ai.save(&config_dir());
                    ctx.request_repaint();
                }
                Some(Err(_)) => {
                    self.ai.status_kind = 0;
                    ctx.request_repaint();
                }
                None => {
                    ctx.request_repaint_after(Duration::from_millis(200));
                }
            }
        }
        // Server-and-model check result.
        if let Some(rx) = &self.ai_test {
            match rx.try_recv() {
                Ok(Ok((kind, msg))) => {
                    self.ai.push_log(msg.clone());
                    self.ai.status = msg;
                    self.ai.status_kind = kind;
                    self.ai_test = None;
                }
                Ok(Err(msg)) => {
                    self.ai.push_log(msg.clone());
                    self.ai.status = msg;
                    self.ai.status_kind = 3;
                    self.ai_test = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(120));
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.ai.status = "The connection test ended unexpectedly.".into();
                    self.ai.status_kind = 3;
                    self.ai_test = None;
                }
            }
        }
    }

    // ---------------------------------------------------------- workspaces

    pub fn snapshot_now(&self) -> WorkspaceSnapshot {
        WorkspaceSnapshot {
            mode: match self.mode {
                Mode::Code => 0,
                Mode::Split => 1,
                Mode::Design => 2,
                Mode::SplitH => 3,
            },
            show_files: self.show_files,
            show_dom: self.show_dom,
            show_props: self.show_props,
            show_right: self.show_right,
            show_rail: self.show_rail,
        }
    }

    pub fn apply_snapshot(&mut self, snap: WorkspaceSnapshot) {
        self.mode = match snap.mode {
            0 => Mode::Code,
            2 => Mode::Design,
            3 => Mode::SplitH,
            _ => Mode::Split,
        };
        self.show_files = snap.show_files;
        self.show_dom = snap.show_dom;
        self.show_props = snap.show_props;
        self.show_right = snap.show_right;
        self.show_rail = snap.show_rail;
        self.prefs.show_rail = snap.show_rail;
        self.prefs.show_right = snap.show_right;
        self.prefs.workspace.clear();
    }

    pub fn apply_workspace_by_name(&mut self, name: &str) {
        let snap = builtin_workspace(name).or_else(|| {
            self.workspaces
                .iter()
                .find(|w| w.name == name)
                .map(|w| w.snapshot)
        });
        if let Some(snap) = snap {
            self.apply_snapshot(snap);
            self.prefs.workspace = name.to_string();
            self.persist_chrome();
        }
    }

    pub fn save_current_workspace(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            self.toast("Give the workspace a name first");
            return;
        }
        let snap = self.snapshot_now();
        if let Some(existing) = self.workspaces.iter_mut().find(|w| w.name == name) {
            existing.snapshot = snap;
        } else {
            self.workspaces.push(SavedWorkspace {
                name: name.to_string(),
                snapshot: snap,
            });
        }
        save_workspaces_file(&self.workspaces);
        self.prefs.workspace = name.to_string();
        self.persist_chrome();
        self.toast(format!("Workspace “{name}” saved"));
    }

    pub fn delete_workspace(&mut self, name: &str) {
        self.workspaces.retain(|w| w.name != name);
        save_workspaces_file(&self.workspaces);
        if self.prefs.workspace == name {
            self.prefs.workspace = "Standard".into();
            self.apply_workspace_by_name("Standard");
        }
    }

    pub fn reset_panel_layout(&mut self) {
        self.prefs.floats.clear();
        self.apply_workspace_by_name("Standard");
        self.toast("Panel layout reset to Standard");
    }

    pub fn persist_chrome(&mut self) {
        self.prefs.rulers = self.rulers;
        self.prefs.show_rail = self.show_rail;
        self.prefs.show_right = self.show_right;
        self.prefs.templates = self
            .templates
            .iter()
            .map(|p| p.display().to_string())
            .collect();
        save_prefs_file(&self.prefs);
    }

    pub fn persist_prefs(&mut self) {
        self.persist_chrome();
    }

    pub fn apply_accent_now(&mut self, ctx: &Context, index: usize) {
        self.prefs.accent = index.min(ACCENTS.len() - 1);
        apply_chrome_prefs(ctx, &self.prefs);
        self.persist_chrome();
    }

    // ---------------------------------------------------------- file operations

    pub(crate) fn unique_path(dir: &std::path::Path, name: &str) -> PathBuf {
        let base = PathBuf::from(name);
        let stem = base
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "page".into());
        let ext = base.extension().map(|s| s.to_string_lossy().to_string());
        let mut candidate = dir.join(name);
        let mut n = 2;
        while candidate.exists() {
            let with = match &ext {
                Some(e) => format!("{stem}-{n}.{e}"),
                None => format!("{stem}-{n}"),
            };
            candidate = dir.join(with);
            n += 1;
        }
        candidate
    }

    pub fn create_document(&mut self, name: &str, title: &str, kind: u8) {
        let clean = name.trim();
        if clean.is_empty() {
            self.toast("Give the file a name first");
            return;
        }
        let mut file = clean.to_string();
        if std::path::Path::new(&file).extension().is_none() {
            file.push_str(document_extension(kind));
        }
        let path = Self::unique_path(&self.root, &file);
        let content = document_starter(kind, title);
        if std::fs::write(&path, &content).is_err() {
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

    pub fn duplicate_path(&mut self, path: &std::path::Path) {
        let Some(dir) = path.parent() else { return };
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "page".into());
        let ext = path
            .extension()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "html".into());
        let target = Self::unique_path(dir, &format!("{stem}-copy.{ext}"));
        match std::fs::copy(path, &target) {
            Ok(_) => {
                self.scan_files();
                self.open_path(target.clone());
                self.push_recent(&target);
                self.screen = Screen::Editor;
                self.toast(format!(
                    "Duplicated as {}",
                    target
                        .file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default()
                ));
            }
            Err(_) => self.toast("Could not duplicate the file"),
        }
    }

    pub fn copy_current_page(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let path = tab.path.clone();
        self.duplicate_path(&path);
    }

    pub fn delete_path(&mut self, path: &std::path::Path) {
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let answer = rfd::MessageDialog::new()
            .set_title("Delete file")
            .set_description(format!("Delete {name}? This cannot be undone."))
            .set_buttons(rfd::MessageButtons::YesNo)
            .show();
        if answer != rfd::MessageDialogResult::Yes {
            return;
        }
        if std::fs::remove_file(path).is_err() {
            self.toast("Could not delete the file");
            return;
        }
        if let Some(i) = self.tabs.iter().position(|t| t.path == path) {
            self.tabs.remove(i);
            self.settle_after_tab_close();
        }
        self.templates.retain(|p| p != path);
        self.persist_chrome();
        self.scan_files();
        self.reload();
        self.toast(format!("Deleted {name}"));
    }

    pub fn rename_path(&mut self, path: &std::path::Path, new_name: &str) {
        let new_name = new_name.trim();
        if new_name.is_empty() {
            self.toast("Give the file a name first");
            return;
        }
        let Some(dir) = path.parent() else { return };
        let target = dir.join(new_name);
        if target.exists() {
            self.toast("A file with that name already exists");
            return;
        }
        if std::fs::rename(path, &target).is_err() {
            self.toast("Could not rename the file");
            return;
        }
        for tab in &mut self.tabs {
            if tab.path == path {
                tab.path = target.clone();
                tab.name = target
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default();
            }
        }
        if let Some(pos) = self.recents.iter().position(|p| p == path) {
            self.recents[pos] = target.clone();
            self.save_recents();
        }
        if let Some(pos) = self.templates.iter().position(|p| p == path) {
            self.templates[pos] = target.clone();
            self.persist_chrome();
        }
        self.scan_files();
        self.toast(format!("Renamed to {new_name}"));
    }

    pub fn create_file_dialog_target(&self) -> Option<PathBuf> {
        Some(self.root.clone())
    }

    pub fn new_file_in_panel(&mut self, name: &str) {
        let clean = name.trim();
        if clean.is_empty() {
            self.toast("Give the file a name first");
            return;
        }
        let path = Self::unique_path(&self.root, clean);
        let content = if clean.ends_with(".css") {
            "/* New stylesheet */\n".to_string()
        } else if clean.ends_with(".js") {
            "// New script\n".to_string()
        } else {
            format!(
                "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n  <meta charset=\"utf-8\">\n  <title>{clean}</title>\n</head>\n<body>\n</body>\n</html>\n"
            )
        };
        if std::fs::write(&path, content).is_err() {
            self.toast("Could not create the file");
            return;
        }
        self.scan_files();
        self.open_path(path.clone());
        self.push_recent(&path);
        self.toast(format!("Created {}", clean));
    }

    pub fn open_file_by_index(&mut self, path: &std::path::Path) {
        self.open_path(path.to_path_buf());
        self.screen = Screen::Editor;
    }

    // ---------------------------------------------------------- templates

    pub fn is_template(&self, path: &std::path::Path) -> bool {
        self.templates.iter().any(|p| p == path)
    }

    pub fn toggle_template(&mut self, path: &std::path::Path) {
        if path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .as_deref()
            != Some("html")
        {
            self.toast("Only HTML pages can be master templates");
            return;
        }
        if self.is_template(path) {
            self.templates.retain(|p| p != path);
            self.toast("No longer a master template");
        } else {
            self.templates.push(path.to_path_buf());
            self.toast("Marked as a master template");
        }
        self.persist_chrome();
    }

    /// Create a page from a template, swapping the <title> for the new title.
    pub fn new_page_from_template(&mut self, template: &std::path::Path, title: &str) {
        let stem = template
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "page".into());
        let dir = template
            .parent()
            .map(std::path::Path::to_path_buf)
            .unwrap_or_else(|| self.root.clone());
        let target = Self::unique_path(&dir, &format!("{stem}-page.html"));
        let Ok(mut html) = std::fs::read_to_string(template) else {
            self.toast("Could not read the template");
            return;
        };
        let title = title.trim();
        if !title.is_empty() {
            if let Some(start) = html.find("<title>") {
                if let Some(end) = html[start..].find("</title>") {
                    let mut next = String::with_capacity(html.len() + 32);
                    next.push_str(&html[..start + "<title>".len()]);
                    next.push_str(title);
                    next.push_str(&html[start + end..]);
                    html = next;
                }
            }
        }
        if std::fs::write(&target, &html).is_err() {
            self.toast("Could not create the page");
            return;
        }
        self.scan_files();
        self.open_path(target.clone());
        self.push_recent(&target);
        self.screen = Screen::Editor;
        self.toast(format!(
            "Created page from {}",
            target
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default()
        ));
    }

    // ---------------------------------------------------------- commands

    pub fn run_lint(&mut self) {
        let html = self.preview_html();
        self.d.lint = dw_engine::api_lint(&html);
        self.dialog = Dialog::Lint;
    }

    pub fn clean_up_html(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        if tab.kind != 0 {
            self.toast("Open an HTML page first");
            return;
        }
        let cleaned = self.tabs[self.active]
            .text
            .lines()
            .map(|l| l.trim_end())
            .collect::<Vec<_>>()
            .join("\n");
        let collapsed = {
            let mut out = String::with_capacity(cleaned.len());
            let mut blanks = 0;
            for line in cleaned.lines() {
                if line.trim().is_empty() {
                    blanks += 1;
                    if blanks <= 1 {
                        out.push('\n');
                    }
                    continue;
                }
                blanks = 0;
                out.push_str(line);
                out.push('\n');
            }
            out
        };
        let i = self.active;
        self.undo
            .push((i, self.tabs[i].text.clone(), collapsed.clone()));
        self.tabs[i].text = collapsed;
        self.tabs[i].tokens_stale = true;
        self.reload();
        self.toast("HTML cleaned up");
    }

    pub fn check_links(&mut self) {
        let mut links = Vec::new();
        for node in &self.dom {
            if node.kind != 0 || !node.tag.eq_ignore_ascii_case("a") {
                continue;
            }
            let href = attr(node, "href").unwrap_or_default();
            let placeholder = href.trim().is_empty() || href.trim() == "#";
            links.push((
                if href.is_empty() {
                    "(no href)".into()
                } else {
                    href
                },
                node.start,
                placeholder,
            ));
        }
        self.d.links = links;
        self.dialog = Dialog::CheckLinks;
    }

    pub fn run_find_in_files(&mut self) {
        let query = self.d.find_files_query.trim().to_string();
        self.d.find_files_results.clear();
        if query.is_empty() {
            return;
        }
        let needle = if self.d.find_files_case {
            query.clone()
        } else {
            query.to_lowercase()
        };
        let mut results = Vec::new();
        for f in &self.files {
            if f.dir || f.kind > 2 {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&f.path) else {
                continue;
            };
            for (i, line) in text.lines().enumerate() {
                let hay = if self.d.find_files_case {
                    line.to_string()
                } else {
                    line.to_lowercase()
                };
                if hay.contains(&needle) {
                    results.push((
                        f.path.clone(),
                        i + 1,
                        line.trim().chars().take(90).collect(),
                    ));
                    if results.len() >= 200 {
                        self.d.find_files_results = results;
                        return;
                    }
                }
            }
        }
        self.d.find_files_results = results;
    }

    pub fn reveal_line(&mut self, line: usize) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let offset = tab
            .text
            .lines()
            .take(line.saturating_sub(1))
            .map(|l| l.len() + 1)
            .sum::<usize>()
            .min(tab.text.len());
        self.reveal = Some((offset, offset.min(tab.text.len()) + 1));
        self.scroll_line = Some(line);
    }

    pub fn open_line_in_file(&mut self, path: &std::path::Path, line: usize) {
        self.open_path(path.to_path_buf());
        self.screen = Screen::Editor;
        self.scroll_line = Some(line);
    }

    // ---------------------------------------------------------- history

    /// Any direct write to a tab's text goes through here so the code view
    /// knows its colour runs are stale. The runs are rebuilt on the next
    /// frame instead of on every painted frame.
    pub fn touch_text(&mut self, i: usize) {
        if let Some(t) = self.tabs.get_mut(i) {
            t.tokens_stale = true;
        }
    }

    pub fn push_undo(&mut self, tab: usize, before: &str, after: &str) {
        if before == after {
            return;
        }
        self.touch_text(tab);
        self.undo.push((tab, before.to_string(), after.to_string()));
        let cap = (self.prefs.opts.history_steps as usize).clamp(1, 200);
        while self.undo.len() > cap {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.typing_group = false;
    }

    /// Fold a keystroke into the open typing group so one Ctrl+Z restores the
    /// whole run instead of one character. A pause, a different tab, an undo
    /// or any canvas edit starts a fresh group.
    pub fn note_text_edit(&mut self, tab: usize, before: &str) {
        if before
            == self
                .tabs
                .get(tab)
                .map(|t| t.text.as_str())
                .unwrap_or(before)
        {
            return;
        }
        let same_group = self.typing_group && self.undo.last().map(|(t, _, _)| *t) == Some(tab);
        if same_group {
            if let Some((_, _, after)) = self.undo.last_mut() {
                *after = self.tabs[tab].text.clone();
            }
        } else {
            self.push_undo(tab, before, &self.tabs[tab].text.clone());
            self.typing_group = true;
        }
    }

    pub fn redo(&mut self) {
        if let Some((i, before, after)) = self.redo.pop() {
            if let Some(tab) = self.tabs.get_mut(i) {
                tab.text = after.clone();
                tab.tokens_stale = true;
                let is_html = tab.kind == 0;
                self.active = i;
                self.undo.push((i, before, after));
                if is_html {
                    self.reload();
                }
                self.typing_group = false;
                self.toast("Redo");
            }
        }
    }

    // ---------------------------------------------------------- text styles

    /// Toggle bold/italic/underline/strikethrough on the selected element by
    /// writing inline styles; falls back to wrapping a code selection.
    pub fn toggle_text_style(&mut self, kind: &str) {
        let Some(id) = self.selected else {
            self.toast("Select an element first");
            return;
        };
        let html = self.html_text();
        let node = self.dom.get(id).cloned();
        let Some(node) = node else { return };
        let styles = dw_engine::api_inline_style(&node);
        let get = |prop: &str| {
            styles
                .iter()
                .find(|(p, _)| p.eq_ignore_ascii_case(prop))
                .map(|(_, v)| v.to_ascii_lowercase())
                .unwrap_or_default()
        };
        let toggle =
            |current: String, on_v: &str, off_v: &str, prop: &str, html: String| -> String {
                let next = if current.contains(on_v) {
                    off_v.to_string()
                } else {
                    on_v.to_string()
                };
                dw_engine::api_style_set(&html, id, prop, &next)
            };
        let html = match kind {
            "bold" => toggle(get("font-weight"), "700", "400", "font-weight", html),
            "italic" => toggle(get("font-style"), "italic", "normal", "font-style", html),
            "underline" => {
                let cur = get("text-decoration-line");
                let has = cur.contains("underline");
                let mut parts: Vec<&str> = cur
                    .split_whitespace()
                    .filter(|p| *p != "underline")
                    .collect();
                if !has {
                    parts.push("underline");
                }
                let joined = if parts.is_empty() {
                    "none".into()
                } else {
                    parts.join(" ")
                };
                dw_engine::api_style_set(&html, id, "text-decoration-line", &joined)
            }
            "strike" => {
                let cur = get("text-decoration-line");
                let has = cur.contains("line-through");
                let mut parts: Vec<&str> = cur
                    .split_whitespace()
                    .filter(|p| *p != "line-through")
                    .collect();
                if !has {
                    parts.push("line-through");
                }
                let joined = if parts.is_empty() {
                    "none".into()
                } else {
                    parts.join(" ")
                };
                dw_engine::api_style_set(&html, id, "text-decoration-line", &joined)
            }
            _ => html,
        };
        self.set_html(html);
        self.toast(match kind {
            "bold" => "Bold toggled",
            "italic" => "Italic toggled",
            "underline" => "Underline toggled",
            "strike" => "Strikethrough toggled",
            _ => "Style toggled",
        });
    }

    pub fn clear_formatting(&mut self) {
        let Some(id) = self.selected else {
            self.toast("Select an element first");
            return;
        };
        let mut html = self.html_text();
        for (prop, value) in [
            ("font-weight", "400"),
            ("font-style", "normal"),
            ("text-decoration-line", "none"),
        ] {
            html = dw_engine::api_style_set(&html, id, prop, value);
        }
        self.set_html(html);
        self.toast("Formatting reset for this element");
    }

    /// Format › Paragraph Format: retag the selected block in place so the
    /// page keeps its text, classes and styles; with nothing selected the
    /// matching snippet is inserted as before.
    pub fn set_paragraph_format(&mut self, tag: &str) {
        let tag = tag
            .trim()
            .trim_start_matches('<')
            .trim_end_matches('>')
            .to_ascii_lowercase();
        if tag.is_empty() {
            return;
        }
        let Some(id) = self.selected else {
            let snippet = format!("<{tag}>New text</{tag}>");
            self.insert_html(&snippet);
            return;
        };
        let Some(node) = self.dom.get(id).cloned() else {
            return;
        };
        if node.kind != 0 || node.void {
            self.toast("Select a text block (a paragraph, heading or div) first");
            return;
        }
        if node.tag.eq_ignore_ascii_case(&tag) {
            self.toast(format!("Already a <{}>", node.tag));
            return;
        }
        let html = self.html_text();
        let new_open = match html.get(node.start..node.open_end) {
            Some(open) => {
                let after_lt = &open[1..];
                let stop = after_lt
                    .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
                    .unwrap_or(after_lt.len());
                format!("<{tag}{}", &after_lt[stop..])
            }
            None => return,
        };
        let Some(updated) = replace_element_tag(&html, &node, &new_open, &tag) else {
            self.toast("Could not change that tag");
            return;
        };
        self.set_html(updated);
        if id < self.dom.len() {
            self.select_node(id, false);
        }
        self.toast(format!("Paragraph format: <{tag}>"));
    }

    /// Format › Align: set text-align on the selected block in place. The
    /// property bar's Align buttons use the same CSS, so both stay in sync.
    pub fn align_selected(&mut self, align: &str) {
        let align = match align {
            "left" | "center" | "right" | "justify" => align,
            _ => return,
        };
        let Some(id) = self.selected else {
            self.toast("Select an element first");
            return;
        };
        if self.dom.get(id).map(|n| n.kind) != Some(0) {
            self.toast("Select an element first");
            return;
        }
        self.bar_align = align.to_string();
        self.apply_style_attr("text-align", align);
        let label = match align {
            "left" => "left",
            "center" => "center",
            "right" => "right",
            _ => "justified",
        };
        self.toast(format!("Text aligned {label}"));
    }

    /// Format › Indent / Outdent. Each step adds or removes 24px of left
    /// margin, which the live canvas and a real browser both understand.
    pub fn indent_selected(&mut self, steps: i32) {
        let Some(id) = self.selected else {
            self.toast("Select an element first");
            return;
        };
        let Some(node) = self.dom.get(id) else { return };
        let current = dw_engine::api_inline_style(node)
            .into_iter()
            .find(|(p, _)| p.eq_ignore_ascii_case("margin-left"))
            .and_then(|(_, v)| crate::px_value(&v))
            .unwrap_or(0.0);
        let next = (current + steps as f32 * 24.0).max(0.0);
        let html = dw_engine::api_style_set(
            &self.html_text(),
            id,
            "margin-left",
            &format!("{next:.0}px"),
        );
        self.set_html(html);
        self.toast(if steps >= 0 { "Indented" } else { "Outdented" });
    }

    // ---------------------------------------------------------- quick tag

    /// Edit › Quick Tag Editor (Ctrl+T): open the selected element's tag as
    /// text so a class, id or attribute can be retyped in one place.
    pub fn open_quick_tag_editor(&mut self) {
        let Some(id) = self.selected else {
            self.toast("Select an element first");
            return;
        };
        let Some(node) = self.dom.get(id) else { return };
        if node.kind != 0 {
            self.toast("Select an element tag to edit — text uses the inline editor");
            return;
        }
        let html = self.html_text();
        let Some(open) = html.get(node.start..node.open_end) else {
            return;
        };
        self.d = DialogBufs::default();
        self.d.quick_tag = open.to_string();
        self.d.quick_tag_node = Some(id);
        self.d.quick_tag_note = String::new();
        self.dialog = Dialog::QuickTag;
    }

    pub fn apply_quick_tag(&mut self) {
        let Some(id) = self.d.quick_tag_node else {
            self.dialog = Dialog::None;
            return;
        };
        let buffer = self.d.quick_tag.trim().to_string();
        if !buffer.starts_with('<')
            || !buffer.ends_with('>')
            || buffer.starts_with("</")
            || buffer.starts_with("<!")
        {
            self.d.quick_tag_note = "Type an opening tag, such as <h2 class=\"title\">".into();
            return;
        }
        let Some((new_name, _rest)) = split_open_tag(&buffer) else {
            self.d.quick_tag_note = "That does not look like a tag name".into();
            return;
        };
        if !new_name
            .chars()
            .next()
            .map(|c| c.is_ascii_alphabetic())
            .unwrap_or(false)
            || !new_name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == ':')
        {
            self.d.quick_tag_note = "Tag names use letters, numbers and hyphens".into();
            return;
        }
        let Some(node) = self.dom.get(id).cloned() else {
            self.dialog = Dialog::None;
            return;
        };
        if is_void_tag(&new_name) != node.void {
            self.d.quick_tag_note = if node.void {
                "A void tag such as <img> cannot hold page text — choose a container tag".into()
            } else {
                "That tag is void and cannot hold this element's text".into()
            };
            return;
        }
        let html = self.html_text();
        let Some(updated) = replace_element_tag(&html, &node, &buffer, &new_name) else {
            self.d.quick_tag_note = "That tag could not be applied".into();
            return;
        };
        self.set_html(updated);
        if id < self.dom.len() {
            self.select_node(id, false);
        }
        self.dialog = Dialog::None;
        self.toast("Tag updated");
    }

    // ---------------------------------------------------------- snippets

    /// Open the Snippet dialog, empty for a new snippet or filled from the
    /// saved one at `edit` (reference picture 122).
    pub fn open_snippet_dialog(&mut self, edit: Option<usize>) {
        self.d.snip_edit = edit;
        if let Some(index) = edit {
            if let Some(s) = self.snippets.items.get(index).cloned() {
                self.d.snip_name = s.name;
                self.d.snip_description = s.description;
                self.d.snip_trigger = s.trigger;
                self.d.snip_wrap = s.wrap;
                self.d.snip_before = s.before;
                self.d.snip_after = s.after;
            } else {
                self.d.snip_edit = None;
            }
        } else {
            self.d.snip_name = "Untitled Snippet".into();
            self.d.snip_description.clear();
            self.d.snip_trigger.clear();
            self.d.snip_wrap = true;
            self.d.snip_before.clear();
            self.d.snip_after.clear();
        }
        self.dialog = Dialog::Snippet;
    }

    /// Check the dialog and keep the snippet for every page and every run.
    pub fn save_snippet(&mut self) {
        let name = self.d.snip_name.trim().to_string();
        if name.is_empty() {
            self.toast("Give the snippet a name first");
            return;
        }
        if self.d.snip_before.trim().is_empty() && self.d.snip_after.trim().is_empty() {
            self.toast("Type the code the snippet inserts");
            return;
        }
        let snippet = snippets::Snippet {
            name,
            description: self.d.snip_description.trim().to_string(),
            trigger: self.d.snip_trigger.trim().to_string(),
            wrap: self.d.snip_wrap,
            before: self.d.snip_before.clone(),
            after: self.d.snip_after.clone(),
        };
        let editing = self.d.snip_edit;
        self.snippets.put(editing, snippet);
        self.snippets.save(&config_dir());
        self.d.snip_edit = None;
        self.dialog = Dialog::None;
        // Show the list straight away, so the new snippet is easy to find.
        self.show_dom = true;
        self.bottom_tab = 2;
        self.persist_chrome();
        self.toast(if editing.is_some() {
            "Snippet updated"
        } else {
            "Snippet saved"
        });
    }

    pub fn delete_snippet(&mut self, index: usize) {
        if self.snippets.remove(index).is_some() {
            self.snippets.save(&config_dir());
            self.d.snip_edit = None;
            self.dialog = Dialog::None;
            self.toast("Snippet removed");
        }
    }

    /// Insert a saved snippet at the code selection (or the caret). A wrap
    /// snippet surrounds the selected code; a block snippet inserts before and
    /// after it.
    pub fn insert_user_snippet(&mut self, index: usize) {
        let Some(snippet) = self.snippets.items.get(index).cloned() else {
            return;
        };
        if self.tabs.is_empty() {
            self.toast("Open a document before inserting a snippet");
            return;
        }
        let i = self.active;
        let before = self.tabs[i].text.clone();
        let selection = if snippet.wrap {
            self.code_selection_range()
        } else {
            None
        };
        let (a, b) = match selection {
            Some(range) => range,
            None => {
                let caret = self.last_caret_char.min(before.chars().count());
                (caret, caret)
            }
        };
        let next = apply_snippet(&before, &snippet.before, &snippet.after, a, b);
        let inserted = snippet.before.chars().count() + (b - a) + snippet.after.chars().count();
        self.tabs[i].text = next;
        self.push_undo(i, &before, &self.tabs[i].text.clone());
        self.tabs[i].tokens_stale = true;
        if self.tabs[i].kind == 0 {
            self.reload();
        }
        let caret = if b > a {
            a + inserted
        } else {
            a + snippet.before.chars().count()
        };
        self.place_code_caret(caret);
        self.toast(format!("Inserted “{}”", snippet.name));
    }

    /// Expand a saved trigger before `caret` (Trigger + Tab). Returns false
    /// when there is no matching trigger, so Tab still indents as usual.
    pub fn expand_snippet_trigger(&mut self, caret: usize) -> bool {
        if self.tabs.is_empty() {
            return false;
        }
        let i = self.active;
        let before = self.tabs[i].text.clone();
        let caret = caret.min(before.chars().count());
        let Some((start, word)) = trigger_word_before(&before, caret) else {
            return false;
        };
        let Some(snippet) = self.snippets.find_trigger(&word).cloned() else {
            return false;
        };
        let next = apply_snippet(&before, &snippet.before, &snippet.after, start, caret);
        let new_caret = start + snippet.before.chars().count() + snippet.after.chars().count();
        self.tabs[i].text = next;
        self.push_undo(i, &before, &self.tabs[i].text.clone());
        self.tabs[i].tokens_stale = true;
        if self.tabs[i].kind == 0 {
            self.reload();
        }
        self.place_code_caret(new_caret);
        self.toast(format!("Expanded “{}”", snippet.name));
        true
    }

    /// Put the caret at a character offset in the source view, so inserting or
    /// expanding a snippet leaves the person ready to keep typing.
    pub fn place_code_caret(&mut self, caret: usize) {
        self.last_caret_char = caret;
        if let Some(ctx) = self.ctx.clone() {
            let mut state = egui::text_edit::TextEditState::load(&ctx, egui::Id::new("dw_code_editor"))
                .unwrap_or_default();
            state.cursor.set_char_range(Some(egui::text::CCursorRange::one(
                egui::text::CCursor::new(caret),
            )));
            state.store(&ctx, egui::Id::new("dw_code_editor"));
            ctx.request_repaint();
        }
    }

    pub fn insert_snippet(&mut self, label: &str) {
        let snippet = match label {
            "Div" => "<div>\n  New block\n</div>",
            "Heading" => "<h2>New heading</h2>",
            "Paragraph" => "<p>New paragraph.</p>",
            "Image" => {
                "<img src=\"Assets/image.png\" alt=\"Describe the image\" width=\"600\" height=\"400\">"
            }
            "Link" => "<a href=\"https://example.com\">Link text</a>",
            "List" => "<ul>\n  <li>First item</li>\n  <li>Second item</li>\n</ul>",
            "Table" => {
                "<table>\n  <tr><th>Heading</th><th>Heading</th></tr>\n  <tr><td>Cell</td><td>Cell</td></tr>\n</table>"
            }
            "Comment" => "<!-- comment -->",
            "Section" => "<section>\n  <h2>Section</h2>\n  <p>Content</p>\n</section>",
            "Caption" => {
                "<figure>\n  <img src=\"Assets/image.png\" alt=\"\">\n  <figcaption>Caption</figcaption>\n</figure>"
            }
            "Figure" => {
                "<figure>\n  <img src=\"Assets/image.png\" alt=\"\">\n  <figcaption>Caption</figcaption>\n</figure>"
            }
            "Header" => "<header>\n  <h1>Site title</h1>\n</header>",
            "Navigation" => {
                "<nav>\n  <a href=\"index.html\">Home</a>\n  <a href=\"about.html\">About</a>\n</nav>"
            }
            "Main" => "<main>\n  <h2>Page title</h2>\n  <p>Page content.</p>\n</main>",
            "Aside" => "<aside>\n  <p>Side note</p>\n</aside>",
            "Article" => "<article>\n  <h2>Article title</h2>\n  <p>Article text.</p>\n</article>",
            "Footer" => "<footer>\n  <p>© 2026 My site</p>\n</footer>",
            "List Item" => "  <li>New item</li>",
            "Hyperlink" => "<a href=\"https://example.com\">Link text</a>",
            "Horizontal Rule" => "<hr>",
            "Line Break" => "<br>",
            "Span" => "<span>Text</span>",
            "Form" => {
                "<form action=\"#\" method=\"post\">\n  <label>Name <input type=\"text\" name=\"name\"></label>\n  <button type=\"submit\">Send</button>\n</form>"
            }
            "Input" => "<input type=\"text\" name=\"field\">",
            "Textarea" => "<textarea name=\"message\" rows=\"4\"></textarea>",
            "Checkbox" => "<label><input type=\"checkbox\" name=\"choice\"> Choice</label>",
            "Radio" => "<label><input type=\"radio\" name=\"choice\"> Option</label>",
            "Select" => {
                "<select name=\"choice\">\n  <option>First</option>\n  <option>Second</option>\n</select>"
            }
            "Button" => "<button type=\"button\">Button</button>",
            "Label" => "<label for=\"field\">Label</label>",
            "Fieldset" => "<fieldset>\n  <legend>Group</legend>\n</fieldset>",
            "Meta" | "Description" => "<meta name=\"description\" content=\"\">",
            "Keywords" => "<meta name=\"keywords\" content=\"\">",
            "Viewport" => {
                "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">"
            }
            "Script" => "<script>\n  // your code\n</script>",
            "Email Link" => "<a href=\"mailto:hello@example.com\">Email us</a>",
            "Container" => "<div class=\"container\">\n  <p>Content</p>\n</div>",
            "Container-Fluid" => {
                "<div class=\"container-fluid\">\n  <p>Full-width content</p>\n</div>"
            }
            "Grid Row" => {
                "<div class=\"row\">\n  <div class=\"col\">Column</div>\n  <div class=\"col\">Column</div>\n</div>"
            }
            "Carousel" => {
                r##"<div id="heroCarousel" class="carousel slide" data-bs-ride="carousel">
  <div class="carousel-inner">
    <div class="carousel-item active">
      <div style="height:320px;background:linear-gradient(135deg,#1f2937,#0f172a);"></div>
      <div class="carousel-caption"><h3>First slide</h3><p>Replace this panel with your own image.</p></div>
    </div>
    <div class="carousel-item">
      <div style="height:320px;background:linear-gradient(135deg,#14532d,#052e16);"></div>
      <div class="carousel-caption"><h3>Second slide</h3><p>A calm, dark panel for a second image.</p></div>
    </div>
  </div>
  <button class="carousel-control-prev" type="button" data-bs-target="#heroCarousel" data-bs-slide="prev"><span class="carousel-control-prev-icon"></span></button>
  <button class="carousel-control-next" type="button" data-bs-target="#heroCarousel" data-bs-slide="next"><span class="carousel-control-next-icon"></span></button>
</div>"##
            }
            "Cards" => {
                r##"<div class="row row-cols-1 row-cols-md-3 g-4">
  <div class="col">
    <div class="card h-100">
      <div style="height:140px;background:linear-gradient(135deg,#334155,#0f172a);"></div>
      <div class="card-body"><h5 class="card-title">Card one</h5><p class="card-text">A short line of sample copy for the first card.</p></div>
    </div>
  </div>
  <div class="col">
    <div class="card h-100">
      <div style="height:140px;background:linear-gradient(135deg,#14532d,#052e16);"></div>
      <div class="card-body"><h5 class="card-title">Card two</h5><p class="card-text">A short line of sample copy for the second card.</p></div>
    </div>
  </div>
  <div class="col">
    <div class="card h-100">
      <div style="height:140px;background:linear-gradient(135deg,#3f3f46,#18181b);"></div>
      <div class="card-body"><h5 class="card-title">Card three</h5><p class="card-text">A short line of sample copy for the third card.</p></div>
    </div>
  </div>
</div>"##
            }
            "Navbar" => {
                r##"<nav class="navbar navbar-expand-lg navbar-dark bg-dark">
  <div class="container-fluid">
    <a class="navbar-brand" href="#">Site name</a>
    <button class="navbar-toggler" type="button" data-bs-toggle="collapse" data-bs-target="#mainNav"><span class="navbar-toggler-icon"></span></button>
    <div class="collapse navbar-collapse" id="mainNav">
      <ul class="navbar-nav me-auto">
        <li class="nav-item"><a class="nav-link active" href="#">Home</a></li>
        <li class="nav-item"><a class="nav-link" href="#">About</a></li>
        <li class="nav-item"><a class="nav-link" href="#">Contact</a></li>
      </ul>
    </div>
  </div>
</nav>"##
            }
            "Navbar fixed to top" => {
                r##"<nav class="navbar navbar-expand-lg navbar-dark bg-dark fixed-top">
  <div class="container-fluid">
    <a class="navbar-brand" href="#">Site name</a>
    <ul class="navbar-nav me-auto"><li class="nav-item"><a class="nav-link" href="#">Home</a></li><li class="nav-item"><a class="nav-link" href="#">About</a></li></ul>
  </div>
</nav>"##
            }
            "Navbar fixed to bottom" => {
                r##"<nav class="navbar navbar-expand-lg navbar-dark bg-dark fixed-bottom">
  <div class="container-fluid">
    <a class="navbar-brand" href="#">Site name</a>
    <ul class="navbar-nav me-auto"><li class="nav-item"><a class="nav-link" href="#">Home</a></li><li class="nav-item"><a class="nav-link" href="#">About</a></li></ul>
  </div>
</nav>"##
            }
            "Inverted Navbar" => {
                r##"<nav class="navbar navbar-expand-lg navbar-light bg-light">
  <div class="container-fluid">
    <a class="navbar-brand" href="#">Site name</a>
    <ul class="navbar-nav me-auto"><li class="nav-item"><a class="nav-link" href="#">Home</a></li><li class="nav-item"><a class="nav-link" href="#">About</a></li></ul>
  </div>
</nav>"##
            }
            "Responsive Image" => {
                "<img src=\"Assets/image.png\" class=\"img-fluid\" alt=\"Describe the image\">"
            }
            "Media Object" => {
                r##"<div class="d-flex align-items-start gap-3">
  <div style="width:72px;height:72px;flex:none;background:linear-gradient(135deg,#334155,#0f172a);"></div>
  <div><h5 class="mt-0">Media heading</h5><p>Sample copy that sits beside the thumbnail.</p></div>
</div>"##
            }
            "Responsive Video Embed" => {
                r##"<div class="ratio ratio-16x9">
  <iframe src="about:blank" title="Video" allowfullscreen></iframe>
</div>"##
            }
            "Jumbotron" => {
                r##"<section class="p-5 mb-4 bg-light rounded-3">
  <div class="container-fluid py-5">
    <h1 class="display-5 fw-bold">A big opening line</h1>
    <p class="col-md-8 fs-4">Use this wide panel for a welcome message or a call to action.</p>
    <button class="btn btn-primary btn-lg" type="button">Get started</button>
  </div>
</section>"##
            }
            "Badges" => {
                "<span class=\"badge bg-primary\">New</span>\n<span class=\"badge bg-secondary\">Draft</span>\n<span class=\"badge bg-success\">Live</span>"
            }
            "Spinners" => {
                "<div class=\"spinner-border\" role=\"status\"><span class=\"visually-hidden\">Loading...</span></div>\n<div class=\"spinner-grow text-success\" role=\"status\"><span class=\"visually-hidden\">Loading...</span></div>"
            }
            "Tabs" => {
                r##"<ul class="nav nav-tabs" id="contentTabs" role="tablist">
  <li class="nav-item" role="presentation"><button class="nav-link active" id="tab-one" data-bs-toggle="tab" data-bs-target="#pane-one" type="button" role="tab">First</button></li>
  <li class="nav-item" role="presentation"><button class="nav-link" id="tab-two" data-bs-toggle="tab" data-bs-target="#pane-two" type="button" role="tab">Second</button></li>
</ul>
<div class="tab-content" id="contentTabsContent">
  <div class="tab-pane fade show active" id="pane-one" role="tabpanel"><p>Content for the first tab.</p></div>
  <div class="tab-pane fade" id="pane-two" role="tabpanel"><p>Content for the second tab.</p></div>
</div>"##
            }
            "Accordion" => {
                r##"<div class="accordion" id="pageAccordion">
  <div class="accordion-item">
    <h2 class="accordion-header"><button class="accordion-button" type="button" data-bs-toggle="collapse" data-bs-target="#itemOne">First question</button></h2>
    <div id="itemOne" class="accordion-collapse collapse show"><div class="accordion-body">Answer for the first question.</div></div>
  </div>
  <div class="accordion-item">
    <h2 class="accordion-header"><button class="accordion-button collapsed" type="button" data-bs-toggle="collapse" data-bs-target="#itemTwo">Second question</button></h2>
    <div id="itemTwo" class="accordion-collapse collapse"><div class="accordion-body">Answer for the second question.</div></div>
  </div>
</div>"##
            }
            "Pagination" => {
                r##"<nav aria-label="Page navigation"><ul class="pagination">
  <li class="page-item"><a class="page-link" href="#">Previous</a></li>
  <li class="page-item"><a class="page-link" href="#">1</a></li>
  <li class="page-item"><a class="page-link" href="#">2</a></li>
  <li class="page-item"><a class="page-link" href="#">Next</a></li>
</ul></nav>"##
            }
            "Breadcrumbs" => {
                r##"<nav aria-label="breadcrumb"><ol class="breadcrumb">
  <li class="breadcrumb-item"><a href="#">Home</a></li>
  <li class="breadcrumb-item"><a href="#">Section</a></li>
  <li class="breadcrumb-item active" aria-current="page">Page</li>
</ol></nav>"##
            }
            "Bootstrap Button" => {
                "<button class=\"btn btn-primary\" type=\"button\">Button</button>"
            }
            "Button Group" => {
                r##"<div class="btn-group" role="group">
  <button type="button" class="btn btn-outline-primary">Left</button>
  <button type="button" class="btn btn-outline-primary">Middle</button>
  <button type="button" class="btn btn-outline-primary">Right</button>
</div>"##
            }
            _ => "<div></div>",
        };
        self.insert_html(snippet);
    }

    // ---------------------------------------------------------- table builder

    pub fn open_table_dialog(&mut self) {
        self.dialog = Dialog::InsertTable;
    }

    /// Build the table described by the Insert Table dialog. Every cell is
    /// plain HTML, so the result edits and saves like hand-written markup.
    pub fn table_draft_html(&self) -> String {
        let rows = self.d.table_rows.clamp(1, 50);
        let cols = self.d.table_cols.clamp(1, 20);
        let class = slug_attr(&self.d.table_class, "data-table");
        let width = safe_css_value(&self.d.table_width, "100%");
        let border = self.d.table_border.min(20);
        let pad = self.d.table_pad.min(60);
        let spacing = self.d.table_spacing.min(40);
        let margin = match self.d.table_align {
            1 => "margin:0 auto;",
            2 => "margin:0 0 0 auto;",
            _ => "margin:0;",
        };
        let mut out = String::new();
        out.push_str("<style>\n");
        out.push_str(&format!(
            ".{class} {{ width:{width}; border-collapse:collapse; {margin} font-family:inherit; font-size:14px; }}\n"
        ));
        out.push_str(&format!(
            ".{class} th, .{class} td {{ border:{border}px solid #d4d9df; padding:{pad}px; text-align:left; vertical-align:top; }}\n"
        ));
        out.push_str(&format!(
            ".{class} thead th {{ background:#eef1f5; font-weight:600; }}\n"
        ));
        if self.d.table_striped {
            out.push_str(&format!(
                ".{class} tbody tr:nth-child(even) {{ background:#f7f8fb; }}\n"
            ));
        }
        if self.d.table_hover {
            out.push_str(&format!(
                ".{class} tbody tr:hover {{ background:#eaf2fb; }}\n"
            ));
        }
        out.push_str(&format!(".{class} caption {{ caption-side:top; text-align:left; font-weight:600; padding:0 0 8px; }}\n"));
        out.push_str("</style>\n");
        let wrap = self.d.table_responsive;
        if wrap {
            out.push_str("<div style=\"overflow-x:auto;\">\n");
        }
        out.push_str(&format!("<table class=\"{class}\""));
        if !self.d.table_summary.trim().is_empty() {
            out.push_str(&format!(
                " aria-label=\"{}\"",
                escape_attr(&self.d.table_summary)
            ));
        }
        if spacing > 1 {
            out.push_str(&format!(" cellspacing=\"{spacing}\""));
        }
        out.push_str(">\n");
        if !self.d.table_caption.trim().is_empty() {
            out.push_str(&format!(
                "  <caption>{}</caption>\n",
                escape_html(self.d.table_caption.trim())
            ));
        }
        if self.d.table_header_row {
            out.push_str("  <thead>\n    <tr>\n");
            for c in 0..cols {
                out.push_str(&format!("      <th scope=\"col\">Column {}</th>\n", c + 1));
            }
            out.push_str("    </tr>\n  </thead>\n");
        }
        out.push_str("  <tbody>\n");
        for r in 0..rows {
            out.push_str("    <tr>\n");
            if self.d.table_header_col {
                out.push_str(&format!("      <th scope=\"row\">Row {}</th>\n", r + 1));
            }
            for _ in 0..cols {
                out.push_str("      <td>Cell</td>\n");
            }
            out.push_str("    </tr>\n");
        }
        out.push_str("  </tbody>\n</table>\n");
        if wrap {
            out.push_str("</div>\n");
        }
        out
    }

    pub fn insert_table_draft(&mut self) {
        let html = self.table_draft_html();
        self.insert_html(&html);
        self.toast(format!(
            "Table inserted — {} rows × {} columns",
            self.d.table_rows, self.d.table_cols
        ));
        self.dialog = Dialog::None;
    }

    // ---------------------------------------------------------- form builder

    pub fn open_form_dialog(&mut self) {
        self.dialog = Dialog::FormBuilder;
    }

    fn form_field_html(&self, index: usize, field: &FormFieldDraft) -> String {
        let id = format!(
            "{}-{}",
            slug_attr(&self.d.form_name, "contact"),
            slug_attr(&field.name, &format!("field-{}", index + 1))
        );
        let name = slug_attr(&field.name, &format!("field-{}", index + 1));
        let label = if field.label.trim().is_empty() {
            name.replace('-', " ")
        } else {
            field.label.trim().to_string()
        };
        let required = if field.required { " required" } else { "" };
        let placeholder = if field.placeholder.trim().is_empty() {
            String::new()
        } else {
            format!(" placeholder=\"{}\"", escape_attr(field.placeholder.trim()))
        };
        let label_html = format!("    <label for=\"{id}\">{}</label>\n", escape_html(&label));
        match field.kind {
            2 => format!(
                "  <div class=\"form-field\">\n{label_html}    <textarea id=\"{id}\" name=\"{name}\" rows=\"4\"{placeholder}{required}></textarea>\n  </div>\n"
            ),
            3 => {
                let mut opts = String::new();
                let choices: Vec<&str> = field
                    .options
                    .split(',')
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty())
                    .collect();
                let choices = if choices.is_empty() {
                    vec!["First choice", "Second choice"]
                } else {
                    choices
                };
                for choice in choices {
                    opts.push_str(&format!("      <option>{}</option>\n", escape_html(choice)));
                }
                format!(
                    "  <div class=\"form-field\">\n{label_html}    <select id=\"{id}\" name=\"{name}\"{required}>\n{opts}    </select>\n  </div>\n"
                )
            }
            4 => format!(
                "  <div class=\"form-field form-check\">\n    <input id=\"{id}\" name=\"{name}\" type=\"checkbox\" value=\"yes\"{required}>\n    <label for=\"{id}\">{}</label>\n  </div>\n",
                escape_html(&label)
            ),
            5 => {
                let choices: Vec<&str> = field
                    .options
                    .split(',')
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty())
                    .collect();
                let choices = if choices.is_empty() {
                    vec!["First choice", "Second choice"]
                } else {
                    choices
                };
                let mut out = format!(
                    "  <fieldset class=\"form-field form-choice\">\n    <legend>{}</legend>\n",
                    escape_html(&label)
                );
                for (i, choice) in choices.iter().enumerate() {
                    let choice_id = format!("{id}-{i}");
                    out.push_str(&format!(
                        "    <input id=\"{choice_id}\" name=\"{name}\" type=\"radio\" value=\"{}\"{}>\n    <label for=\"{choice_id}\">{}</label>\n",
                        escape_attr(choice),
                        required,
                        escape_html(choice)
                    ));
                }
                out.push_str("  </fieldset>\n");
                out
            }
            _ => {
                let kind = match field.kind {
                    1 => "email",
                    6 => "tel",
                    7 => "number",
                    8 => "url",
                    _ => "text",
                };
                format!(
                    "  <div class=\"form-field\">\n{label_html}    <input id=\"{id}\" name=\"{name}\" type=\"{kind}\"{placeholder}{required}>\n  </div>\n"
                )
            }
        }
    }

    /// Build the accessible form described by the Form Builder dialog.
    pub fn form_draft_html(&self) -> String {
        let class = slug_attr(&self.d.form_class, "contact-form");
        let method = if self.d.form_method == 0 {
            "get"
        } else {
            "post"
        };
        let mut out = String::new();
        out.push_str("<style>\n");
        out.push_str(&format!(
            ".{class} {{ display:grid; gap:14px; max-width:560px; font-family:inherit; }}\n"
        ));
        out.push_str(&format!(
            ".{class} .form-field {{ display:grid; gap:6px; }}\n"
        ));
        out.push_str(&format!(
            ".{class} label, .{class} legend {{ font-size:13px; font-weight:600; }}\n"
        ));
        out.push_str(&format!(
            ".{class} input, .{class} textarea, .{class} select {{ width:100%; box-sizing:border-box; padding:9px 11px; border:1px solid #c8ced6; border-radius:5px; font:inherit; background:#fff; }}\n"
        ));
        out.push_str(&format!(
            ".{class} input[type=checkbox], .{class} input[type=radio] {{ width:auto; margin-right:7px; }}\n"
        ));
        out.push_str(&format!(
            ".{class} .form-check, .{class} .form-choice {{ display:flex; align-items:center; gap:4px; flex-wrap:wrap; }}\n"
        ));
        out.push_str(&format!(
            ".{class} .form-choice legend {{ width:100%; margin-bottom:4px; }}\n"
        ));
        out.push_str(&format!(
            ".{class} button {{ justify-self:start; padding:10px 22px; border:0; border-radius:5px; background:#2f6fed; color:#fff; font-weight:600; cursor:pointer; }}\n"
        ));
        out.push_str("</style>\n");
        out.push_str(&format!(
            "<form class=\"{class}\" name=\"{}\" action=\"{}\" method=\"{method}\">\n",
            slug_attr(&self.d.form_name, "contact"),
            escape_attr(&self.d.form_action)
        ));
        for (i, field) in self.d.form_fields.iter().enumerate() {
            out.push_str(&self.form_field_html(i, field));
        }
        out.push_str(&format!(
            "  <button type=\"submit\">{}</button>\n</form>\n",
            escape_html(self.d.form_submit.trim())
        ));
        out
    }

    pub fn insert_form_draft(&mut self) {
        let html = self.form_draft_html();
        self.insert_html(&html);
        self.toast(format!(
            "Form inserted — {} fields",
            self.d.form_fields.len()
        ));
        self.dialog = Dialog::None;
    }

    // ---------------------------------------------------------- page properties

    pub fn open_page_properties(&mut self) {
        let html = self.preview_html();
        self.d.page_title = extract_tag_text(&html, "title").unwrap_or_default();
        let css = self.composite_css();
        let body_props = dw_engine::api_css_props(&css, "body");
        let get = |name: &str| {
            body_props
                .iter()
                .find(|(p, _)| p.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.clone())
                .unwrap_or_default()
        };
        self.d.page_bg = non_empty_or(&get("background-color"), "#3B3C2D");
        self.d.page_color = non_empty_or(&get("color"), "#d2d2d2");
        self.d.page_font = non_empty_or(&get("font-family"), "Georgia, serif");
        self.dialog = Dialog::PageProperties;
    }

    pub fn apply_page_properties(&mut self) {
        let title = self.d.page_title.trim().to_string();
        if let Some(i) = self.preview_index() {
            let html = &self.tabs[i].text;
            if let Some(start) = html.find("<title>") {
                if let Some(end) = html[start..].find("</title>") {
                    let mut next = String::with_capacity(html.len() + 32);
                    next.push_str(&html[..start + "<title>".len()]);
                    next.push_str(&title);
                    next.push_str(&html[start + end..]);
                    self.tabs[i].text = next;
                    self.tabs[i].tokens_stale = true;
                }
            }
        }
        // Background / text colour / font go onto the body rule (website behaviour).
        if let Some(i) = self.tabs.iter().position(|t| t.kind == 1) {
            let mut css = self.tabs[i].text.clone();
            css = dw_engine::api_css_set(&css, "body", "background-color", &self.d.page_bg.trim());
            css = dw_engine::api_css_set(&css, "body", "color", &self.d.page_color.trim());
            css = dw_engine::api_css_set(&css, "body", "font-family", &self.d.page_font.trim());
            self.tabs[i].text = css;
        }
        self.reload();
        self.toast("Page properties applied");
    }

    // ---------------------------------------------------------- zoom & device

    pub fn set_zoom(&mut self, z: f32) {
        self.zoom = z.clamp(0.5, 2.0);
    }

    pub fn set_device(&mut self, device: u8) {
        self.device = device.min(2);
        self.zoom = 1.0;
        let label = match self.device {
            1 => "Tablet — 768px wide",
            2 => "Mobile — 375px wide",
            _ => "Desktop — 1600px wide",
        };
        self.toast(format!("Preview: {label}"));
    }

    /// Quick canvas widths for checking layout behaviour. The page is laid out
    /// at the chosen width and then scaled to fit the pane.
    pub fn device_viewport(&self) -> Option<f32> {
        match self.device {
            1 => Some(768.0),
            2 => Some(375.0),
            _ => Some(1600.0),
        }
    }

    // ---------------------------------------------------------- ai

    /// Ask where the website should go before starting a build. The person
    /// sees the exact folder and confirms it in the next dialog.
    pub fn open_ai_build_location(&mut self) {
        if self.ai.prompt.trim().is_empty() {
            self.ai.status = "Describe the website first.".into();
            self.ai.status_kind = 3;
            return;
        }
        if self.ai.save_dir.trim().is_empty() {
            self.ai.save_dir = self.root.display().to_string();
        }
        self.dialog = Dialog::AiBuildLocation;
    }

    /// Confirm the folder shown in the save-location dialog and start building.
    pub fn ai_build_here(&mut self) {
        let dest = self.ai.resolve_dir(&self.root);
        if dest.exists() && !dest.is_dir() {
            self.ai.status = format!(
                "{} is a file, not a folder. Choose a folder.",
                dest.display()
            );
            self.ai.status_kind = 3;
            return;
        }
        if let Err(err) = std::fs::create_dir_all(&dest) {
            self.ai.status = format!("Could not create {} ({err}).", dest.display());
            self.ai.status_kind = 3;
            return;
        }
        self.ai.save_dir = dest.display().to_string();
        self.ai.save(&config_dir());
        self.dialog = Dialog::AiAssistant;
        self.ai_build_to(dest);
    }

    /// Build immediately into the remembered folder (used by automation and
    /// by the build button once the destination is confirmed).
    pub fn ai_build(&mut self) {
        let dest = self.ai.resolve_dir(&self.root);
        if std::fs::create_dir_all(&dest).is_err() {
            self.ai.status = format!("Could not create {}.", dest.display());
            self.ai.status_kind = 3;
            return;
        }
        self.ai_build_to(dest);
    }

    fn ai_build_to(&mut self, dest: PathBuf) {
        if let Some(files) = self.ai.build(&dest) {
            self.apply_ai_files(files, &dest);
        }
    }

    pub fn apply_ai_files(&mut self, files: Vec<(String, String)>, dest: &std::path::Path) {
        let written = self.ai.apply_files(dest, &files);
        if written.is_empty() {
            self.ai.status = "The AI reply had no files to write.".into();
            self.ai.status_kind = 3;
            return;
        }
        self.ai.pending_dir = None;
        self.ai.last_saved = Some(dest.to_path_buf());
        self.ai.save_dir = dest.display().to_string();
        self.ai.save(&config_dir());
        if dest != self.root {
            // Show the folder the website really went into, not whichever
            // site happened to be open while the model was writing.
            self.open_folder(dest.to_path_buf());
        } else {
            self.scan_files();
            // Pre-create undo so one Ctrl+Z brings back a deleted original title page.
            let index = self.root.join("index.html");
            if index.exists() {
                self.open_path(index);
            }
        }
        self.screen = Screen::Editor;
        self.ai.status = format!(
            "Saved {} file(s) to {} — edit them like any page.",
            written.len(),
            dest.display()
        );
        self.ai.status_kind = 1;
        self.toast(format!(
            "AI saved {} file(s) in {}",
            written.len(),
            dest.display()
        ));
    }

    /// Earlier builds (before WebCraft asked for a folder) went into whichever
    /// site was open. Look through the recent sites for one of those pages so
    /// the person can still find a test website they made earlier.
    pub fn find_earlier_ai_site(&mut self) {
        let mut candidates: Vec<PathBuf> = vec![self.root.clone()];
        for path in &self.recents {
            if let Some(dir) = path.parent() {
                let dir = dir.to_path_buf();
                if !candidates.contains(&dir) {
                    candidates.push(dir);
                }
            }
        }
        let mut found = None;
        for dir in candidates {
            let index = dir.join("index.html");
            let Ok(text) = std::fs::read_to_string(&index) else {
                continue;
            };
            if text.contains("Made with WebCraft.") {
                found = Some(dir);
                break;
            }
        }
        match found {
            Some(dir) => {
                self.ai.save_dir = dir.display().to_string();
                self.ai.last_saved = Some(dir.clone());
                self.ai.save(&config_dir());
                self.ai.status = format!(
                    "Found an earlier AI website in {}. Open the folder to look at it, or build again there.",
                    dir.display()
                );
                self.ai.status_kind = 1;
            }
            None => {
                self.ai.status = "No earlier AI website turned up in the recent sites. The next build will remember its folder here.".into();
                self.ai.status_kind = 0;
            }
        }
    }

    /// Open a folder in the system file browser, so a saved site can always
    /// be found again.
    pub fn show_folder(&self, path: &std::path::Path) {
        #[cfg(target_os = "windows")]
        {
            let _ = std::process::Command::new("explorer").arg(path).spawn();
        }
        #[cfg(target_os = "macos")]
        {
            let _ = std::process::Command::new("open").arg(path).spawn();
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let _ = std::process::Command::new("xdg-open").arg(path).spawn();
        }
    }

    pub fn ai_restore_snapshot(&mut self) {
        let restored = self.ai.restore_snapshot();
        self.scan_files();
        let index = self.root.join("index.html");
        if index.exists() {
            self.open_path(index);
        }
        self.ai.status = format!("Restored {restored} file(s) from the pre-AI snapshot.");
        self.ai.status_kind = 1;
        self.toast("Pre-AI snapshot restored");
    }

    /// Open the current page through the configured local testing server, so
    /// PHP/ASP blocks are rendered by that server instead of shown as
    /// placeholders.
    pub fn open_testing_server(&mut self) {
        let base = self
            .prefs
            .opts
            .rtp_url
            .trim()
            .trim_end_matches('/')
            .to_string();
        if base.is_empty() {
            self.toast("Set a Preview URL in Preferences › Real-time Preview");
            return;
        }
        let Some(tab) = self.tabs.get(self.active) else {
            self.toast("Nothing to preview yet");
            return;
        };
        let rel = tab
            .path
            .strip_prefix(&self.root)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| {
                tab.path
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default()
            });
        let url = format!("{base}/{rel}");
        #[cfg(target_os = "windows")]
        {
            let _ = std::process::Command::new("cmd")
                .args(["/c", "start", "", &url])
                .spawn();
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = std::process::Command::new("xdg-open").arg(&url).spawn();
        }
        self.toast(format!("Opened {url}"));
    }

    pub fn open_browser(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else {
            self.toast("Nothing to preview yet");
            return;
        };
        let path = tab.path.clone();
        // With a local testing server configured, PHP/ASP pages are previewed
        // through that server so the browser receives rendered HTML instead of
        // the raw server blocks. Static pages still open straight from disk
        // unless the person asked for the server for everything.
        let mut target = path.display().to_string();
        let base = self
            .prefs
            .opts
            .rtp_url
            .trim()
            .trim_end_matches('/')
            .to_string();
        if self.prefs.opts.rtp_mode == 1 && !base.is_empty() {
            let rel = path
                .strip_prefix(&self.root)
                .ok()
                .map(|p| p.to_string_lossy().replace('\\', "/"));
            let server_page = site::is_server_page(&path);
            if let Some(rel) = rel.filter(|_| server_page) {
                target = format!("{base}/{rel}");
            }
        }
        #[cfg(target_os = "windows")]
        {
            let _ = std::process::Command::new("cmd")
                .args(["/c", "start", "", &target])
                .spawn();
            self.toast(if target.starts_with("http") {
                format!("Opened {target} in the default browser")
            } else {
                "Opened in the default browser".to_string()
            });
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = std::process::Command::new("xdg-open").arg(&target).spawn();
            self.toast("Opened in the default browser");
        }
    }
}

/// Very small CSS specificity tuple: (ids, classes/attrs, tags).
fn specificity_of(selector: &str) -> (u32, u32, u32) {
    fn part(s: &str) -> (u32, u32, u32) {
        let mut ids = 0;
        let mut classes = 0;
        let mut tags = 0;
        let mut token = String::new();
        let mut kind = 0u8; // 0 tag, 1 class, 2 id
        for ch in s.chars() {
            match ch {
                '#' => {
                    if !token.is_empty() {
                        bump(&mut tags, &mut classes, kind, &mut ids);
                        token.clear();
                    }
                    kind = 2;
                }
                '.' => {
                    if !token.is_empty() {
                        bump(&mut tags, &mut classes, kind, &mut ids);
                        token.clear();
                    }
                    kind = 1;
                }
                ' ' | '>' | '+' | '~' | '[' | ']' | ':' | '(' | ')' | ',' => {
                    if !token.is_empty() {
                        bump(&mut tags, &mut classes, kind, &mut ids);
                        token.clear();
                        kind = 0;
                    }
                }
                _ => token.push(ch),
            }
        }
        if !token.is_empty() {
            bump(&mut tags, &mut classes, kind, &mut ids);
        }
        (ids, classes, tags)
    }
    fn bump(tags: &mut u32, classes: &mut u32, kind: u8, ids: &mut u32) {
        match kind {
            2 => *ids += 1,
            1 => *classes += 1,
            _ => *tags += 1,
        }
    }
    selector.split(',').map(part).max().unwrap_or((0, 0, 0))
}

/// Replace the value of `prop` inside the rule `[rule_start, rule_end)`,
/// preserving an existing trailing `!important`. Returns `None` when the
/// property is not declared there.
fn replace_decl_value_in_body(
    css: &str,
    rule_start: usize,
    rule_end: usize,
    prop: &str,
    value: &str,
) -> Option<String> {
    let body = &css.get(rule_start..rule_end)?;
    let open = body.find('{')?;
    let close = body.rfind('}')?;
    let bytes = body.as_bytes();
    let mut idx = open + 1;
    while idx < close {
        let mut j = idx;
        while j < close && bytes[j] != b';' {
            j += 1;
        }
        let decl = &body[idx..j];
        if let Some(colon) = decl.find(':') {
            let name = decl[..colon].trim();
            if name.eq_ignore_ascii_case(prop) {
                let value_start = idx + colon + 1;
                let mut vs = value_start;
                while vs < j && (bytes[vs] as char).is_ascii_whitespace() {
                    vs += 1;
                }
                let mut ve = j;
                while ve > vs && (bytes[ve - 1] as char).is_ascii_whitespace() {
                    ve -= 1;
                }
                let old_value = body[vs..ve].to_ascii_lowercase();
                let important = old_value.contains("!important");
                let new_value = if important {
                    format!("{} !important", value.trim())
                } else {
                    value.trim().to_string()
                };
                let mut out = String::with_capacity(css.len() + new_value.len());
                out.push_str(&css[..rule_start + vs]);
                out.push_str(&new_value);
                out.push_str(&css[rule_start + ve..]);
                return Some(out);
            }
        }
        idx = j + 1;
    }
    None
}

/// Extract the text inside the first <tag>…</tag> pair (used for <title>).
fn extract_tag_text(html: &str, tag: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let start = lower.find(&open)?;
    let gt = lower[start..].find('>')? + start + 1;
    let end = lower[gt..].find(&close)? + gt;
    Some(html[gt..end].trim().to_string())
}

fn non_empty_or(value: &str, fallback: &str) -> String {
    if value.trim().is_empty() {
        fallback.to_string()
    } else {
        value.to_string()
    }
}

/// Startup captures and scripted launches can pass state as arguments, since a
/// started process cannot always be given environment variables:
/// `--mode=design`, `--dialog=prefs`, `--WEBCRAFT_SELECT=12`, `--no-test-site`.
/// Each becomes the matching `WEBCRAFT_*` variable before the app is built.
fn apply_cli_overrides() {
    for arg in std::env::args().skip(1) {
        let Some(raw) = arg.strip_prefix("--") else {
            continue;
        };
        let (key, value) = raw.split_once('=').unwrap_or((raw, "1"));
        let key = key.trim();
        if key.is_empty() {
            continue;
        }
        let env_key = if key.starts_with("WEBCRAFT_") {
            key.to_ascii_uppercase()
        } else {
            format!("WEBCRAFT_{}", key.replace('-', "_").to_ascii_uppercase())
        };
        if std::env::var_os(&env_key).is_none() {
            // Startup runs before any window or worker thread exists.
            unsafe { std::env::set_var(env_key, value) };
        }
    }
}

#[cfg(test)]
mod tag_edit_tests {
    use super::*;

    #[test]
    fn splits_an_opening_tag_into_name_and_rest() {
        assert_eq!(
            split_open_tag("<h2 class=\"title\">"),
            Some(("h2".to_string(), " class=\"title\">".to_string()))
        );
        assert_eq!(split_open_tag("</h2>"), None);
    }

    #[test]
    fn retags_both_tags_and_keeps_attributes_and_text() {
        let html = "<html><body><h2 class=\"t\" id=\"x\">Hello</h2></body></html>";
        let (nodes, _) = dw_engine::api_dom(html);
        let node = nodes.iter().find(|n| n.tag == "h2").unwrap();
        let out = replace_element_tag(html, node, "<h1 class=\"t\" id=\"x\">", "h1").unwrap();
        assert_eq!(
            out,
            "<html><body><h1 class=\"t\" id=\"x\">Hello</h1></body></html>"
        );
    }

    #[test]
    fn edits_attributes_without_touching_the_closing_tag() {
        let html = "<p class=\"old\">Text</p>";
        let (nodes, _) = dw_engine::api_dom(html);
        let node = nodes.iter().find(|n| n.tag == "p").unwrap();
        let out = replace_element_tag(html, node, "<p class=\"new\">", "p").unwrap();
        assert_eq!(out, "<p class=\"new\">Text</p>");
    }

    #[test]
    fn edits_a_void_element_without_adding_a_closing_tag() {
        let html = "<body><img src=\"a.png\" alt=\"\"><p>Keep</p></body>";
        let (nodes, _) = dw_engine::api_dom(html);
        let node = nodes.iter().find(|n| n.tag == "img").unwrap();
        let out = replace_element_tag(
            html,
            node,
            "<img class=\"hero\" src=\"a.png\" alt=\"\">",
            "img",
        )
        .unwrap();
        assert_eq!(
            out,
            "<body><img class=\"hero\" src=\"a.png\" alt=\"\"><p>Keep</p></body>"
        );
        assert!(!out.contains("</img>"));
    }

    #[test]
    fn knows_which_tags_are_void() {
        assert!(is_void_tag("IMG"));
        assert!(is_void_tag("br"));
        assert!(!is_void_tag("div"));
        assert!(!is_void_tag("h2"));
    }
}

#[cfg(test)]
mod document_type_tests {
    use super::*;

    #[test]
    fn every_new_document_type_gets_the_right_extension() {
        let expected = [
            (0, ".html"),
            (1, ".css"),
            (2, ".less"),
            (3, ".scss"),
            (4, ".sass"),
            (5, ".js"),
            (6, ".json"),
            (7, ".php"),
            (8, ".xml"),
            (9, ".svg"),
            (10, ".html"),
            (11, ".php"),
        ];
        for (index, extension) in expected {
            let kind = document_kind_for_type(index);
            assert_eq!(
                document_extension(kind),
                extension,
                "document type {index} should create a {extension} file"
            );
        }
    }

    #[test]
    fn each_starter_matches_its_language() {
        let json = document_starter(document_kind_for_type(6), "Data");
        assert!(serde_json::from_str::<serde_json::Value>(&json).is_ok());

        let scss = document_starter(document_kind_for_type(3), "Styles");
        assert!(scss.contains("$ink"));
        let sass = document_starter(document_kind_for_type(4), "Styles");
        assert!(sass.contains("\n  color: $ink\n"));

        assert!(document_starter(document_kind_for_type(7), "Page").contains("<?php"));
        assert!(document_starter(document_kind_for_type(8), "Page").starts_with("<?xml"));
        assert!(document_starter(document_kind_for_type(9), "Logo").contains("<svg"));
        assert!(
            document_starter(document_kind_for_type(10), "Template")
                .contains("TemplateBeginEditable")
        );
        assert!(document_starter(document_kind_for_type(11), "Template").contains("<?php"));
    }

    #[test]
    fn a_title_with_markup_is_escaped_in_html_and_php() {
        let html = document_starter(document_kind_for_type(0), "Tom & Jerry <b>");
        assert!(html.contains("Tom &amp; Jerry &lt;b&gt;"));
        let php = document_starter(document_kind_for_type(7), "Tom's page");
        assert!(php.contains("$title = 'Tom\\'s page';"));
    }

    #[test]
    fn a_snippet_wraps_the_selection_and_keeps_surrounding_code() {
        let text = "<p>Hello world</p>";
        let out = apply_snippet(text, "<strong>", "</strong>", 9, 14);
        assert_eq!(out, "<p>Hello <strong>world</strong></p>");
    }

    #[test]
    fn a_snippet_inserts_at_the_caret_and_clamps_to_the_end() {
        let text = "<p>Hi</p>";
        assert_eq!(apply_snippet(text, "<br>", "", 3, 3), "<p><br>Hi</p>");
        assert_eq!(apply_snippet(text, "<!-- end -->", "", 99, 99), "<p>Hi</p><!-- end -->");
    }

    #[test]
    fn a_snippet_handles_text_beyond_ascii() {
        let text = "café";
        let out = apply_snippet(text, "[", "]", 3, 4);
        assert_eq!(out, "caf[é]");
    }

    #[test]
    fn a_trigger_word_stops_at_punctuation() {
        assert_eq!(
            trigger_word_before("callout", 7),
            Some((0, "callout".to_string()))
        );
        assert_eq!(trigger_word_before("<p>em", 5), Some((3, "em".to_string())));
        assert_eq!(trigger_word_before("word ", 5), None);
        assert_eq!(trigger_word_before("", 0), None);
    }

    #[test]
    fn files_open_with_the_right_editor_language() {
        use std::path::Path;
        assert_eq!(kind_of(Path::new("styles.css")), 1);
        assert_eq!(kind_of(Path::new("theme.scss")), 1);
        assert_eq!(kind_of(Path::new("theme.less")), 1);
        assert_eq!(kind_of(Path::new("main.js")), 2);
        assert_eq!(kind_of(Path::new("data.json")), 2);
        assert_eq!(kind_of(Path::new("logo.svg")), 0);
        assert_eq!(kind_of(Path::new("feed.xml")), 0);
        assert_eq!(kind_of(Path::new("photo.png")), 4);
    }
}

fn main() -> eframe::Result<()> {
    apply_cli_overrides();
    let saved = load_prefs();
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size(
            saved
                .window_size
                .map(|s| [s[0].max(960.0), s[1].max(640.0)])
                .unwrap_or([1440.0, 900.0]),
        )
        .with_min_inner_size([1024.0, 660.0])
        .with_decorations(false)
        .with_icon(window_icon())
        .with_title(APP_NAME);
    if let Some(p) = saved.window_pos {
        viewport = viewport.with_position([p[0], p[1]]);
    }
    let options = eframe::NativeOptions {
        viewport,
        centered: saved.window_pos.is_none(),
        ..Default::default()
    };

    eframe::run_native(APP_NAME, options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}
