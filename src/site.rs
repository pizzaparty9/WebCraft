//! Native site loading for the File Explorer.
//!
//! Two jobs, both done with Rust only:
//!
//! 1. `scan_site` walks the project directory recursively (no browser, no
//!    bundler), building the flat list of folders and files that the Files
//!    panel draws.
//! 2. Every HTML page it finds is parsed with `html5ever`, the same
//!    standards-compliant parser a browser uses, into an arena DOM. The page
//!    title, element tree and linked CSS/JS are read straight from that DOM and
//!    attached to the matching file in the tree.
//!
//! The editor's byte-offset DOM lives in `dw_engine`; this module deliberately
//! keeps positions out of the picture. It answers "what is in this site?" and
//! "what does this page link to?", not "which characters should change?".

use std::collections::HashMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

use html5ever::interface::{ElementFlags, NextParserState, NodeOrText, QuirksMode, TreeSink};
use html5ever::tendril::{StrTendril, TendrilSink};
use html5ever::{Attribute, ExpandedName, ParseOpts, QualName, parse_document};

// ---------------------------------------------------------------------------
// A small arena DOM that html5ever can build into.
// ---------------------------------------------------------------------------

type Handle = usize;

#[derive(Debug)]
enum DomKind {
    Document,
    Doctype,
    Text(String),
    Comment(String),
    Element(ElementData),
    ProcessingInstruction(String),
}

#[derive(Debug)]
struct ElementData {
    name: QualName,
    attrs: Vec<(String, String)>,
    template_contents: Option<Handle>,
}

#[derive(Debug)]
struct DomNode {
    kind: DomKind,
    parent: Option<Handle>,
    children: Vec<Handle>,
}

/// The tree sink handed to html5ever. Nodes are indices into one vector, so the
/// tree has no reference cycles and no unsafe code.
#[derive(Debug)]
pub struct HtmlDom {
    nodes: Vec<DomNode>,
    quirks: QuirksMode,
    parse_errors: Vec<String>,
    templates: HashMap<Handle, Handle>,
}

impl HtmlDom {
    fn new() -> Self {
        Self {
            nodes: vec![DomNode {
                kind: DomKind::Document,
                parent: None,
                children: Vec::new(),
            }],
            quirks: QuirksMode::NoQuirks,
            parse_errors: Vec::new(),
            templates: HashMap::new(),
        }
    }

    fn push(&mut self, kind: DomKind) -> Handle {
        let id = self.nodes.len();
        self.nodes.push(DomNode {
            kind,
            parent: None,
            children: Vec::new(),
        });
        id
    }

    fn detach(&mut self, node: Handle) {
        if let Some(parent) = self.nodes[node].parent.take() {
            self.nodes[parent].children.retain(|child| *child != node);
        }
    }

    fn attach(&mut self, parent: Handle, child: Handle) {
        self.detach(child);
        self.nodes[child].parent = Some(parent);
        self.nodes[parent].children.push(child);
    }

    fn insert_before(&mut self, parent: Handle, sibling: Handle, child: Handle) {
        self.detach(child);
        self.nodes[child].parent = Some(parent);
        let at = self.nodes[parent]
            .children
            .iter()
            .position(|c| *c == sibling)
            .unwrap_or(self.nodes[parent].children.len());
        self.nodes[parent].children.insert(at, child);
    }

    fn append_text(&mut self, parent: Handle, text: StrTendril) {
        if let Some(last) = self.nodes[parent].children.last().copied() {
            if let DomKind::Text(existing) = &mut self.nodes[last].kind {
                existing.push_str(&text);
                return;
            }
        }
        let id = self.push(DomKind::Text(text.to_string()));
        self.attach(parent, id);
    }

    fn insert_text_before(&mut self, parent: Handle, sibling: Handle, text: StrTendril) {
        // Merge with the immediately preceding text node, as html5ever expects.
        if let Some(pos) = self.nodes[parent]
            .children
            .iter()
            .position(|c| *c == sibling)
        {
            if pos > 0 {
                let previous = self.nodes[parent].children[pos - 1];
                if let DomKind::Text(existing) = &mut self.nodes[previous].kind {
                    existing.push_str(&text);
                    return;
                }
            }
        }
        let id = self.push(DomKind::Text(text.to_string()));
        self.insert_before(parent, sibling, id);
    }

    fn element(&self, id: Handle) -> Option<&ElementData> {
        match &self.nodes.get(id)?.kind {
            DomKind::Element(el) => Some(el),
            _ => None,
        }
    }

    fn attr(&self, id: Handle, name: &str) -> Option<&str> {
        self.element(id)?
            .attrs
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    fn tag(&self, id: Handle) -> &str {
        self.element(id)
            .map(|el| el.name.local.as_ref())
            .unwrap_or("")
    }
}

impl TreeSink for HtmlDom {
    type Handle = Handle;
    type Output = Self;

    fn finish(self) -> Self {
        self
    }

    fn parse_error(&mut self, msg: std::borrow::Cow<'static, str>) {
        if self.parse_errors.len() < 32 {
            self.parse_errors.push(msg.into_owned());
        }
    }

    fn get_document(&mut self) -> Handle {
        0
    }

    fn elem_name<'a>(&'a self, target: &'a Handle) -> ExpandedName<'a> {
        match &self.nodes[*target].kind {
            DomKind::Element(el) => el.name.expanded(),
            _ => panic!("elem_name called on a non-element node"),
        }
    }

    fn create_element(
        &mut self,
        name: QualName,
        attrs: Vec<Attribute>,
        _flags: ElementFlags,
    ) -> Handle {
        let template = name.local.as_ref() == "template";
        let id = self.push(DomKind::Element(ElementData {
            name,
            attrs: attrs
                .into_iter()
                .map(|attr| (attr.name.local.as_ref().to_string(), attr.value.to_string()))
                .collect(),
            template_contents: None,
        }));
        if template {
            // A template's children live in a separate document fragment.
            let fragment = self.push(DomKind::Document);
            if let DomKind::Element(el) = &mut self.nodes[id].kind {
                el.template_contents = Some(fragment);
            }
            self.templates.insert(id, fragment);
        }
        id
    }

    fn create_comment(&mut self, text: StrTendril) -> Handle {
        self.push(DomKind::Comment(text.to_string()))
    }

    fn create_pi(&mut self, target: StrTendril, data: StrTendril) -> Handle {
        self.push(DomKind::ProcessingInstruction(format!("{target} {data}")))
    }

    fn append(&mut self, parent: &Handle, child: NodeOrText<Handle>) {
        match child {
            NodeOrText::AppendNode(node) => self.attach(*parent, node),
            NodeOrText::AppendText(text) => self.append_text(*parent, text),
        }
    }

    fn append_before_sibling(&mut self, sibling: &Handle, child: NodeOrText<Handle>) {
        let Some(parent) = self.nodes[*sibling].parent else {
            return;
        };
        match child {
            NodeOrText::AppendNode(node) => self.insert_before(parent, *sibling, node),
            NodeOrText::AppendText(text) => self.insert_text_before(parent, *sibling, text),
        }
    }

    fn append_based_on_parent_node(
        &mut self,
        element: &Handle,
        prev_element: &Handle,
        child: NodeOrText<Handle>,
    ) {
        if self.nodes[*element].parent.is_some() {
            self.append_before_sibling(element, child);
        } else {
            self.append(prev_element, child);
        }
    }

    fn append_doctype_to_document(
        &mut self,
        _name: StrTendril,
        _public_id: StrTendril,
        _system_id: StrTendril,
    ) {
        let id = self.push(DomKind::Doctype);
        self.attach(0, id);
    }

    fn mark_script_already_started(&mut self, _node: &Handle) {}

    fn pop(&mut self, _node: &Handle) {}

    fn get_template_contents(&mut self, target: &Handle) -> Handle {
        self.templates.get(target).copied().unwrap_or(*target)
    }

    fn same_node(&self, x: &Handle, y: &Handle) -> bool {
        x == y
    }

    fn set_quirks_mode(&mut self, mode: QuirksMode) {
        self.quirks = mode;
    }

    fn add_attrs_if_missing(&mut self, target: &Handle, attrs: Vec<Attribute>) {
        let Some(el) = (match &mut self.nodes[*target].kind {
            DomKind::Element(el) => Some(el),
            _ => None,
        }) else {
            return;
        };
        for attr in attrs {
            let name = attr.name.local.as_ref().to_string();
            if !el.attrs.iter().any(|(key, _)| key == &name) {
                el.attrs.push((name, attr.value.to_string()));
            }
        }
    }

    fn associate_with_form(
        &mut self,
        _target: &Handle,
        _form: &Handle,
        _nodes: (&Handle, Option<&Handle>),
    ) {
    }

    fn remove_from_parent(&mut self, target: &Handle) {
        self.detach(*target);
    }

    fn reparent_children(&mut self, node: &Handle, new_parent: &Handle) {
        let children = std::mem::take(&mut self.nodes[*node].children);
        for child in children {
            self.nodes[child].parent = Some(*new_parent);
            self.nodes[*new_parent].children.push(child);
        }
    }

    fn is_mathml_annotation_xml_integration_point(&self, _handle: &Handle) -> bool {
        false
    }

    fn complete_script(&mut self, _node: &Handle) -> NextParserState {
        NextParserState::Continue
    }
}

// ---------------------------------------------------------------------------
// Page information extracted from the html5ever DOM.
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct ElementInfo {
    pub tag: String,
    pub id: String,
    pub class: String,
    pub attrs: Vec<(String, String)>,
    pub depth: usize,
    pub text: String,
    pub child_elements: usize,
}

#[derive(Clone, Debug, Default)]
pub struct PageInfo {
    pub title: String,
    pub element_count: usize,
    pub text_length: usize,
    pub link_count: usize,
    pub image_count: usize,
    pub stylesheet_count: usize,
    pub script_count: usize,
    pub elements: Vec<ElementInfo>,
    /// Raw href/src/style references, paired with the file kind: 1 CSS, 2 JS.
    pub related: Vec<(String, u8)>,
    pub parse_errors: Vec<String>,
    pub quirks: String,
}

/// Page files the site treats as web documents. PHP and the other server-side
/// extensions count: their HTML half is what the live view shows, while the
/// server code is masked out before parsing.
pub fn is_page_path(path: &Path) -> bool {
    matches!(
        path.extension()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default()
            .as_str(),
        "html"
            | "htm"
            | "xhtml"
            | "shtml"
            | "shtm"
            | "php"
            | "php3"
            | "php4"
            | "php5"
            | "phtml"
            | "asp"
            | "aspx"
            | "jsp"
            | "cfm"
    )
}

/// Server-side page extensions. Their template blocks are masked out before the
/// HTML half is parsed, and the live view warns that a testing server is not
/// defined, because includes and echoes cannot run in the native preview.
pub fn is_server_page(path: &Path) -> bool {
    matches!(
        path.extension()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default()
            .as_str(),
        "php" | "php3" | "php4" | "php5" | "phtml" | "asp" | "aspx" | "jsp" | "cfm"
    )
}

/// Replace every server-side block with spaces, keeping the newlines and the
/// byte length. The result can be read by an HTML parser without PHP, JSP,
/// ColdFusion or SSI tags turning into fake elements, and offsets still line up
/// with the real file.
pub fn mask_server_code(src: &str) -> String {
    let bytes = src.as_bytes();
    let mut out = bytes.to_vec();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        let tail = &src[i..];
        let cf_open = tail
            .get(..3)
            .map(|s| s.eq_ignore_ascii_case("<cf"))
            .unwrap_or(false);
        let cf_close = tail
            .get(..4)
            .map(|s| s.eq_ignore_ascii_case("</cf"))
            .unwrap_or(false);
        let end = if tail.starts_with("<!---") {
            tail[5..]
                .find("--->")
                .map(|p| i + 5 + p + 4)
                .unwrap_or(bytes.len())
        } else if tail.starts_with("<?") {
            tail[2..]
                .find("?>")
                .map(|p| i + 2 + p + 2)
                .unwrap_or(bytes.len())
        } else if tail.starts_with("<%") {
            tail[2..]
                .find("%>")
                .map(|p| i + 2 + p + 2)
                .unwrap_or(bytes.len())
        } else if cf_open || cf_close {
            tail.find('>').map(|p| i + p + 1).unwrap_or(bytes.len())
        } else {
            i += 1;
            continue;
        };
        if end <= i {
            i += 1;
            continue;
        }
        for b in &mut out[i..end] {
            if *b != b'\n' && *b != b'\r' {
                *b = b' ';
            }
        }
        i = end;
    }
    String::from_utf8(out).unwrap_or_else(|_| src.to_string())
}

/// True when the text contains syntax the native preview cannot execute:
/// PHP, JSP/ASP scriptlets, ColdFusion tags/comments or server-side includes.
/// Visual edits stop at these blocks instead of deleting them.
pub fn contains_server_code(src: &str) -> bool {
    if src.contains("<?") || src.contains("<%") || src.contains("<!---") {
        return true;
    }
    let lower = src.to_ascii_lowercase();
    lower.contains("<cf") || lower.contains("<!--#")
}

/// Human-readable server context for the code editor badge: a short label and
/// a one-line hint. `None` for ordinary HTML/CSS/JS files.
pub fn server_context(path: &Path, text: &str) -> Option<(&'static str, &'static str)> {
    let ext = path
        .extension()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let label = match ext.as_str() {
        "php" | "php3" | "php4" | "php5" | "phtml" => "PHP",
        "jsp" => "JSP",
        "asp" | "aspx" => "ASP",
        "cfm" | "cfml" => "ColdFusion",
        "shtml" | "shtm" => "SSI",
        "cgi" | "pl" => "CGI",
        _ => {
            let lower = text.to_ascii_lowercase();
            if lower.contains("<cf") || lower.contains("<!---") {
                "ColdFusion"
            } else if text.contains("<%") {
                "JSP / ASP"
            } else if text.contains("<?") {
                "PHP"
            } else if lower.contains("<!--#") {
                "SSI"
            } else {
                return None;
            }
        }
    };
    Some((
        label,
        "Server blocks stay opaque and intact. Their output needs a testing server; the HTML around them previews locally.",
    ))
}

/// Which page a folder should open by default. A PHP site usually keeps its
/// home page in `index.php`, so that name wins over `index.html`; other common
/// defaults come next, then the first real page at the shallowest level.
pub fn home_page(root: &Path, files: &[SiteFile]) -> Option<PathBuf> {
    for name in [
        "index.php",
        "index.html",
        "index.htm",
        "default.php",
        "default.html",
        "home.php",
        "home.html",
    ] {
        let path = root.join(name);
        if path.is_file() {
            return Some(path);
        }
    }
    let skipped = |f: &SiteFile| {
        f.dir
            || !is_page_path(&f.path)
            || f.path.components().any(|c| {
                let name = c.as_os_str().to_string_lossy().to_lowercase();
                name == "_notes" || name == "_vti_cnf" || name == "_vti_pvt"
            })
    };
    files
        .iter()
        .filter(|f| !skipped(f) && f.path.parent() == Some(root))
        .min_by_key(|f| {
            let name = f.name.to_lowercase();
            let priority = if name.starts_with("index.") {
                0
            } else if name.starts_with("default.") || name.starts_with("home.") {
                1
            } else if name.starts_with("class.") || name.starts_with("function.") {
                3
            } else {
                2
            };
            (priority, name)
        })
        .map(|f| f.path.clone())
        .or_else(|| {
            files
                .iter()
                .filter(|f| !skipped(f))
                .min_by_key(|f| (f.depth, f.name.to_lowercase()))
                .map(|f| f.path.clone())
        })
}

/// True when `dir` holds one of the usual home pages. Used to find the project
/// folder a document belongs to when it is opened from outside the workspace.
fn has_home_page(dir: &Path) -> bool {
    [
        "index.html",
        "index.htm",
        "index.php",
        "default.html",
        "default.htm",
        "default.php",
        "home.html",
        "home.htm",
        "home.php",
    ]
    .iter()
    .any(|name| dir.join(name).is_file())
}

/// Folder names that nearly always sit *inside* a site rather than being its
/// root. A page under `site/pages/` must not turn `pages` into the workspace.
fn is_support_folder(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "pages"
            | "page"
            | "downloads"
            | "assets"
            | "images"
            | "img"
            | "css"
            | "styles"
            | "js"
            | "scripts"
            | "includes"
            | "partials"
            | "_notes"
            | "_vti_cnf"
            | "_vti_pvt"
            | "templates"
            | "template"
    )
}

/// The project folder that should become the workspace when `path` is opened
/// from the welcome screen or a recent list: the nearest parent holding a home
/// page, skipping the usual support subfolders. Documents already inside the
/// open workspace keep that workspace instead of narrowing it.
pub fn root_for_document(path: &Path, current_root: &Path) -> PathBuf {
    if !current_root.as_os_str().is_empty() && path.starts_with(current_root) {
        return current_root.to_path_buf();
    }
    let Some(parent) = path.parent() else {
        return path.to_path_buf();
    };
    let mut cur = parent;
    for _ in 0..6 {
        let name = cur
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        if !is_support_folder(&name) && has_home_page(cur) {
            return cur.to_path_buf();
        }
        let Some(up) = cur.parent() else { break };
        if up == cur {
            break;
        }
        cur = up;
    }
    parent.to_path_buf()
}

/// Parse an HTML string with html5ever and read the page summary out of it.
pub fn parse_html(src: &str) -> PageInfo {
    let dom = match parse_document(HtmlDom::new(), ParseOpts::default())
        .from_utf8()
        .read_from(&mut src.as_bytes())
    {
        Ok(dom) => dom,
        Err(err) => {
            let mut page = PageInfo::default();
            page.parse_errors.push(err.to_string());
            return page;
        }
    };
    summarise(&dom)
}

fn summarise(dom: &HtmlDom) -> PageInfo {
    let mut page = PageInfo {
        quirks: match dom.quirks {
            QuirksMode::NoQuirks => "no-quirks",
            QuirksMode::LimitedQuirks => "limited-quirks",
            QuirksMode::Quirks => "quirks",
        }
        .to_string(),
        parse_errors: dom.parse_errors.clone(),
        ..PageInfo::default()
    };

    let root = dom.nodes[0]
        .children
        .iter()
        .copied()
        .find(|id| dom.tag(*id) == "html")
        .unwrap_or(0);
    let mut title_seen = false;
    let mut collected = Vec::new();
    walk(dom, root, 0, &mut page, &mut title_seen, &mut collected);
    page.elements = collected;
    page
}

fn walk(
    dom: &HtmlDom,
    id: Handle,
    depth: usize,
    page: &mut PageInfo,
    title_seen: &mut bool,
    out: &mut Vec<ElementInfo>,
) {
    let is_element = dom.element(id).is_some();
    if is_element {
        let tag = dom.tag(id).to_string();
        page.element_count += 1;

        let id_attr = dom.attr(id, "id").unwrap_or("").to_string();
        let class_attr = dom.attr(id, "class").unwrap_or("").to_string();
        let attrs = dom
            .element(id)
            .map(|el| el.attrs.clone())
            .unwrap_or_default();
        let child_elements = dom.nodes[id]
            .children
            .iter()
            .filter(|child| dom.element(**child).is_some())
            .count();
        let text = direct_text(dom, id);
        let text: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let text = if text.chars().count() > 120 {
            format!("{}…", text.chars().take(120).collect::<String>())
        } else {
            text
        };
        out.push(ElementInfo {
            tag: tag.clone(),
            id: id_attr,
            class: class_attr,
            attrs,
            depth,
            text: text.clone(),
            child_elements,
        });

        if tag == "title" && !*title_seen {
            *title_seen = true;
            page.title = text;
        }
        if tag == "a" && dom.attr(id, "href").is_some() {
            page.link_count += 1;
        }
        if tag == "img" {
            page.image_count += 1;
            if let Some(src) = dom.attr(id, "src") {
                if src.to_ascii_lowercase().ends_with(".css") {
                    page.related.push((src.to_string(), 1));
                }
            }
        }
        if tag == "link" {
            let rel = dom.attr(id, "rel").unwrap_or("").to_ascii_lowercase();
            if rel.split_whitespace().any(|r| r == "stylesheet") {
                page.stylesheet_count += 1;
                if let Some(href) = dom.attr(id, "href") {
                    page.related.push((href.to_string(), 1));
                }
            }
        }
        if tag == "script" {
            page.script_count += 1;
            if let Some(src) = dom.attr(id, "src") {
                page.related.push((src.to_string(), 2));
            }
        }
        if tag == "style" {
            for import in css_imports(&descendant_text(dom, id)) {
                page.related.push((import, 1));
            }
        }
    }

    for child in &dom.nodes[id].children {
        let child_is_element = dom.element(*child).is_some();
        if child_is_element {
            walk(dom, *child, depth + 1, page, title_seen, out);
        } else if matches!(dom.nodes[*child].kind, DomKind::Text(_)) {
            page.text_length += text_content(dom, *child).chars().count();
        }
    }
}

fn text_content(dom: &HtmlDom, id: Handle) -> String {
    match &dom.nodes[id].kind {
        DomKind::Text(text) => text.clone(),
        _ => {
            let mut out = String::new();
            for child in &dom.nodes[id].children {
                out.push_str(&text_content(dom, *child));
            }
            out
        }
    }
}

fn descendant_text(dom: &HtmlDom, id: Handle) -> String {
    let mut out = String::new();
    for child in &dom.nodes[id].children {
        out.push_str(&text_content(dom, *child));
    }
    out
}

fn direct_text(dom: &HtmlDom, id: Handle) -> String {
    let mut out = String::new();
    for child in &dom.nodes[id].children {
        if let DomKind::Text(text) = &dom.nodes[*child].kind {
            out.push_str(text);
        }
    }
    out
}

/// Find `@import url(...)` targets inside an inline style sheet.
fn css_imports(css: &str) -> Vec<String> {
    let lower = css.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut cursor = 0;
    while let Some(found) = lower[cursor..].find("@import") {
        let start = cursor + found + "@import".len();
        cursor = start;
        let rest = &css[start.min(css.len())..];
        let Some(open) = rest.find("url(") else {
            continue;
        };
        let after = &rest[open + 4..];
        let after = after.trim_start();
        let (target, used) = if let Some(strip) = after.strip_prefix('"') {
            (
                strip.split('"').next().unwrap_or(""),
                after.len() - strip.len() + 1,
            )
        } else if let Some(strip) = after.strip_prefix('\'') {
            (
                strip.split('\'').next().unwrap_or(""),
                after.len() - strip.len() + 1,
            )
        } else {
            (after.split(')').next().unwrap_or(""), after.len())
        };
        let target = target.trim();
        if !target.is_empty() {
            out.push(target.to_string());
        }
        cursor = start + open + 4 + used.min(rest.len());
        if cursor >= css.len() {
            break;
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Directory walk and File Explorer rows.
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct SiteFile {
    pub name: String,
    pub path: PathBuf,
    pub dir: bool,
    pub depth: usize,
    pub kind: u8,
    pub size: u64,
    pub child_count: usize,
    pub elements: usize,
    pub title: String,
}

#[derive(Debug, Default)]
pub struct SiteScan {
    pub root: PathBuf,
    pub files: Vec<SiteFile>,
    pub pages: usize,
    pub total_files: usize,
    pub total_dirs: usize,
    pub total_bytes: u64,
    pub index: Option<PageInfo>,
    pub warnings: Vec<String>,
}

/// Recursively load a site directory and parse every HTML page in it.
///
/// Folders come first, then files, each alphabetically, exactly like the Files
/// panel in the reference workspace. Hidden folders and build/cache folders are
/// skipped so a project with a source folder does not explode the tree.
pub fn scan_site(root: &Path) -> SiteScan {
    let mut scan = SiteScan {
        root: root.to_path_buf(),
        ..SiteScan::default()
    };
    if root.is_dir() {
        walk_dir(root, 1, &mut scan);
        let home = home_page(root, &scan.files);
        scan.index = scan
            .files
            .iter()
            .find(|f| !f.dir && Some(&f.path) == home.as_ref())
            .and_then(|f| {
                if f.elements > 0 {
                    Some(PageInfo {
                        title: f.title.clone(),
                        element_count: f.elements,
                        ..PageInfo::default()
                    })
                } else {
                    None
                }
            });
    }
    scan
}

fn walk_dir(dir: &Path, depth: usize, scan: &mut SiteScan) {
    let Ok(read) = fs::read_dir(dir) else {
        scan.warnings
            .push(format!("Could not read {}", dir.display()));
        return;
    };
    let mut entries: Vec<(PathBuf, bool, u64)> = Vec::new();
    for entry in read.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if skip_name(&name) {
            continue;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_symlink() {
            continue;
        }
        let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
        entries.push((entry.path(), kind.is_dir(), size));
    }
    entries.sort_by(|a, b| {
        let a_dir = a.1;
        let b_dir = b.1;
        b_dir.cmp(&a_dir).then_with(|| {
            a.0.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase()
                .cmp(
                    &b.0.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_lowercase(),
                )
        })
    });

    for (path, is_dir, size) in entries {
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        if is_dir {
            let child_count = fs::read_dir(&path)
                .map(|rd| {
                    rd.flatten()
                        .filter(|e| !skip_name(&e.file_name().to_string_lossy()))
                        .count()
                })
                .unwrap_or(0);
            scan.total_dirs += 1;
            scan.files.push(SiteFile {
                name,
                path: path.clone(),
                dir: true,
                depth,
                kind: 3,
                size: 0,
                child_count,
                ..SiteFile::default()
            });
            walk_dir(&path, depth + 1, scan);
        } else {
            scan.total_files += 1;
            scan.total_bytes += size;
            let kind = kind_of(&path);
            let mut elements = 0;
            let mut title = String::new();
            if is_page_path(&path) && size <= 8 * 1024 * 1024 {
                match fs::read_to_string(&path) {
                    Ok(text) => {
                        let page = parse_html(&mask_server_code(&text));
                        elements = page.element_count;
                        title = if page.title.is_empty() {
                            name.clone()
                        } else {
                            page.title.clone()
                        };
                        scan.pages += 1;
                        if !page.parse_errors.is_empty() {
                            scan.warnings.push(format!(
                                "{}: {} parse note(s)",
                                name,
                                page.parse_errors.len()
                            ));
                        }
                    }
                    Err(err) => scan.warnings.push(format!("{}: {err}", path.display())),
                }
            }
            scan.files.push(SiteFile {
                name,
                path,
                dir: false,
                depth,
                kind,
                size,
                child_count: 0,
                elements,
                title,
            });
        }
    }
}

fn skip_name(name: &str) -> bool {
    name.starts_with('.') || name.eq_ignore_ascii_case("target")
}

pub fn kind_of(path: &Path) -> u8 {
    match path
        .extension()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default()
        .as_str()
    {
        "css" => 1,
        "js" => 2,
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "ico" | "svg" => 4,
        _ => 0,
    }
}

/// Resolve the stylesheets and scripts an HTML document points at.
///
/// `doc` is the page itself; relative references resolve beside it, and a
/// leading slash resolves against the site root. Remote, inline and missing
/// files are skipped, which is what the Related Files strip wants.
pub fn related_files(html: &str, doc: &Path, root: &Path) -> Vec<(PathBuf, u8)> {
    let page = parse_html(html);
    let mut out: Vec<(PathBuf, u8)> = Vec::new();
    for (raw, kind) in page.related {
        let Some(path) = resolve_reference(doc, root, &raw) else {
            continue;
        };
        if !path.is_file() {
            continue;
        }
        if !out.iter().any(|(existing, _)| existing == &path) {
            out.push((path, kind));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn resolve_reference(doc: &Path, root: &Path, raw: &str) -> Option<PathBuf> {
    let raw = raw.trim().trim_matches(|c| c == '"' || c == '\'');
    if raw.is_empty()
        || raw.starts_with('#')
        || raw.starts_with("//")
        || raw.starts_with("data:")
        || raw.starts_with("mailto:")
        || raw.starts_with("javascript:")
    {
        return None;
    }
    let lower = raw.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("ftp://")
    {
        return None;
    }
    let clean = raw
        .split(['?', '#'])
        .next()
        .unwrap_or(raw)
        .replace('\\', "/");
    let decoded = percent_decode(&clean);
    let base = doc.parent().unwrap_or(root);
    let mut path = if decoded.starts_with('/') {
        let mut path = root.to_path_buf();
        path.push(decoded.trim_start_matches('/'));
        path
    } else {
        base.join(decoded)
    };
    path = normalise(&path);
    Some(path)
}

fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push(hi * 16 + lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn normalise(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn php_blocks_are_masked_before_site_parsing() {
        let src = "<?php\n$title = 'Caf\u{e9}';\necho \"<h1>fake</h1>\";\n?>\n\
                   <!DOCTYPE html>\n<html><head><title>Real</title></head>\
                   <body><h1>Real heading</h1><a href=\"next.php\">Next</a></body></html>";
        let masked = mask_server_code(src);
        assert_eq!(masked.len(), src.len(), "byte offsets must survive masking");
        assert_eq!(
            masked.matches('\n').count(),
            src.matches('\n').count(),
            "line numbers must survive masking"
        );
        assert!(!masked.contains("<?php"));
        assert!(
            !masked.contains("fake"),
            "PHP output must not become markup"
        );
        let page = parse_html(&masked);
        assert_eq!(page.title, "Real");
        assert!(
            page.elements
                .iter()
                .any(|el| el.tag == "h1" && el.text == "Real heading")
        );
        assert!(page.elements.iter().any(|el| el.tag == "a"));
        // No element was invented inside the masked block.
        assert!(!page.elements.iter().any(|el| el.text.contains("fake")));
    }

    #[test]
    fn jsp_coldfusion_and_ssi_blocks_are_masked() {
        let src = "<!DOCTYPE html>\n<html><head><title>Shop</title></head><body>\n\
                   <% if (user != null) { %><p>Hello</p><% } %>\n\
                   <cfif x GT 1><cfset y = 2></cfif>\n\
                   <!--- private note --->\n\
                   <!--#include virtual=\"/nav.html\" -->\n\
                   <h1>Real</h1></body></html>";
        let masked = mask_server_code(src);
        assert_eq!(masked.len(), src.len(), "byte offsets must survive masking");
        assert_eq!(
            masked.matches('\n').count(),
            src.matches('\n').count(),
            "line numbers must survive masking"
        );
        assert!(!masked.contains("<%"));
        assert!(!masked.to_ascii_lowercase().contains("<cf"));
        assert!(!masked.contains("<!---"));
        assert!(contains_server_code(src));
        assert!(!contains_server_code("<h1>plain</h1>"));
        let page = parse_html(&masked);
        assert_eq!(page.title, "Shop");
        assert!(
            page.elements
                .iter()
                .any(|el| el.tag == "h1" && el.text == "Real")
        );
        assert!(!page.elements.iter().any(|el| el.text.contains("private")));
        assert!(is_page_path(Path::new("cart.jsp")));
        assert!(is_server_page(Path::new("shop.cfm")));
        assert_eq!(server_context(Path::new("cart.jsp"), "").unwrap().0, "JSP");
        assert_eq!(server_context(Path::new("page.html"), "<h1>x</h1>"), None);
    }

    #[test]
    fn php_pages_are_pages_and_win_the_home_page() {
        assert!(is_page_path(Path::new("index.php")));
        assert!(is_page_path(Path::new("SHOP.PHP")));
        assert!(is_server_page(Path::new("index.php")));
        assert!(is_server_page(Path::new("default.phtml")));
        assert!(!is_server_page(Path::new("index.html")));
        assert_eq!(kind_of(Path::new("index.php")), 0, "PHP opens as a page");
    }

    #[test]
    fn html5ever_reads_titles_and_links() {
        let page = parse_html(
            "<!DOCTYPE html><html><head><title>Test &amp; Site</title>\
             <link rel=\"stylesheet\" href=\"css/site.css\"></head>\
             <body><h1 id=\"hero\" class=\"big\">Hello</h1>\
             <a href=\"page.html\">Next</a><img src=\"a.png\"></body></html>",
        );
        assert_eq!(page.title, "Test & Site");
        assert!(page.element_count >= 6);
        assert_eq!(page.stylesheet_count, 1);
        assert_eq!(page.link_count, 1);
        assert_eq!(page.image_count, 1);
        assert!(page.elements.iter().any(|el| el.tag == "h1"
            && el.id == "hero"
            && el.class == "big"
            && el.text == "Hello"));
    }

    #[test]
    fn malformed_markup_still_builds_a_dom() {
        let page = parse_html("<html><body><div><p>one<p>two</body>");
        assert!(page.element_count >= 3);
        assert!(page.elements.iter().any(|el| el.tag == "p"));
    }

    #[test]
    fn inline_style_imports_count_as_related() {
        let page = parse_html(
            "<html><head><style type=\"text/css\">@import url(\"css/screen.css\");</style></head></html>",
        );
        assert!(
            page.related
                .iter()
                .any(|(path, kind)| path == "css/screen.css" && *kind == 1)
        );
    }

    fn scratch_site(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "webcraft-root-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn recent_page_outside_the_workspace_roots_at_its_site() {
        let site = scratch_site("site");
        let pages = site.join("pages");
        std::fs::create_dir_all(&pages).unwrap();
        std::fs::write(site.join("index.html"), "<html></html>").unwrap();
        let doc = pages.join("about.html");
        std::fs::write(&doc, "<html></html>").unwrap();
        let elsewhere = scratch_site("elsewhere");
        assert_eq!(root_for_document(&doc, &elsewhere), site);
        let _ = std::fs::remove_dir_all(&site);
        let _ = std::fs::remove_dir_all(&elsewhere);
    }

    #[test]
    fn downloads_folder_does_not_hide_the_site_above_it() {
        let site = scratch_site("downloads");
        let downloads = site.join("downloads");
        let notes = downloads.join("_notes");
        std::fs::create_dir_all(&notes).unwrap();
        std::fs::write(site.join("index.php"), "<?php ?>").unwrap();
        let doc = notes.join("dwsync.xml");
        std::fs::write(&doc, "<x/>").unwrap();
        let elsewhere = scratch_site("elsewhere2");
        assert_eq!(root_for_document(&doc, &elsewhere), site);
        let _ = std::fs::remove_dir_all(&site);
        let _ = std::fs::remove_dir_all(&elsewhere);
    }

    #[test]
    fn document_inside_the_open_workspace_keeps_that_workspace() {
        let site = scratch_site("keep");
        let nested = site.join("pages");
        std::fs::create_dir_all(&nested).unwrap();
        let doc = nested.join("about.html");
        std::fs::write(&doc, "<html></html>").unwrap();
        assert_eq!(root_for_document(&doc, &site), site);
        let _ = std::fs::remove_dir_all(&site);
    }
}
