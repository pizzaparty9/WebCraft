//! Core engine for the Studio authoring workspace.
//!
//! This crate owns the parts that must stay honest between the code view and
//! the visual view: an HTML parser that keeps exact source spans, a DOM model,
//! validation, syntax tokenisation, source edits, a small CSS model and find.
//! It is compiled to WebAssembly and called by the thin user interface.

use std::slice;

static mut OUT: Vec<u8> = Vec::new();

fn set_out(s: String) -> u32 {
    unsafe {
        let out = &mut *std::ptr::addr_of_mut!(OUT);
        *out = s.into_bytes();
        out.len() as u32
    }
}

#[no_mangle]
pub extern "C" fn result_ptr() -> *const u8 {
    unsafe { (*std::ptr::addr_of!(OUT)).as_ptr() }
}

#[no_mangle]
pub extern "C" fn result_len() -> usize {
    unsafe { (*std::ptr::addr_of!(OUT)).len() }
}

#[no_mangle]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    let mut v: Vec<u8> = Vec::with_capacity(len.max(1));
    let ptr = v.as_mut_ptr();
    std::mem::forget(v);
    ptr
}

#[no_mangle]
pub extern "C" fn dealloc(ptr: *mut u8, len: usize) {
    if ptr.is_null() {
        return;
    }
    unsafe {
        let _ = Vec::from_raw_parts(ptr, 0, len.max(1));
    }
}

fn text<'a>(ptr: *const u8, len: usize) -> &'a str {
    if ptr.is_null() || len == 0 {
        return "";
    }
    unsafe {
        let bytes = slice::from_raw_parts(ptr, len);
        std::str::from_utf8(bytes).unwrap_or("")
    }
}

fn jstr(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn u16pos(src: &str, byte: usize) -> usize {
    let byte = byte.min(src.len());
    match src.get(..byte) {
        Some(prefix) => prefix.encode_utf16().count(),
        None => src.encode_utf16().count(),
    }
}

fn bytepos(src: &str, units: usize) -> usize {
    let mut count = 0usize;
    for (i, c) in src.char_indices() {
        if count >= units {
            return i;
        }
        count += c.len_utf16();
    }
    src.len()
}

fn line_of(src: &str, byte: usize) -> usize {
    1 + src.as_bytes()[..byte.min(src.len())]
        .iter()
        .filter(|b| **b == b'\n')
        .count()
}

const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param",
    "source", "track", "wbr",
];

#[derive(Clone)]
struct Attr {
    name: String,
    value: String,
    name_start: usize,
    value_start: usize,
    value_end: usize,
    has_value: bool,
}

#[derive(Clone)]
struct Node {
    tag: String,
    kind: u8, // 0 element, 1 text, 2 comment, 3 doctype, 4 document
    attrs: Vec<Attr>,
    parent: usize,
    children: Vec<usize>,
    start: usize,
    open_end: usize,
    inner_end: usize,
    end: usize,
    unclosed: bool,
    void: bool,
    self_closing: bool,
    text: String,
}

impl Node {
    fn new(tag: &str, kind: u8, parent: usize, start: usize) -> Node {
        Node {
            tag: tag.to_string(),
            kind,
            attrs: Vec::new(),
            parent,
            children: Vec::new(),
            start,
            open_end: start,
            inner_end: start,
            end: start,
            unclosed: false,
            void: false,
            self_closing: false,
            text: String::new(),
        }
    }
}

fn is_name_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b':' || b == b'.'
}

fn find_ci(hay: &str, needle: &str, from: usize) -> Option<usize> {
    let h = hay.as_bytes();
    let n = needle.as_bytes();
    if n.is_empty() || from >= h.len() {
        return None;
    }
    let lower = needle.to_ascii_lowercase();
    let nb = lower.as_bytes();
    let mut i = from;
    while i + n.len() <= h.len() {
        if h[i..i + n.len()].eq_ignore_ascii_case(nb) {
            return Some(i);
        }
        i += 1;
    }
    None
}

struct Parsed {
    nodes: Vec<Node>,
    errors: Vec<(usize, String)>,
}

fn parse(src: &str) -> Parsed {
    let b = src.as_bytes();
    let len = b.len();
    let mut nodes: Vec<Node> = vec![Node::new("#document", 4, usize::MAX, 0)];
    nodes[0].inner_end = len;
    nodes[0].end = len;

    let mut errors: Vec<(usize, String)> = Vec::new();
    let mut stack: Vec<usize> = vec![0];
    let mut cur = 0usize;
    let mut i = 0usize;

    while i < len {
        if b[i] != b'<' {
            let mut j = i;
            while j < len && b[j] != b'<' {
                j += 1;
            }
            let mut n = Node::new("#text", 1, cur, i);
            n.end = j;
            n.inner_end = j;
            n.text = src[i..j].to_string();
            let id = nodes.len();
            nodes.push(n);
            nodes[cur].children.push(id);
            i = j;
            continue;
        }

        // ColdFusion comment <!--- ... --->. Checked before the HTML comment
        // below so the extra dash does not leave a stray ">" behind.
        if src[i..].starts_with("<!---") {
            let end = src[i + 5..]
                .find("--->")
                .map(|p| i + 5 + p + 4)
                .unwrap_or(len);
            let inner_end = end.saturating_sub(4).max(i + 5);
            let mut n = Node::new("#comment", 2, cur, i);
            n.end = end;
            n.inner_end = end;
            n.text = src[i + 5..inner_end].to_string();
            let id = nodes.len();
            nodes.push(n);
            nodes[cur].children.push(id);
            i = end;
            continue;
        }

        // comment
        if src[i..].starts_with("<!--") {
            let end = src[i + 4..]
                .find("-->")
                .map(|p| i + 4 + p + 3)
                .unwrap_or(len);
            let inner_end = end.saturating_sub(3).max(i + 4);
            let mut n = Node::new("#comment", 2, cur, i);
            n.end = end;
            n.inner_end = end;
            n.text = src[i + 4..inner_end].to_string();
            let id = nodes.len();
            nodes.push(n);
            nodes[cur].children.push(id);
            i = end;
            continue;
        }

        // doctype and other declarations
        if i + 1 < len && b[i + 1] == b'!' {
            let end = src[i..].find('>').map(|p| i + p + 1).unwrap_or(len);
            let mut n = Node::new("#doctype", 3, cur, i);
            n.end = end;
            n.inner_end = end;
            n.text = src[i..end].to_string();
            let id = nodes.len();
            nodes.push(n);
            nodes[cur].children.push(id);
            i = end;
            continue;
        }

        // PHP server block. It is kept as an opaque, invisible node so the
        // surrounding HTML still lays out exactly as it would on a server.
        // Byte offsets are preserved, so clicking the page selects the right
        // characters in the code view.
        if i + 1 < len && b[i + 1] == b'?' {
            let end = find_ci(src, "?>", i + 2)
                .map(|p| p + 2)
                .unwrap_or(len);
            let mut n = Node::new("#php", 2, cur, i);
            n.end = end;
            n.inner_end = end;
            n.text = src[i..end].to_string();
            let id = nodes.len();
            nodes.push(n);
            nodes[cur].children.push(id);
            i = end;
            continue;
        }

        // JSP / ASP scriptlet. Treated like a PHP block: opaque, invisible and
        // byte-for-byte preserved, so <% ... %> cannot invent fake elements.
        if src[i..].starts_with("<%") {
            let end = find_ci(src, "%>", i + 2)
                .map(|p| p + 2)
                .unwrap_or(len);
            let mut n = Node::new("#server", 2, cur, i);
            n.end = end;
            n.inner_end = end;
            n.text = src[i..end].to_string();
            let id = nodes.len();
            nodes.push(n);
            nodes[cur].children.push(id);
            i = end;
            continue;
        }

        // ColdFusion tags (<cfif>, </cfoutput>, <cfset ...>). They are server
        // instructions, not HTML, so they stay opaque while the markup between
        // them still parses and previews normally.
        let cf_open = src[i..]
            .get(..3)
            .map(|s| s.eq_ignore_ascii_case("<cf"))
            .unwrap_or(false);
        let cf_close = src[i..]
            .get(..4)
            .map(|s| s.eq_ignore_ascii_case("</cf"))
            .unwrap_or(false);
        if cf_open || cf_close {
            let end = src[i..].find('>').map(|p| i + p + 1).unwrap_or(len);
            let mut n = Node::new("#server", 2, cur, i);
            n.end = end;
            n.inner_end = end;
            n.text = src[i..end].to_string();
            let id = nodes.len();
            nodes.push(n);
            nodes[cur].children.push(id);
            i = end;
            continue;
        }

        // closing tag
        if i + 1 < len && b[i + 1] == b'/' {
            let mut j = i + 2;
            let name_start = j;
            while j < len && is_name_char(b[j]) {
                j += 1;
            }
            let name = src[name_start..j].to_ascii_lowercase();
            let end = src[j..].find('>').map(|p| j + p + 1).unwrap_or(len);
            let mut matched: Option<usize> = None;
            if name == "style" || name == "script" {
                // raw text close tags are still ordinary closes
            }
            for k in (1..stack.len()).rev() {
                if nodes[stack[k]].tag.eq_ignore_ascii_case(&name) {
                    matched = Some(k);
                    break;
                }
            }
            if let Some(k) = matched {
                // close any children left open
                while stack.len() > k + 1 {
                    let open = stack.pop().unwrap();
                    if open != cur {
                        nodes[open].unclosed = true;
                    }
                    nodes[open].inner_end = i;
                    nodes[open].end = i;
                }
                let id = *stack.last().unwrap();
                nodes[id].inner_end = i;
                nodes[id].end = end;
                stack.pop();
                cur = *stack.last().unwrap_or(&0);
            } else if name.is_empty() {
                errors.push((i, "Stray '<' in the document".to_string()));
            } else {
                errors.push((i, format!("Unexpected closing tag </{}>", name)));
            }
            i = end;
            continue;
        }

        // opening tag
        if i + 1 < len && (b[i + 1].is_ascii_alphabetic()) {
            let mut j = i + 1;
            let name_start = j;
            while j < len && is_name_char(b[j]) {
                j += 1;
            }
            let name = src[name_start..j].to_string();
            let lower = name.to_ascii_lowercase();
            let mut n = Node::new(&lower, 0, cur, i);
            let mut attrs: Vec<Attr> = Vec::new();
            let mut self_closing = false;
            loop {
                while j < len && b[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j >= len {
                    break;
                }
                if b[j] == b'>' {
                    j += 1;
                    break;
                }
                if b[j] == b'/' && j + 1 < len && b[j + 1] == b'>' {
                    self_closing = true;
                    j += 2;
                    break;
                }
                if b[j] == b'/' {
                    j += 1;
                    continue;
                }
                let an_start = j;
                while j < len && !b[j].is_ascii_whitespace() && b[j] != b'=' && b[j] != b'>' && b[j] != b'/' {
                    j += 1;
                }
                let an_end = j;
                if an_start == an_end {
                    j += 1;
                    continue;
                }
                while j < len && b[j].is_ascii_whitespace() {
                    j += 1;
                }
                let mut has_value = false;
                let mut value = String::new();
                let mut value_start = an_end;
                let mut value_end = an_end;
                if j < len && b[j] == b'=' {
                    has_value = true;
                    j += 1;
                    while j < len && b[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    if j < len && (b[j] == b'"' || b[j] == b'\'') {
                        let quote = b[j];
                        j += 1;
                        value_start = j;
                        while j < len && b[j] != quote {
                            j += 1;
                        }
                        value_end = j;
                        value = src[value_start..value_end].to_string();
                        if j < len {
                            j += 1;
                        }
                    } else {
                        value_start = j;
                        while j < len && !b[j].is_ascii_whitespace() && b[j] != b'>' {
                            j += 1;
                        }
                        value_end = j;
                        value = src[value_start..value_end].to_string();
                    }
                }
                attrs.push(Attr {
                    name: src[an_start..an_end].to_string(),
                    value,
                    name_start: an_start,
                    value_start,
                    value_end,
                    has_value,
                });
            }
            n.attrs = attrs;
            n.open_end = j;
            n.inner_end = j;
            n.end = j;
            n.void = VOID.contains(&lower.as_str());
            n.self_closing = self_closing;
            let id = nodes.len();
            nodes.push(n);
            nodes[cur].children.push(id);

            if lower == "style" || lower == "script" {
                if let Some(rel) = find_ci(src, &format!("</{}", lower), j) {
                    if rel > j {
                        let mut t = Node::new("#text", 1, id, j);
                        t.end = rel;
                        t.inner_end = rel;
                        t.text = src[j..rel].to_string();
                        let tid = nodes.len();
                        nodes.push(t);
                        nodes[id].children.push(tid);
                    }
                    i = rel;
                    stack.push(id);
                    cur = id;
                    continue;
                }
            }

            if n_void_or_self(&lower, self_closing) {
                // already closed
            } else {
                stack.push(id);
                cur = id;
            }
            i = j;
            continue;
        }

        // a lone '<'
        let mut n = Node::new("#text", 1, cur, i);
        n.end = i + 1;
        n.inner_end = i + 1;
        n.text = "<".to_string();
        let id = nodes.len();
        nodes.push(n);
        nodes[cur].children.push(id);
        i += 1;
    }

    while stack.len() > 1 {
        let id = stack.pop().unwrap();
        nodes[id].unclosed = true;
        nodes[id].inner_end = len;
        nodes[id].end = len;
    }
    nodes[0].inner_end = len;
    nodes[0].end = len;
    nodes[0].tag = "#document".to_string();
    Parsed { nodes, errors }
}

fn n_void_or_self(lower: &str, self_closing: bool) -> bool {
    self_closing || VOID.contains(&lower)
}

fn children_json(nodes: &[Node], id: usize) -> String {
    let mut s = String::from("[");
    for (i, c) in nodes[id].children.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&c.to_string());
    }
    s.push(']');
    s
}

fn attrs_json(n: &Node) -> String {
    let mut s = String::from("[");
    for (i, a) in n.attrs.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str("{\"name\":");
        s.push_str(&jstr(&a.name));
        s.push_str(",\"value\":");
        s.push_str(&jstr(&a.value));
        s.push('}');
    }
    s.push(']');
    s
}

fn dom_json(src: &str, parsed: &Parsed) -> String {
    let nodes = &parsed.nodes;
    let mut depth = vec![0usize; nodes.len()];
    for id in 0..nodes.len() {
        let p = nodes[id].parent;
        if p < nodes.len() && p != usize::MAX {
            depth[id] = depth[p] + 1;
        }
    }
    let mut s = String::from("{\"nodes\":[");
    for (id, n) in nodes.iter().enumerate() {
        if id > 0 {
            s.push(',');
        }
        s.push_str("{\"id\":");
        s.push_str(&id.to_string());
        s.push_str(",\"tag\":");
        s.push_str(&jstr(&n.tag));
        s.push_str(",\"kind\":");
        s.push_str(&n.kind.to_string());
        s.push_str(",\"depth\":");
        s.push_str(&depth[id].to_string());
        s.push_str(",\"start\":");
        s.push_str(&u16pos(src, n.start).to_string());
        s.push_str(",\"end\":");
        s.push_str(&u16pos(src, n.end).to_string());
        s.push_str(",\"openEnd\":");
        s.push_str(&u16pos(src, n.open_end).to_string());
        s.push_str(",\"innerStart\":");
        s.push_str(&u16pos(src, n.open_end).to_string());
        s.push_str(",\"innerEnd\":");
        s.push_str(&u16pos(src, n.inner_end).to_string());
        s.push_str(",\"parent\":");
        if n.parent == usize::MAX {
            s.push_str("-1");
        } else {
            s.push_str(&n.parent.to_string());
        }
        s.push_str(",\"children\":");
        s.push_str(&children_json(nodes, id));
        s.push_str(",\"attrs\":");
        s.push_str(&attrs_json(n));
        s.push_str(",\"text\":");
        s.push_str(&jstr(&n.text));
        s.push_str(",\"void\":");
        s.push_str(if n.void { "true" } else { "false" });
        s.push_str(",\"selfClosing\":");
        s.push_str(if n.self_closing { "true" } else { "false" });
        s.push_str(",\"unclosed\":");
        s.push_str(if n.unclosed { "true" } else { "false" });
        s.push('}');
    }
    s.push_str("],\"errors\":[");
    for (i, (at, msg)) in parsed.errors.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str("{\"offset\":");
        s.push_str(&u16pos(src, *at).to_string());
        s.push_str(",\"message\":");
        s.push_str(&jstr(msg));
        s.push('}');
    }
    s.push_str("]}");
    s
}

#[no_mangle]
pub extern "C" fn engine_dom(ptr: *const u8, len: usize) -> u32 {
    let src = text(ptr, len);
    let parsed = parse(src);
    set_out(dom_json(src, &parsed))
}

/// Shared lint core: returns (severity, message, byte offset, line) issues.
fn lint_issues(src: &str) -> Vec<(u8, String, usize, usize)> {
    let parsed = parse(src);
    let nodes = &parsed.nodes;
    let mut issues: Vec<(u8, String, usize)> = Vec::new();

    let mut has_doctype = false;
    let mut has_html = false;
    let mut has_lang = false;
    let mut has_title = false;
    let mut ids: Vec<(String, usize)> = Vec::new();
    let mut hrefs: Vec<(String, usize)> = Vec::new();

    for (_, n) in nodes.iter().enumerate() {
        if n.kind == 3 && n.text.to_ascii_lowercase().contains("doctype") {
            has_doctype = true;
        }
        if n.kind != 0 {
            continue;
        }
        if n.tag == "html" {
            has_html = true;
            if n.attrs.iter().any(|a| a.name.eq_ignore_ascii_case("lang") && !a.value.trim().is_empty()) {
                has_lang = true;
            }
        }
        if n.tag == "title" {
            has_title = true;
        }
        if n.tag == "img" {
            let alt = n.attrs.iter().find(|a| a.name.eq_ignore_ascii_case("alt"));
            if alt.is_none() {
                issues.push((1, "Image is missing alternate text (alt)".to_string(), n.start));
            }
            let src_attr = n.attrs.iter().find(|a| a.name.eq_ignore_ascii_case("src"));
            if src_attr.is_none() {
                issues.push((2, "Image has no source file".to_string(), n.start));
            }
        }
        if n.tag == "a" {
            if let Some(h) = n.attrs.iter().find(|a| a.name.eq_ignore_ascii_case("href")) {
                if h.value.trim().is_empty() || h.value.trim() == "#" {
                    hrefs.push((h.value.clone(), n.start));
                }
            }
        }
        if let Some(idattr) = n.attrs.iter().find(|a| a.name.eq_ignore_ascii_case("id")) {
            let v = idattr.value.trim();
            if !v.is_empty() {
                if ids.iter().any(|(x, _)| x == v) {
                    issues.push((1, format!("Duplicate id \"{}\"", v), n.start));
                } else {
                    ids.push((v.to_string(), n.start));
                }
            }
        }
        if n.unclosed {
            issues.push((1, format!("<{}> is not closed", n.tag), n.start));
        }
        if n.tag == "font" || n.tag == "center" {
            issues.push((3, format!("<{}> is deprecated; use CSS instead", n.tag), n.start));
        }
    }
    for (_, at) in hrefs.iter().take(2) {
        issues.push((3, "Link points to a placeholder (#)".to_string(), *at));
    }
    for (at, msg) in parsed.errors.iter() {
        issues.push((1, msg.clone(), *at));
    }
    if !has_doctype {
        issues.push((2, "Document is missing a doctype".to_string(), 0));
    }
    if has_html && !has_lang {
        issues.push((3, "The html element has no language".to_string(), 0));
    }
    if !has_title {
        issues.push((2, "Document has no title".to_string(), 0));
    }

    issues
        .into_iter()
        .map(|(sev, msg, at)| (sev, msg, at, line_of(src, at)))
        .collect()
}

/// Native lint API used by the desktop app (the WASM boundary uses the same core).
pub fn api_lint(src: &str) -> Vec<(u8, String, usize, usize)> {
    lint_issues(src)
}

#[no_mangle]
pub extern "C" fn engine_lint(ptr: *const u8, len: usize) -> u32 {
    let src = text(ptr, len);
    let issues = lint_issues(src);
    let mut s = String::from("{\"issues\":[");
    for (i, (sev, msg, at, line)) in issues.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str("{\"severity\":");
        s.push_str(&sev.to_string());
        s.push_str(",\"message\":");
        s.push_str(&jstr(msg));
        s.push_str(",\"offset\":");
        s.push_str(&u16pos(src, *at).to_string());
        s.push_str(",\"line\":");
        s.push_str(&line.to_string());
        s.push('}');
    }
    s.push_str(&format!("],\"count\":{}}}", issues.len()));
    set_out(s)
}

// ---------------------------------------------------------------- tokenising

struct Tok {
    s: usize,
    e: usize,
    k: &'static str,
}

fn push_tok(v: &mut Vec<Tok>, s: usize, e: usize, k: &'static str) {
    if e > s {
        v.push(Tok { s, e, k });
    }
}

fn css_tokens(src: &str, base: usize, into: &mut Vec<Tok>) {
    let b = src.as_bytes();
    let len = b.len();
    let mut i = 0usize;
    while i < len {
        if b[i].is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if i + 1 < len && b[i] == b'/' && b[i + 1] == b'*' {
            let e = src[i + 2..].find("*/").map(|p| i + 2 + p + 2).unwrap_or(len);
            push_tok(into, base + i, base + e, "comment");
            i = e;
            continue;
        }
        if b[i] == b'@' {
            let mut j = i + 1;
            while j < len && (b[j].is_ascii_alphanumeric() || b[j] == b'-') {
                j += 1;
            }
            push_tok(into, base + i, base + j, "atrule");
            i = j;
            continue;
        }
        if b[i] == b'{' {
            push_tok(into, base + i, base + i + 1, "punct");
            i += 1;
            continue;
        }
        if b[i] == b'}' {
            push_tok(into, base + i, base + i + 1, "punct");
            i += 1;
            continue;
        }
        // selector up to { or ; or }
        let start = i;
        while i < len && b[i] != b'{' && b[i] != b'}' && b[i] != b';' && b[i] != b':' {
            i += 1;
        }
        // A selector that opens with a colon (`:root`, `::before`, `:hover`
        // after a combinator) must never fall through with no progress: the
        // old code looped here forever and froze the window while painting a
        // stylesheet. Scan the pseudo-selector as one "sel" run instead.
        if i < len && b[i] == b':' && i == start {
            let mut j = i;
            while j < len && b[j] != b'{' && b[j] != b'}' && b[j] != b';' {
                j += 1;
            }
            if j == i {
                j = i + 1;
            }
            push_tok(into, base + start, base + j, "sel");
            i = j;
            continue;
        }
        if i < len && b[i] == b':' && i > start {
            // could be a declaration property or pseudo selector
            let word_start = start;
            let mut j = start;
            while j < len && (b[j].is_ascii_alphanumeric() || b[j] == b'-' || b[j] == b'_') {
                j += 1;
            }
            // look ahead for a '{' before ';' to decide selector
            let rest = &src[j..];
            let brace = rest.find('{');
            let semi = rest.find(';');
            let is_prop = match (brace, semi) {
                (Some(bp), Some(sp)) => sp < bp,
                (Some(_), None) => true,
                (None, _) => true,
            };
            if is_prop && j == i {
                push_tok(into, base + start, base + j, "prop");
                i = j;
                if i < len && b[i] == b':' {
                    push_tok(into, base + i, base + i + 1, "punct");
                    i += 1;
                }
                while i < len && (b[i] == b' ' || b[i] == b'\t' || b[i] == b'\n') {
                    i += 1;
                }
                let vs = i;
                while i < len && b[i] != b';' && b[i] != b'}' {
                    i += 1;
                }
                push_tok(into, base + vs, base + i, "value");
                if i < len && b[i] == b';' {
                    push_tok(into, base + i, base + i + 1, "punct");
                    i += 1;
                }
                continue;
            }
            push_tok(into, base + word_start, base + j, "sel");
            push_tok(into, base + j, base + j + 1, "sel");
            i = j + 1;
            continue;
        }
        if i > start {
            // selector text (may include commas); only emit when non-empty
        }
        push_tok(into, base + start, base + i, "sel");
        if i < len && b[i] == b';' {
            push_tok(into, base + i, base + i + 1, "punct");
            i += 1;
        }
        // Safety net: every tokenizer step must consume at least one byte.
        if i == start {
            push_tok(into, base + i, base + i + 1, "punct");
            i += 1;
        }
    }
}

fn js_tokens(src: &str, base: usize, into: &mut Vec<Tok>) {
    let b = src.as_bytes();
    let len = b.len();
    let mut i = 0usize;
    const KW: &[&str] = &[
        "const", "let", "var", "function", "return", "if", "else", "for", "while", "new", "class",
        "import", "export", "from", "async", "await", "try", "catch", "this", "typeof", "null",
        "true", "false", "undefined", "document", "window",
    ];
    while i < len {
        if b[i].is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if i + 1 < len && b[i] == b'/' && b[i + 1] == b'/' {
            let e = src[i..].find('\n').map(|p| i + p).unwrap_or(len);
            push_tok(into, base + i, base + e, "comment");
            i = e;
            continue;
        }
        if i + 1 < len && b[i] == b'/' && b[i + 1] == b'*' {
            let e = src[i + 2..].find("*/").map(|p| i + 2 + p + 2).unwrap_or(len);
            push_tok(into, base + i, base + e, "comment");
            i = e;
            continue;
        }
        if b[i] == b'"' || b[i] == b'\'' || b[i] == b'`' {
            let q = b[i];
            let mut j = i + 1;
            while j < len {
                if b[j] == b'\\' {
                    j += 2;
                    continue;
                }
                if b[j] == q {
                    j += 1;
                    break;
                }
                j += 1;
            }
            push_tok(into, base + i, base + j, "value");
            i = j;
            continue;
        }
        if b[i].is_ascii_digit() {
            let mut j = i;
            while j < len && (b[j].is_ascii_alphanumeric() || b[j] == b'.') {
                j += 1;
            }
            push_tok(into, base + i, base + j, "number");
            i = j;
            continue;
        }
        if b[i].is_ascii_alphabetic() || b[i] == b'_' || b[i] == b'$' {
            let mut j = i;
            while j < len && (b[j].is_ascii_alphanumeric() || b[j] == b'_' || b[j] == b'$') {
                j += 1;
            }
            let w = &src[i..j];
            let k = if KW.contains(&w) { "tag" } else { "text" };
            push_tok(into, base + i, base + j, k);
            i = j;
            continue;
        }
        push_tok(into, base + i, base + i + 1, "punct");
        i += 1;
    }
}

fn html_tokens(src: &str, into: &mut Vec<Tok>) {
    let b = src.as_bytes();
    let len = b.len();
    let mut i = 0usize;
    while i < len {
        if b[i] != b'<' {
            let mut j = i;
            while j < len && b[j] != b'<' {
                j += 1;
            }
            push_tok(into, i, j, "text");
            i = j;
            continue;
        }
        if src[i..].starts_with("<!--") {
            let e = src[i + 4..].find("-->").map(|p| i + 4 + p + 3).unwrap_or(len);
            push_tok(into, i, i + 4, "punct");
            push_tok(into, i + 4, e.saturating_sub(3), "comment");
            if e >= i + 7 {
                push_tok(into, e - 3, e, "punct");
            }
            i = e;
            continue;
        }
        if src[i..].starts_with("<!") {
            let e = src[i..].find('>').map(|p| i + p + 1).unwrap_or(len);
            push_tok(into, i, e, "doctype");
            i = e;
            continue;
        }
        if src[i..].starts_with("<?") {
            // Server-side block (PHP, and the XML declaration): colour it as
            // one unit instead of pretending it is an HTML tag.
            let e = find_ci(src, "?>", i + 2)
                .map(|p| p + 2)
                .unwrap_or(len);
            push_tok(into, i, e, if src[i..].starts_with("<?xml") { "doctype" } else { "php" });
            i = e;
            continue;
        }
        let closing = i + 1 < len && b[i + 1] == b'/';
        let nstart = if closing { i + 2 } else { i + 1 };
        let mut j = nstart;
        while j < len && is_name_char(b[j]) {
            j += 1;
        }
        push_tok(into, i, nstart.min(len), "punct");
        push_tok(into, nstart, j, "tag");
        let name = src[nstart.min(len)..j].to_ascii_lowercase();
        let mut k = j;
        loop {
            while k < len && b[k].is_ascii_whitespace() {
                k += 1;
            }
            if k >= len || b[k] == b'>' {
                break;
            }
            if b[k] == b'/' {
                push_tok(into, k, k + 1, "punct");
                k += 1;
                continue;
            }
            let an = k;
            while k < len && !b[k].is_ascii_whitespace() && b[k] != b'=' && b[k] != b'>' && b[k] != b'/' {
                k += 1;
            }
            push_tok(into, an, k, "attr");
            while k < len && b[k].is_ascii_whitespace() {
                k += 1;
            }
            if k < len && b[k] == b'=' {
                push_tok(into, k, k + 1, "punct");
                k += 1;
                while k < len && b[k].is_ascii_whitespace() {
                    k += 1;
                }
                if k < len && (b[k] == b'"' || b[k] == b'\'') {
                    let q = b[k];
                    let vs = k;
                    k += 1;
                    while k < len && b[k] != q {
                        k += 1;
                    }
                    if k < len {
                        k += 1;
                    }
                    push_tok(into, vs, k, "value");
                } else {
                    let vs = k;
                    while k < len && !b[k].is_ascii_whitespace() && b[k] != b'>' {
                        k += 1;
                    }
                    push_tok(into, vs, k, "value");
                }
            }
        }
        if k < len && b[k] == b'>' {
            push_tok(into, k, k + 1, "punct");
            k += 1;
        }
        // inline style / script bodies get their own language
        if (name == "style" || name == "script") && !closing {
            if let Some(rel) = find_ci(src, &format!("</{}", name), k) {
                if rel > k {
                    if name == "style" {
                        css_tokens(&src[k..rel], k, into);
                    } else {
                        js_tokens(&src[k..rel], k, into);
                    }
                }
                i = rel;
                continue;
            }
        }
        i = k;
    }
}

#[no_mangle]
pub extern "C" fn engine_tokens(ptr: *const u8, len: usize, kind: u32) -> u32 {
    let src = text(ptr, len);
    let mut toks: Vec<Tok> = Vec::new();
    match kind {
        1 => css_tokens(src, 0, &mut toks),
        2 => js_tokens(src, 0, &mut toks),
        _ => html_tokens(src, &mut toks),
    }
    let mut s = String::from("{\"t\":[");
    for (i, t) in toks.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&format!(
            "{{\"s\":{},\"e\":{},\"k\":\"{}\"}}",
            u16pos(src, t.s),
            u16pos(src, t.e),
            t.k
        ));
    }
    s.push_str("]}");
    set_out(s)
}

// ------------------------------------------------------------------- editing

fn find_node(parsed: &Parsed, id: usize) -> Option<&Node> {
    parsed.nodes.get(id)
}

fn escape_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            c => out.push(c),
        }
    }
    out
}

fn escape_attr(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            c => out.push(c),
        }
    }
    out
}

fn replace_range(src: &str, start: usize, end: usize, with: &str) -> String {
    let mut out = String::with_capacity(src.len() + with.len());
    out.push_str(&src[..start.min(src.len())]);
    out.push_str(with);
    out.push_str(&src[end.min(src.len())..]);
    out
}

#[no_mangle]
pub extern "C" fn engine_set_text(
    ptr: *const u8,
    len: usize,
    node_id: u32,
    tptr: *const u8,
    tlen: usize,
) -> u32 {
    let src = text(ptr, len);
    let value = text(tptr, tlen);
    let parsed = parse(src);
    if let Some(n) = find_node(&parsed, node_id as usize) {
        if n.kind == 1 {
            set_out(replace_range(src, n.start, n.end, value));
            return 0;
        }
        if n.kind == 0 && !n.void {
            set_out(replace_range(
                src,
                n.open_end,
                n.inner_end,
                &escape_text(value),
            ));
            return 0;
        }
    }
    set_out(src.to_string());
    0
}

// ---------------------------------------------------------- inline styles
//
// Design-view editing writes to the element's `style` attribute so a drag or a
// visual tweak stays local to the one element the person touched. The helpers
// below parse that attribute, change one declaration and put it back without
// disturbing the rest of the tag.

/// Split a style attribute at the top level: semicolons inside url(...),
/// rgb(...), quoted strings or parenthesised values do not split a declaration.
fn split_decls(style: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut cur = String::new();
    for ch in style.chars() {
        match quote {
            Some(q) => {
                cur.push(ch);
                if ch == q {
                    quote = None;
                }
                continue;
            }
            None => {}
        }
        match ch {
            '"' | '\'' => {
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
            ';' if depth == 0 => {
                out.push(std::mem::take(&mut cur));
            }
            _ => cur.push(ch),
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur);
    }
    out
}

fn parse_inline_style(style: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for part in split_decls(style) {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        if let Some((name, value)) = part.split_once(':') {
            let name = name.trim();
            if name.is_empty() {
                continue;
            }
            let value = value.trim();
            if let Some(existing) = out.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(name)) {
                existing.1 = value.to_string();
            } else {
                out.push((name.to_string(), value.to_string()));
            }
        }
    }
    out
}

fn serialize_inline_style(decls: &[(String, String)]) -> String {
    decls
        .iter()
        .map(|(name, value)| format!("{}: {};", name, value))
        .collect::<Vec<_>>()
        .join(" ")
}

fn style_decl<'a>(decls: &'a [(String, String)], key: &str) -> Option<&'a str> {
    decls
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(key))
        .map(|(_, value)| value.as_str())
}

fn set_style_decl(decls: &mut Vec<(String, String)>, key: &str, value: &str) {
    if let Some(existing) = decls.iter_mut().find(|(name, _)| name.eq_ignore_ascii_case(key)) {
        existing.1 = value.to_string();
    } else {
        decls.push((key.to_string(), value.to_string()));
    }
}

fn write_style(src: &str, node_id: usize, updates: &[(&str, &str)]) -> String {
    let parsed = parse(src);
    let Some(n) = find_node(&parsed, node_id) else {
        return src.to_string();
    };
    if n.kind != 0 {
        return src.to_string();
    }
    let existing = n
        .attrs
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("style"));
    let mut decls = existing
        .map(|a| parse_inline_style(&a.value))
        .unwrap_or_default();
    for (key, value) in updates {
        set_style_decl(&mut decls, key, value);
    }
    let style = serialize_inline_style(&decls);
    if let Some(attr) = existing {
        if attr.has_value {
            return replace_range(src, attr.value_start, attr.value_end, &escape_attr(&style));
        }
        return replace_range(
            src,
            attr.name_start,
            attr.name_start,
            &format!("=\"{}\"", escape_attr(&style)),
        );
    }
    let mut at = n.open_end;
    while at > n.start && src.as_bytes()[at - 1] != b'>' {
        at -= 1;
    }
    if at > n.start {
        at -= 1;
    }
    if at > n.start && src.as_bytes()[at - 1] == b'/' {
        at -= 1;
    }
    replace_range(src, at, at, &format!(" style=\"{}\"", escape_attr(&style)))
}

fn px_number(value: &str) -> f32 {
    value
        .trim()
        .trim_end_matches("px")
        .trim()
        .parse::<f32>()
        .unwrap_or(0.0)
}

fn px_text(value: f32) -> String {
    if (value - value.round()).abs() < 0.01 {
        format!("{}px", value.round() as i64)
    } else {
        format!("{:.1}px", value)
    }
}

#[no_mangle]
pub extern "C" fn engine_style_set(
    ptr: *const u8,
    len: usize,
    node_id: u32,
    pptr: *const u8,
    plen: usize,
    vptr: *const u8,
    vlen: usize,
) -> u32 {
    let src = text(ptr, len);
    let prop = text(pptr, plen);
    let value = text(vptr, vlen);
    set_out(write_style(src, node_id as usize, &[(prop, value)]));
    0
}

#[no_mangle]
pub extern "C" fn engine_set_inner(
    ptr: *const u8,
    len: usize,
    node_id: u32,
    hptr: *const u8,
    hlen: usize,
) -> u32 {
    let src = text(ptr, len);
    let html = text(hptr, hlen);
    let parsed = parse(src);
    if let Some(n) = find_node(&parsed, node_id as usize) {
        if n.kind == 0 && !n.void {
            set_out(replace_range(src, n.open_end, n.inner_end, html));
            return 0;
        }
    }
    set_out(src.to_string());
    0
}

#[no_mangle]
pub extern "C" fn engine_move(
    ptr: *const u8,
    len: usize,
    node_id: u32,
    dx: f32,
    dy: f32,
    mode: u32,
    base_left: f32,
    base_top: f32,
) -> u32 {
    let src = text(ptr, len);
    let parsed = parse(src);
    let Some(n) = find_node(&parsed, node_id as usize) else {
        set_out(src.to_string());
        return 0;
    };
    if n.kind != 0 {
        set_out(src.to_string());
        return 0;
    }
    let decls = n
        .attrs
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("style"))
        .map(|a| parse_inline_style(&a.value))
        .unwrap_or_default();
    let current_left = style_decl(&decls, "left").map(px_number).unwrap_or(base_left);
    let current_top = style_decl(&decls, "top").map(px_number).unwrap_or(base_top);
    let left = px_text(current_left + dx);
    let top = px_text(current_top + dy);
    let position = match mode {
        1 => "absolute",
        2 => "fixed",
        _ => "relative",
    };
    let out = write_style(
        src,
        node_id as usize,
        &[
            ("position", position),
            ("left", &left),
            ("top", &top),
        ],
    );
    set_out(out);
    0
}

#[no_mangle]
pub extern "C" fn engine_make_ap(
    ptr: *const u8,
    len: usize,
    node_id: u32,
    left: f32,
    top: f32,
    width: f32,
    height: f32,
) -> u32 {
    let src = text(ptr, len);
    let parsed = parse(src);
    let Some(n) = find_node(&parsed, node_id as usize) else {
        set_out(src.to_string());
        return 0;
    };
    if n.kind != 0 {
        set_out(src.to_string());
        return 0;
    }
    let existing_id = n
        .attrs
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("id"))
        .map(|a| a.value.clone())
        .unwrap_or_default();
    let mut with_id = src.to_string();
    if existing_id.trim().is_empty() {
        let mut next = 1usize;
        loop {
            let candidate = format!("apDiv{}", next);
            let used = parsed.nodes.iter().any(|node| {
                node.attrs
                    .iter()
                    .any(|a| a.name.eq_ignore_ascii_case("id") && a.value == candidate)
            });
            if !used {
                with_id = api_set_attr(src, node_id as usize, "id", &candidate);
                break;
            }
            next += 1;
        }
    }
    let out = write_style(
        &with_id,
        node_id as usize,
        &[
            ("position", "absolute"),
            ("left", &px_text(left)),
            ("top", &px_text(top)),
            ("width", &px_text(width)),
            ("height", &px_text(height)),
        ],
    );
    set_out(out);
    0
}

#[no_mangle]
pub extern "C" fn engine_set_attr(
    ptr: *const u8,
    len: usize,
    node_id: u32,
    nptr: *const u8,
    nlen: usize,
    vptr: *const u8,
    vlen: usize,
) -> u32 {
    let src = text(ptr, len);
    let name = text(nptr, nlen);
    let value = text(vptr, vlen);
    let parsed = parse(src);
    if let Some(n) = find_node(&parsed, node_id as usize) {
        if n.kind == 0 {
            if let Some(a) = n
                .attrs
                .iter()
                .find(|a| a.name.eq_ignore_ascii_case(name))
            {
                if a.has_value {
                    set_out(replace_range(src, a.value_start, a.value_end, &escape_attr(value)));
                } else {
                    set_out(replace_range(src, a.name_start, a.name_start, &format!("=\"{}\"", escape_attr(value))));
                }
                return 0;
            }
            let mut at = n.open_end;
            while at > n.start && src.as_bytes()[at - 1] != b'>' {
                at -= 1;
            }
            if at > n.start {
                at -= 1;
            }
            if at > n.start && src.as_bytes()[at - 1] == b'/' {
                at -= 1;
            }
            let insert = format!(" {}=\"{}\"", name, escape_attr(value));
            set_out(replace_range(src, at, at, &insert));
            return 0;
        }
    }
    set_out(src.to_string());
    0
}

#[no_mangle]
pub extern "C" fn engine_remove_node(ptr: *const u8, len: usize, node_id: u32) -> u32 {
    let src = text(ptr, len);
    let parsed = parse(src);
    if let Some(n) = find_node(&parsed, node_id as usize) {
        if n.kind == 0 || n.kind == 1 || n.kind == 2 {
            set_out(replace_range(src, n.start, n.end, ""));
            return 0;
        }
    }
    set_out(src.to_string());
    0
}

#[no_mangle]
pub extern "C" fn engine_insert_html(
    ptr: *const u8,
    len: usize,
    node_id: u32,
    hptr: *const u8,
    hlen: usize,
    at_end: u32,
) -> u32 {
    let src = text(ptr, len);
    let html = text(hptr, hlen);
    let parsed = parse(src);
    if let Some(n) = find_node(&parsed, node_id as usize) {
        if n.kind == 0 {
            let at = if at_end != 0 { n.inner_end } else { n.open_end };
            set_out(replace_range(src, at, at, html));
            return 0;
        }
        if n.kind == 1 || n.kind == 4 {
            set_out(replace_range(src, n.end, n.end, html));
            return 0;
        }
    }
    set_out(src.to_string());
    0
}

#[no_mangle]
pub extern "C" fn engine_duplicate(ptr: *const u8, len: usize, node_id: u32) -> u32 {
    let src = text(ptr, len);
    let parsed = parse(src);
    if let Some(n) = find_node(&parsed, node_id as usize) {
        if n.kind == 0 || n.kind == 1 {
            let copy = src[n.start..n.end].to_string();
            set_out(replace_range(src, n.end, n.end, &copy));
            return 0;
        }
    }
    set_out(src.to_string());
    0
}

#[no_mangle]
pub extern "C" fn engine_select_at(ptr: *const u8, len: usize, unit_offset: u32) -> u32 {
    let src = text(ptr, len);
    let offset = bytepos(src, unit_offset as usize);
    let parsed = parse(src);
    let mut best: Option<usize> = None;
    for (id, n) in parsed.nodes.iter().enumerate() {
        if n.kind != 0 {
            continue;
        }
        if n.start <= offset && offset <= n.end {
            if best.is_none() || n.start >= parsed.nodes[best.unwrap()].start {
                best = Some(id);
            }
        }
    }
    best.map(|v| v as u32).unwrap_or(0)
}

// ----------------------------------------------------------------------- css

#[derive(Clone)]
struct Rule {
    selector: String,
    /// The `@media` condition this rule sits inside, or empty for a top-level
    /// rule. Rules nested in a breakpoint are kept so the CSS Designer can
    /// show and edit them, but they are never applied as unconditional styles.
    media: String,
    body_end: usize,
    start: usize,
    end: usize,
    decls: Vec<(String, usize, usize, usize)>, // name, name_start, value_start, value_end
}

fn strip_leading_css_comments(selector: &str) -> String {
    let mut out = String::with_capacity(selector.len());
    let mut rest = selector;
    while let Some(p) = rest.find("/*") {
        out.push_str(&rest[..p]);
        match rest[p + 2..].find("*/") {
            Some(q) => rest = &rest[p + 2 + q + 2..],
            None => return out.trim().to_string(),
        }
    }
    out.push_str(rest);
    out.trim().to_string()
}

fn parse_css(css: &str) -> Vec<Rule> {
    let mut rules = Vec::new();
    parse_css_block(css, 0, css.len(), "", &mut rules);
    rules
}

/// Walk one brace-delimited region of a stylesheet. `@media` blocks are opened
/// recursively so their rules are returned with the breakpoint attached;
/// other at-rules (@font-face, @supports, imports…) are skipped as before.
fn parse_css_block(css: &str, from: usize, to: usize, media: &str, rules: &mut Vec<Rule>) {
    let b = css.as_bytes();
    let to = to.min(b.len());
    let mut i = from;
    while i < to {
        loop {
            while i < to && b[i].is_ascii_whitespace() {
                i += 1;
            }
            if i + 1 < to && b[i] == b'/' && b[i + 1] == b'*' {
                if let Some(p) = css[i + 2..to].find("*/") {
                    i = i + 2 + p + 2;
                    continue;
                }
            }
            break;
        }
        if i >= to {
            break;
        }
        if b[i] == b'@' {
            // At-rule: read its prelude, then either stop at the semicolon
            // (@import) or walk to the matching closing brace.
            let at_start = i;
            let mut j = i;
            while j < to && b[j] != b'{' && b[j] != b';' {
                j += 1;
            }
            if j >= to {
                break;
            }
            if b[j] == b';' {
                i = j + 1;
                continue;
            }
            let mut depth = 0i32;
            let mut k = j;
            while k < to {
                if b[k] == b'{' {
                    depth += 1;
                } else if b[k] == b'}' {
                    depth -= 1;
                    if depth <= 0 {
                        break;
                    }
                }
                k += 1;
            }
            let close = k.min(to);
            let header = css[at_start..j].trim();
            let is_media = header.len() >= 6 && header[..6].eq_ignore_ascii_case("@media");
            if is_media {
                let cond = header[6..].trim();
                let nested = if media.trim().is_empty() {
                    cond.to_string()
                } else {
                    format!("{} and {}", media.trim(), cond)
                };
                parse_css_block(css, j + 1, close, &nested, rules);
            }
            i = (close + 1).min(to);
            continue;
        }
        let start = i;
        let brace = match css[i..to].find('{') {
            Some(p) => i + p,
            None => break,
        };
        let selector = strip_leading_css_comments(css[start..brace].trim());
        let body_start = brace + 1;
        let body_end = css[body_start..to]
            .find('}')
            .map(|p| body_start + p)
            .unwrap_or(to);
        let end = (body_end + 1).min(to);
        let mut decls = Vec::new();
        let mut j = body_start;
        while j < body_end {
            while j < body_end && (b[j].is_ascii_whitespace() || b[j] == b';') {
                j += 1;
            }
            if j + 1 < body_end && b[j] == b'/' && b[j + 1] == b'*' {
                if let Some(p) = css[j + 2..body_end].find("*/") {
                    j = j + 2 + p + 2;
                    continue;
                }
                break;
            }
            let ns = j;
            while j < body_end && b[j] != b':' && b[j] != b';' {
                j += 1;
            }
            let ne = j;
            if ne <= ns {
                if j < body_end {
                    j += 1;
                    continue;
                }
                break;
            }
            if j < body_end && b[j] == b':' {
                j += 1;
                while j < body_end && b[j].is_ascii_whitespace() {
                    j += 1;
                }
                let vs = j;
                while j < body_end && b[j] != b';' {
                    j += 1;
                }
                let ve = j;
                decls.push((
                    css[ns..ne].trim().to_string(),
                    ns,
                    vs,
                    ve,
                ));
            }
            if j < body_end && b[j] == b';' {
                j += 1;
            }
        }
        rules.push(Rule {
            selector,
            media: media.to_string(),
            body_end,
            start,
            end,
            decls,
        });
        i = end;
    }
}

fn clean_value(v: &str) -> String {
    v.trim().trim_end_matches(';').trim().to_string()
}

#[no_mangle]
pub extern "C" fn engine_css_props(ptr: *const u8, len: usize, sptr: *const u8, slen: usize) -> u32 {
    let css = text(ptr, len);
    let selector = text(sptr, slen);
    let rules = parse_css(css);
    let mut props: Vec<(String, String)> = Vec::new();
    for r in rules.iter().filter(|r| r.media.is_empty()) {
        for sel in r.selector.split(',') {
            if sel.trim() == selector.trim() {
                for (name, _, vs, ve) in r.decls.iter() {
                    let val = clean_value(&css[*vs..*ve]);
                    if let Some(existing) = props.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(name)) {
                        existing.1 = val;
                    } else {
                        props.push((name.clone(), val));
                    }
                }
            }
        }
    }
    let mut s = String::from("{\"props\":[");
    for (i, (n, v)) in props.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str("{\"name\":");
        s.push_str(&jstr(n));
        s.push_str(",\"value\":");
        s.push_str(&jstr(v));
        s.push('}');
    }
    s.push_str("]}");
    set_out(s)
}

#[no_mangle]
pub extern "C" fn engine_css_rules(ptr: *const u8, len: usize) -> u32 {
    let css = text(ptr, len);
    let rules = parse_css(css);
    let mut s = String::from("{\"rules\":[");
    for (i, r) in rules.iter().filter(|r| r.media.is_empty()).enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str("{\"selector\":");
        s.push_str(&jstr(&r.selector));
        s.push_str(",\"start\":");
        s.push_str(&u16pos(css, r.start).to_string());
        s.push_str(",\"end\":");
        s.push_str(&u16pos(css, r.end).to_string());
        s.push_str(",\"props\":[");
        for (k, (n, _, vs, ve)) in r.decls.iter().enumerate() {
            if k > 0 {
                s.push(',');
            }
            s.push_str("{\"name\":");
            s.push_str(&jstr(n));
            s.push_str(",\"value\":");
            s.push_str(&jstr(&clean_value(&css[*vs..*ve])));
            s.push('}');
        }
        s.push(']');
        s.push('}');
    }
    s.push_str("]}");
    set_out(s)
}

#[no_mangle]
pub extern "C" fn engine_css_set(
    ptr: *const u8,
    len: usize,
    sptr: *const u8,
    slen: usize,
    pptr: *const u8,
    plen: usize,
    vptr: *const u8,
    vlen: usize,
) -> u32 {
    let css = text(ptr, len);
    let selector = text(sptr, slen).trim().to_string();
    let prop = text(pptr, plen);
    let value = text(vptr, vlen);
    let rules = parse_css(css);
    if let Some(r) = rules.iter().rev().find(|r| {
        r.media.is_empty() && r.selector.split(',').any(|x| x.trim() == selector)
    }) {
        if let Some((_, _, vs, ve)) = r.decls.iter().rev().find(|(n, _, _, _)| n.eq_ignore_ascii_case(prop)) {
            set_out(replace_range(css, *vs, *ve, value));
            return 0;
        }
        let indent = "\n\t";
        let insert = format!("{}{}: {};", indent, prop, value);
        set_out(replace_range(css, r.body_end, r.body_end, &insert));
        return 0;
    }
    let block = format!("\n\n{} {{\n\t{}: {};\n}}\n", selector, prop, value);
    set_out(format!("{}{}", css.trim_end(), block));
    0
}

// -------------------------------------------------------------- find & hints

#[no_mangle]
pub extern "C" fn engine_find(
    ptr: *const u8,
    len: usize,
    nptr: *const u8,
    nlen: usize,
    match_case: u32,
) -> u32 {
    let src = text(ptr, len);
    let needle = text(nptr, nlen);
    let mut hits: Vec<(usize, usize)> = Vec::new();
    if !needle.is_empty() {
        if match_case != 0 {
            let mut from = 0;
            while let Some(p) = src[from..].find(needle) {
                let at = from + p;
                hits.push((at, at + needle.len()));
                from = at + needle.len().max(1);
                if hits.len() > 500 {
                    break;
                }
            }
        } else {
            let hay = src.to_lowercase();
            let low = needle.to_lowercase();
            let mut from = 0;
            while let Some(p) = hay[from..].find(&low) {
                let at = from + p;
                hits.push((at, at + needle.len()));
                from = at + needle.len().max(1);
                if hits.len() > 500 {
                    break;
                }
            }
        }
    }
    let mut s = String::from("{\"hits\":[");
    for (i, (a, b)) in hits.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str("{\"start\":");
        s.push_str(&u16pos(src, *a).to_string());
        s.push_str(",\"end\":");
        s.push_str(&u16pos(src, *b).to_string());
        s.push_str(",\"line\":");
        s.push_str(&line_of(src, *a).to_string());
        s.push('}');
    }
    s.push_str("]}");
    set_out(s)
}

#[no_mangle]
pub extern "C" fn engine_complete(ptr: *const u8, len: usize, unit_offset: u32, kind: u32) -> u32 {
    let src = text(ptr, len);
    let offset = bytepos(src, unit_offset as usize);
    let before = &src[..offset];
    let mut items: Vec<String> = Vec::new();
    if kind == 1 {
        const PROPS: &[&str] = &[
            "align-items", "background", "background-color", "background-image", "border",
            "border-radius", "box-shadow", "box-sizing", "color", "display", "flex",
            "flex-direction", "font-family", "font-size", "font-weight", "gap", "grid-template-columns",
            "height", "justify-content", "left", "letter-spacing", "line-height", "margin",
            "margin-bottom", "margin-left", "margin-right", "margin-top", "max-width", "opacity",
            "overflow", "padding", "padding-bottom", "padding-left", "padding-right", "padding-top",
            "position", "text-align", "text-decoration", "text-transform", "top", "transform",
            "transition", "width", "z-index",
        ];
        let word = before
            .rsplit(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
            .next()
            .unwrap_or("");
        for p in PROPS {
            if word.is_empty() || p.starts_with(word) {
                items.push(p.to_string());
            }
        }
    } else if kind == 2 {
        const KW: &[&str] = &[
            "const", "let", "var", "function", "return", "if", "else", "for", "while", "querySelector",
            "addEventListener", "classList", "document", "window", "console", "true", "false",
        ];
        let word = before
            .rsplit(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .next()
            .unwrap_or("");
        for p in KW {
            if word.is_empty() || p.starts_with(word) {
                items.push(p.to_string());
            }
        }
    } else {
        const TAGS: &[&str] = &[
            "a", "article", "aside", "body", "button", "div", "footer", "form", "h1", "h2", "h3",
            "head", "header", "html", "img", "input", "li", "link", "main", "meta", "nav", "p",
            "script", "section", "span", "style", "title", "ul", "table", "tr", "td",
        ];
        const ATTRS: &[&str] = &[
            "alt", "class", "content", "data-", "height", "href", "id", "lang", "rel", "src",
            "style", "title", "type", "width",
        ];
        const SNIPPETS: &[(&str, &str)] = &[
            ("doctype", "<!DOCTYPE html>\n"),
            ("linkcss", "<link rel=\"stylesheet\" href=\"styles.css\">"),
            (
                "navlist",
                "<nav>\n\t<ul>\n\t\t<li><a href=\"#\">Item</a></li>\n\t</ul>\n</nav>",
            ),
            (
                "card",
                "<article class=\"card\">\n\t<h2>Title</h2>\n\t<p>Text</p>\n</article>",
            ),
            (
                "formgroup",
                "<div class=\"form-group\">\n\t<label for=\"field\">Label</label>\n\t<input id=\"field\" name=\"field\" type=\"text\">\n</div>",
            ),
        ];
        let in_tag = before.rfind('<').map(|p| p > before.rfind('>').unwrap_or(0)).unwrap_or(false);
        let word = before
            .rsplit(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
            .next()
            .unwrap_or("");
        if !in_tag {
            for (name, body) in SNIPPETS {
                if word.len() >= 2 && name.starts_with(word) {
                    items.push(body.to_string());
                }
            }
        }
        if in_tag && before.ends_with(' ') {
            for a in ATTRS {
                items.push(a.to_string());
            }
        } else if in_tag {
            for a in ATTRS {
                if word.is_empty() || a.starts_with(word) {
                    items.push(a.to_string());
                }
            }
        } else {
            for t in TAGS {
                if word.is_empty() || t.starts_with(word) {
                    items.push(t.to_string());
                }
            }
        }
    }
    let mut s = String::from("{\"items\":[");
    for (i, item) in items.iter().take(40).enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&jstr(item));
    }
    s.push_str("]}");
    set_out(s)
}

// ---------------------------------------------------------------- live page

#[no_mangle]
pub extern "C" fn engine_preview(ptr: *const u8, len: usize, cptr: *const u8, clen: usize) -> u32 {
    let src = text(ptr, len);
    let extra_css = text(cptr, clen);
    let parsed = parse(src);
    // Insert a data attribute after each element's tag name so the visual view
    // can map a clicked box back to the exact source node.
    let mut inserts: Vec<(usize, String)> = Vec::new();
    for (id, n) in parsed.nodes.iter().enumerate() {
        if n.kind == 0 {
            let mut at = n.start + 1;
            let b = src.as_bytes();
            while at < src.len() && is_name_char(b[at]) {
                at += 1;
            }
            inserts.push((at, format!(" data-dw-id=\"{}\"", id)));
        }
    }
    inserts.sort_by(|a, b| a.0.cmp(&b.0));
    let mut out = String::with_capacity(src.len() + inserts.len() * 18 + extra_css.len() + 64);
    let mut last = 0usize;
    for (at, ins) in inserts {
        if at >= last {
            out.push_str(&src[last..at]);
            out.push_str(&ins);
            last = at;
        }
    }
    out.push_str(&src[last..]);

    let mut doc = out;
    if !extra_css.is_empty() {
        let style = format!("<style data-studio>{}</style>", extra_css);
        if let Some(p) = doc.to_ascii_lowercase().find("</head>") {
            doc.insert_str(p, &style);
        } else {
            doc = format!("{}{}", style, doc);
        }
    }
    set_out(doc)
}

#[no_mangle]
pub extern "C" fn engine_version() -> u32 {
    set_out("studio-engine 0.1.0".to_string())
}

// ------------------------------------------------------------- native API
//
// The WebAssembly boundary above only speaks JSON over raw pointers. The
// desktop shell links this crate directly, so it gets the same parser through
// plain Rust types and byte offsets.

#[derive(Clone, Debug)]
pub struct NAttr {
    pub name: String,
    pub value: String,
}

#[derive(Clone, Debug)]
pub struct NNode {
    pub id: usize,
    pub tag: String,
    pub kind: u8,
    pub depth: usize,
    pub start: usize,
    pub end: usize,
    pub open_end: usize,
    pub inner_end: usize,
    pub parent: isize,
    pub children: Vec<usize>,
    pub attrs: Vec<NAttr>,
    pub text: String,
    pub unclosed: bool,
    pub void: bool,
    pub self_closing: bool,
}

#[derive(Clone, Debug)]
pub struct NToken {
    pub start: usize,
    pub end: usize,
    pub kind: String,
}

#[derive(Clone, Debug)]
pub struct NRule {
    pub selector: String,
    /// The `@media` condition this rule belongs to, or empty when top-level.
    pub media: String,
    pub start: usize,
    pub end: usize,
    pub decls: Vec<(String, String)>,
}

/// Parse HTML into a flat node arena whose byte offsets match the source.
pub fn api_dom(src: &str) -> (Vec<NNode>, Vec<(usize, String)>) {
    let parsed = parse(src);
    let mut depth = vec![0usize; parsed.nodes.len()];
    for id in 0..parsed.nodes.len() {
        let p = parsed.nodes[id].parent;
        if p < parsed.nodes.len() {
            depth[id] = depth[p] + 1;
        }
    }
    let nodes = parsed
        .nodes
        .iter()
        .enumerate()
        .map(|(id, n)| NNode {
            id,
            tag: n.tag.clone(),
            kind: n.kind,
            depth: depth[id],
            start: n.start,
            end: n.end,
            open_end: n.open_end,
            inner_end: n.inner_end,
            parent: if n.parent == usize::MAX {
                -1
            } else {
                n.parent as isize
            },
            children: n.children.clone(),
            attrs: n
                .attrs
                .iter()
                .map(|a| NAttr {
                    name: a.name.clone(),
                    value: a.value.clone(),
                })
                .collect(),
            text: n.text.clone(),
            unclosed: n.unclosed,
            void: n.void,
            self_closing: n.self_closing,
        })
        .collect();
    (nodes, parsed.errors)
}

pub fn api_tokens(src: &str, kind: u32) -> Vec<NToken> {
    let mut toks: Vec<Tok> = Vec::new();
    match kind {
        1 => css_tokens(src, 0, &mut toks),
        2 => js_tokens(src, 0, &mut toks),
        _ => html_tokens(src, &mut toks),
    }
    toks.iter()
        .map(|t| NToken {
            start: t.s,
            end: t.e,
            kind: t.k.to_string(),
        })
        .collect()
}

pub fn api_preview(src: &str, extra_css: &str) -> String {
    let parsed = parse(src);
    let mut inserts: Vec<(usize, String)> = Vec::new();
    for (id, n) in parsed.nodes.iter().enumerate() {
        if n.kind == 0 {
            let mut at = n.start + 1;
            let b = src.as_bytes();
            while at < src.len() && is_name_char(b[at]) {
                at += 1;
            }
            inserts.push((at, format!(" data-dw-id=\"{}\"", id)));
        }
    }
    inserts.sort_by(|a, b| a.0.cmp(&b.0));
    let mut out = String::with_capacity(src.len() + inserts.len() * 18 + 64);
    let mut last = 0usize;
    for (at, ins) in inserts {
        if at >= last {
            out.push_str(&src[last..at]);
            out.push_str(&ins);
            last = at;
        }
    }
    out.push_str(&src[last..]);
    if !extra_css.is_empty() {
        let style = format!("<style data-studio>{}</style>", extra_css);
        if let Some(p) = out.to_ascii_lowercase().find("</head>") {
            out.insert_str(p, &style);
        } else {
            out = format!("{}{}", style, out);
        }
    }
    out
}

pub fn api_set_text(src: &str, node_id: usize, value: &str) -> String {
    let parsed = parse(src);
    if let Some(n) = parsed.nodes.get(node_id) {
        if n.kind == 1 {
            return replace_range(src, n.start, n.end, value);
        }
        if n.kind == 0 && !n.void {
            return replace_range(src, n.open_end, n.inner_end, &escape_text(value));
        }
    }
    src.to_string()
}

pub fn api_set_attr(src: &str, node_id: usize, name: &str, value: &str) -> String {
    let parsed = parse(src);
    if let Some(n) = parsed.nodes.get(node_id) {
        if n.kind == 0 {
            if let Some(a) = n.attrs.iter().find(|a| a.name.eq_ignore_ascii_case(name)) {
                if a.has_value {
                    return replace_range(src, a.value_start, a.value_end, &escape_attr(value));
                }
                return replace_range(
                    src,
                    a.name_start,
                    a.name_start,
                    &format!("=\"{}\"", escape_attr(value)),
                );
            }
            let mut at = n.open_end;
            while at > n.start && src.as_bytes()[at - 1] != b'>' {
                at -= 1;
            }
            if at > n.start {
                at -= 1;
            }
            if at > n.start && src.as_bytes()[at - 1] == b'/' {
                at -= 1;
            }
            return replace_range(src, at, at, &format!(" {}=\"{}\"", name, escape_attr(value)));
        }
    }
    src.to_string()
}

pub fn api_set_inner(src: &str, node_id: usize, html: &str) -> String {
    let parsed = parse(src);
    if let Some(n) = parsed.nodes.get(node_id) {
        if n.kind == 0 && !n.void {
            return replace_range(src, n.open_end, n.inner_end, html);
        }
    }
    src.to_string()
}

pub fn api_style_set(src: &str, node_id: usize, prop: &str, value: &str) -> String {
    write_style(src, node_id, &[(prop, value)])
}

/// Move an element by a page-space delta. `mode` is 0 for relative flow,
/// 1 for absolute and 2 for fixed positioning.
pub fn api_move(
    src: &str,
    node_id: usize,
    dx: f32,
    dy: f32,
    mode: u32,
    base_left: f32,
    base_top: f32,
) -> String {
    let parsed = parse(src);
    let Some(n) = parsed.nodes.get(node_id) else {
        return src.to_string();
    };
    if n.kind != 0 {
        return src.to_string();
    }
    let decls = n
        .attrs
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("style"))
        .map(|a| parse_inline_style(&a.value))
        .unwrap_or_default();
    let current_left = style_decl(&decls, "left").map(px_number).unwrap_or(base_left);
    let current_top = style_decl(&decls, "top").map(px_number).unwrap_or(base_top);
    let left = px_text(current_left + dx);
    let top = px_text(current_top + dy);
    let position = match mode {
        1 => "absolute",
        2 => "fixed",
        _ => "relative",
    };
    write_style(
        src,
        node_id,
        &[
            ("position", position),
            ("left", &left),
            ("top", &top),
        ],
    )
}

pub fn api_make_ap(
    src: &str,
    node_id: usize,
    left: f32,
    top: f32,
    width: f32,
    height: f32,
) -> String {
    let parsed = parse(src);
    let Some(n) = parsed.nodes.get(node_id) else {
        return src.to_string();
    };
    if n.kind != 0 {
        return src.to_string();
    }
    let existing_id = n
        .attrs
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("id"))
        .map(|a| a.value.clone())
        .unwrap_or_default();
    let mut with_id = src.to_string();
    if existing_id.trim().is_empty() {
        let mut next = 1usize;
        loop {
            let candidate = format!("apDiv{}", next);
            let used = parsed.nodes.iter().any(|node| {
                node.attrs
                    .iter()
                    .any(|a| a.name.eq_ignore_ascii_case("id") && a.value == candidate)
            });
            if !used {
                with_id = api_set_attr(src, node_id, "id", &candidate);
                break;
            }
            next += 1;
        }
    }
    write_style(
        &with_id,
        node_id,
        &[
            ("position", "absolute"),
            ("left", &px_text(left)),
            ("top", &px_text(top)),
            ("width", &px_text(width)),
            ("height", &px_text(height)),
        ],
    )
}

pub fn api_inline_style(node: &NNode) -> Vec<(String, String)> {
    node.attrs
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("style"))
        .map(|a| parse_inline_style(&a.value))
        .unwrap_or_default()
}

pub fn api_remove_node(src: &str, node_id: usize) -> String {
    let parsed = parse(src);
    if let Some(n) = parsed.nodes.get(node_id) {
        if n.kind == 0 || n.kind == 1 || n.kind == 2 {
            return replace_range(src, n.start, n.end, "");
        }
    }
    src.to_string()
}

pub fn api_insert_html(src: &str, node_id: usize, html: &str, at_end: bool) -> String {
    let parsed = parse(src);
    if let Some(n) = parsed.nodes.get(node_id) {
        if n.kind == 0 {
            let at = if at_end { n.inner_end } else { n.open_end };
            return replace_range(src, at, at, html);
        }
        if n.kind == 1 || n.kind == 4 {
            return replace_range(src, n.end, n.end, html);
        }
    }
    src.to_string()
}

pub fn api_duplicate(src: &str, node_id: usize) -> String {
    let parsed = parse(src);
    if let Some(n) = parsed.nodes.get(node_id) {
        if n.kind == 0 || n.kind == 1 {
            let copy = src[n.start..n.end].to_string();
            return replace_range(src, n.end, n.end, &copy);
        }
    }
    src.to_string()
}

/// Deepest element whose byte range contains `offset`.
pub fn api_select_at(src: &str, offset: usize) -> usize {
    let parsed = parse(src);
    let mut best: Option<usize> = None;
    for (id, n) in parsed.nodes.iter().enumerate() {
        if n.kind != 0 {
            continue;
        }
        if n.start <= offset && offset <= n.end {
            if best.is_none() || n.start >= parsed.nodes[best.unwrap()].start {
                best = Some(id);
            }
        }
    }
    best.unwrap_or(0)
}

pub fn api_css_rules(css: &str) -> Vec<NRule> {
    api_css_rules_all(css)
        .into_iter()
        .filter(|r| r.media.is_empty())
        .collect()
}

/// Every rule, including the ones inside `@media` blocks. The CSS Designer uses
/// this; the cascade and the canvas keep using `api_css_rules`, where a
/// breakpoint rule must not act as an unconditional declaration.
pub fn api_css_rules_all(css: &str) -> Vec<NRule> {
    parse_css(css)
        .into_iter()
        .map(|r| NRule {
            selector: r.selector,
            media: r.media,
            start: r.start,
            end: r.end,
            decls: r
                .decls
                .iter()
                .map(|(n, _, vs, ve)| (n.clone(), clean_value(&css[*vs..*ve])))
                .collect(),
        })
        .collect()
}

/// The `@media` conditions in a stylesheet with how many rules each holds, in
/// source order.
pub fn api_css_media_list(css: &str) -> Vec<(String, usize)> {
    let mut out: Vec<(String, usize)> = Vec::new();
    for rule in parse_css(css) {
        if rule.media.is_empty() {
            continue;
        }
        if let Some(existing) = out.iter_mut().find(|(m, _)| m == &rule.media) {
            existing.1 += 1;
        } else {
            out.push((rule.media, 1));
        }
    }
    out
}

pub fn api_css_props(css: &str, selector: &str) -> Vec<(String, String)> {
    let rules = parse_css(css);
    let mut props: Vec<(String, String)> = Vec::new();
    for r in rules.iter().filter(|r| r.media.is_empty()) {
        for sel in r.selector.split(',') {
            if sel.trim() == selector.trim() {
                for (name, _, vs, ve) in r.decls.iter() {
                    let val = clean_value(&css[*vs..*ve]);
                    if let Some(existing) =
                        props.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(name))
                    {
                        existing.1 = val;
                    } else {
                        props.push((name.clone(), val));
                    }
                }
            }
        }
    }
    props
}

pub fn api_css_set(css: &str, selector: &str, prop: &str, value: &str) -> String {
    let selector = selector.trim();
    let rules = parse_css(css);
    if let Some(r) = rules
        .iter()
        .rev()
        .find(|r| r.media.is_empty() && r.selector.split(',').any(|x| x.trim() == selector))
    {
        if let Some((_, _, vs, ve)) = r
            .decls
            .iter()
            .rev()
            .find(|(n, _, _, _)| n.eq_ignore_ascii_case(prop))
        {
            return replace_range(css, *vs, *ve, value);
        }
        let indent = "\n\t";
        return replace_range(
            css,
            r.body_end,
            r.body_end,
            &format!("{}{}: {};", indent, prop, value),
        );
    }
    format!("{}\n\n{} {{\n\t{}: {};\n}}\n", css.trim_end(), selector, prop, value)
}

/// Remove one declaration from the rule that matches `selector`. Used by the
/// property inspector when a visual field is cleared, so class rules stay
/// clean instead of ending up with `color: ;`.
pub fn api_css_unset(css: &str, selector: &str, prop: &str) -> String {
    let selector = selector.trim();
    let mut hit: Option<(usize, usize)> = None;
    for r in parse_css(css).iter().rev() {
        if !r.media.is_empty() || !r.selector.split(',').any(|x| x.trim() == selector) {
            continue;
        }
        if let Some((_, ns, _, ve)) = r
            .decls
            .iter()
            .rev()
            .find(|(n, _, _, _)| n.eq_ignore_ascii_case(prop))
        {
            hit = Some((*ns, *ve));
            break;
        }
    }
    let Some((start, value_end)) = hit else {
        return css.to_string();
    };
    let mut end = value_end.min(css.len());
    while end < css.len() && css.as_bytes()[end] == b';' {
        end += 1;
    }
    let mut out = String::with_capacity(css.len());
    out.push_str(&css[..start]);
    out.push_str(&css[end..]);
    out
}

/// Add or update a declaration inside a `min-width` media query. The rule is
/// created on first use, which gives the visual editor a small mobile-first
/// path without generating a second stylesheet.
pub fn api_css_media_set(
    css: &str,
    selector: &str,
    min_width: &str,
    prop: &str,
    value: &str,
) -> String {
    let selector = selector.trim();
    let needle = format!("min-width:{}", min_width.trim().replace(' ', ""));
    let mut from = 0usize;
    while let Some(p) = find_ci(css, "@media", from) {
        let Some(open) = css[p..].find('{').map(|q| p + q) else {
            break;
        };
        let cond: String = css[p..open]
            .to_ascii_lowercase()
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        if cond.contains(&needle) {
            let mut depth = 0i32;
            let mut close = None;
            for (off, ch) in css[open..].char_indices() {
                match ch {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            close = Some(open + off);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            if let Some(close) = close {
                let inner = &css[open + 1..close];
                let next = if value.trim().is_empty() {
                    api_css_unset(inner, selector, prop)
                } else {
                    api_css_set(inner, selector, prop, value)
                };
                return format!("{}{}{}", &css[..open + 1], next, &css[close..]);
            }
        }
        from = open + 1;
    }
    if value.trim().is_empty() {
        return css.to_string();
    }
    format!(
        "{}\n\n@media (min-width: {}) {{\n\t{} {{\n\t\t{}: {};\n\t}}\n}}\n",
        css.trim_end(),
        min_width,
        selector,
        prop,
        value
    )
}

/// Apply a declaration inside a stylesheet's existing media query, matching the
/// condition by its text (for example `(max-width: 720px)`). The block is
/// created when it is not there yet, so the CSS Designer can add a breakpoint
/// and immediately write into it.
pub fn api_css_set_in_media(
    css: &str,
    selector: &str,
    media: &str,
    prop: &str,
    value: &str,
) -> String {
    let selector = selector.trim();
    let media = media.trim();
    if media.is_empty() {
        return api_css_set(css, selector, prop, value);
    }
    let want: String = media
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase();
    let mut from = 0usize;
    while let Some(p) = find_ci(css, "@media", from) {
        let Some(open) = css[p..].find('{').map(|q| p + q) else {
            break;
        };
        let cond: String = css[p + "@media".len()..open]
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .to_ascii_lowercase();
        if cond == want {
            let mut depth = 0i32;
            let mut close = None;
            for (off, ch) in css[open..].char_indices() {
                match ch {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            close = Some(open + off);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            if let Some(close) = close {
                let inner = &css[open + 1..close];
                let next = if value.trim().is_empty() {
                    api_css_unset(inner, selector, prop)
                } else {
                    api_css_set(inner, selector, prop, value)
                };
                return format!("{}{}{}", &css[..open + 1], next, &css[close..]);
            }
        }
        from = open + 1;
    }
    if value.trim().is_empty() {
        return css.to_string();
    }
    format!(
        "{}\n\n@media {} {{\n\t{} {{\n\t\t{}: {};\n\t}}\n}}\n",
        css.trim_end(),
        media,
        selector,
        prop,
        value
    )
}

/// Apply a declaration to the generated class stylesheet, or inline when the
/// element has no class. This is the class-first path used by the visual
/// property inspector.
pub fn api_style_class_set(src: &str, node_id: usize, prop: &str, value: &str) -> String {
    let parsed = parse(src);
    let Some(node) = parsed.nodes.get(node_id) else {
        return src.to_string();
    };
    if node.kind != 0 {
        return src.to_string();
    }
    let Some(class) = class_token(node) else {
        return write_style(src, node_id, &[(prop, value)]);
    };
    let selector = format!(".{class}");
    write_class_rule(src, node_id, |css| {
        if value.trim().is_empty() {
            api_css_unset(css, &selector, prop)
        } else {
            api_css_set(css, &selector, prop, value)
        }
    })
}

/// The same class-first rule writer, but inside a `min-width` media query.
pub fn api_style_class_media(
    src: &str,
    node_id: usize,
    min_width: &str,
    prop: &str,
    value: &str,
) -> String {
    let parsed = parse(src);
    let Some(node) = parsed.nodes.get(node_id) else {
        return src.to_string();
    };
    if node.kind != 0 || class_token(node).is_none() {
        return src.to_string();
    }
    let selector = match class_token(node) {
        Some(class) => format!(".{class}"),
        None => return src.to_string(),
    };
    write_class_rule(src, node_id, |css| {
        api_css_media_set(css, &selector, min_width, prop, value)
    })
}

/// The first class token of an element, if any.
fn class_token(node: &Node) -> Option<String> {
    node.attrs
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("class"))
        .and_then(|a| a.value.split_whitespace().next())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

/// Rewrite the contents of a generated class stylesheet, creating it just
/// before `</head>` when needed. `make` receives the current stylesheet text.
fn write_class_rule<F>(src: &str, _node_id: usize, make: F) -> String
where
    F: FnOnce(&str) -> String,
{
    let parsed = parse(src);
    let marker = parsed.nodes.iter().find(|n| {
        n.kind == 0
            && n.tag.eq_ignore_ascii_case("style")
            && n.attrs
                .iter()
                .any(|a| a.name.eq_ignore_ascii_case("data-webcraft"))
    });
    if let Some(style) = marker {
        let start = style.open_end.min(src.len());
        let end = style.inner_end.min(src.len()).max(start);
        let css = make(&src[start..end]);
        let mut out = String::with_capacity(src.len() + css.len());
        out.push_str(&src[..start]);
        out.push('\n');
        out.push_str(css.trim());
        out.push('\n');
        out.push_str(&src[end..]);
        return out;
    }
    let css = make("");
    if css.trim().is_empty() {
        return src.to_string();
    }
    let block = format!(
        "<style data-webcraft=\"classes\">\n{}\n</style>\n",
        css.trim()
    );
    // Insert at the end of the body so existing element ids (and therefore the
    // current selection) do not shift when the block appears.
    let at = find_ci(src, "</body>", 0)
        .or_else(|| find_ci(src, "</html>", 0))
        .unwrap_or(src.len());
    let mut out = String::with_capacity(src.len() + block.len());
    out.push_str(&src[..at]);
    out.push_str(&block);
    out.push_str(&src[at..]);
    out
}

pub fn api_find(src: &str, needle: &str, match_case: bool) -> Vec<(usize, usize, usize)> {
    let mut hits = Vec::new();
    if needle.is_empty() {
        return hits;
    }
    if match_case {
        let mut from = 0;
        while let Some(p) = src[from..].find(needle) {
            let at = from + p;
            hits.push((at, at + needle.len(), line_of(src, at)));
            from = at + needle.len().max(1);
            if hits.len() > 500 {
                break;
            }
        }
    } else {
        let hay = src.to_lowercase();
        let low = needle.to_lowercase();
        let mut from = 0;
        while let Some(p) = hay[from..].find(&low) {
            let at = from + p;
            hits.push((at, at + needle.len(), line_of(src, at)));
            from = at + needle.len().max(1);
            if hits.len() > 500 {
                break;
            }
        }
    }
    hits
}

pub fn api_complete(src: &str, offset: usize, kind: u32) -> Vec<String> {
    let offset = offset.min(src.len());
    let before = &src[..offset];
    let mut items: Vec<String> = Vec::new();
    if kind == 1 {
        const PROPS: &[&str] = &[
            "align-items", "background", "background-color", "background-image", "border",
            "border-radius", "box-shadow", "box-sizing", "color", "display", "flex",
            "flex-direction", "font-family", "font-size", "font-weight", "height",
            "justify-content", "left", "letter-spacing", "line-height", "margin",
            "margin-bottom", "margin-left", "margin-right", "margin-top", "max-width",
            "opacity", "overflow", "padding", "padding-bottom", "padding-left",
            "padding-right", "padding-top", "position", "right", "text-align",
            "text-decoration", "text-transform", "top", "transform", "transition", "width",
            "z-index",
        ];
        let word = before
            .rsplit(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
            .next()
            .unwrap_or("");
        for p in PROPS {
            if word.is_empty() || p.starts_with(word) {
                items.push(p.to_string());
            }
        }
    } else if kind == 2 {
        const KW: &[&str] = &[
            "const", "let", "var", "function", "return", "if", "else", "for", "while",
            "querySelector", "addEventListener", "classList", "document", "window", "console",
            "true", "false",
        ];
        let word = before
            .rsplit(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .next()
            .unwrap_or("");
        for p in KW {
            if word.is_empty() || p.starts_with(word) {
                items.push(p.to_string());
            }
        }
    } else {
        const TAGS: &[&str] = &[
            "a", "article", "aside", "body", "button", "div", "footer", "form", "h1", "h2",
            "h3", "head", "header", "html", "img", "input", "li", "link", "main", "meta",
            "nav", "p", "script", "section", "span", "style", "title", "ul", "table", "tr",
            "td",
        ];
        const ATTRS: &[&str] = &[
            "alt", "class", "content", "data-", "height", "href", "id", "lang", "rel", "src",
            "style", "title", "type", "width",
        ];
        const SNIPPETS: &[(&str, &str)] = &[
            (
                "doctype",
                "<!DOCTYPE html>\n",
            ),
            (
                "linkcss",
                "<link rel=\"stylesheet\" href=\"styles.css\">",
            ),
            (
                "navlist",
                "<nav>\n\t<ul>\n\t\t<li><a href=\"#\">Item</a></li>\n\t</ul>\n</nav>",
            ),
            (
                "card",
                "<article class=\"card\">\n\t<h2>Title</h2>\n\t<p>Text</p>\n</article>",
            ),
            (
                "formgroup",
                "<div class=\"form-group\">\n\t<label for=\"field\">Label</label>\n\t<input id=\"field\" name=\"field\" type=\"text\">\n</div>",
            ),
        ];
        let in_tag = before
            .rfind('<')
            .map(|p| p > before.rfind('>').unwrap_or(0))
            .unwrap_or(false);
        let word = before
            .rsplit(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
            .next()
            .unwrap_or("");
        if !in_tag {
            // Local snippets, matched by name so a half-typed word can expand
            // into a small accessible block without leaving the editor.
            for (name, body) in SNIPPETS {
                if word.len() >= 2 && name.starts_with(word) {
                    items.push(body.to_string());
                }
            }
        }
        if in_tag {
            for a in ATTRS {
                if word.is_empty() || a.starts_with(word) {
                    items.push(a.to_string());
                }
            }
        } else {
            for t in TAGS {
                if word.is_empty() || t.starts_with(word) {
                    items.push(t.to_string());
                }
            }
        }
    }
    items.truncate(40);
    items
}
