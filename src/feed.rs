//! Static RSS 2.0 feed generation for the open site.
//!
//! Everything here is plain `std`: the feed is built by formatting XML into a
//! `String` and written to `feed.xml` in the project root. No crate beyond the
//! standard library is involved, so `cargo build --offline` stays intact.
//!
//! The scan walks the project for HTML/PHP pages, reads each `<title>`, its
//! meta description (or the first paragraph), a relative URL and the file
//! timestamp, then sorts the newest pages first. Folder names such as `.git`,
//! `node_modules` and `target` are skipped so the feed only describes the
//! person's own pages.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::{App, Screen};

/// One page in the generated feed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedItem {
    pub title: String,
    pub description: String,
    /// Relative URL with forward slashes, e.g. `about/team.html`.
    pub link: String,
    /// RFC 2822 timestamp, always in GMT.
    pub pub_date: String,
    pub path: PathBuf,
    pub modified: SystemTime,
}

/// The result of trying to insert the RSS `<link>` element.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkInsert {
    /// The page changed; the string is the new document.
    Added(String),
    /// The page already points at a feed.
    AlreadyThere,
    /// The page has no `<head>` element to insert into.
    NoHead,
}

pub const LINK_SNIPPET: &str =
    "<link rel=\"alternate\" type=\"application/rss+xml\" title=\"RSS Feed\" href=\"feed.xml\">";

/// A page the feed can describe.
pub fn is_page(path: &Path) -> bool {
    matches!(
        path.extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .as_deref(),
        Some("html") | Some("htm") | Some("php") | Some("phtml")
    )
}

fn skip_dir(name: &str) -> bool {
    if name.starts_with('.') {
        return true;
    }
    matches!(
        name.to_ascii_lowercase().as_str(),
        "node_modules" | "target" | "__macosx" | "vendor"
    )
}

/// Walk `root` and collect HTML/PHP pages in a stable order.
pub fn collect_pages(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut here: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        here.sort();
        for path in here {
            if path.is_dir() {
                let name = path
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default();
                if !skip_dir(&name) {
                    stack.push(path);
                }
            } else if is_page(&path) {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

/// Turn an absolute path into a percent-encoded URL relative to the project.
pub fn relative_url(root: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path);
    let mut text = String::new();
    for (i, part) in rel.components().enumerate() {
        if i > 0 {
            text.push('/');
        }
        let piece = part.as_os_str().to_string_lossy().replace('\\', "/");
        for byte in piece.bytes() {
            let keep =
                byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~' | b'/');
            if keep {
                text.push(byte as char);
            } else {
                text.push('%');
                text.push_str(&format!("{byte:02X}"));
            }
        }
    }
    if text.is_empty() {
        "index.html".into()
    } else {
        text
    }
}

/// Escape text for XML element content.
pub fn xml_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if (c as u32) < 0x20 && c != '\n' && c != '\t' => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

/// The visible text of an HTML fragment, with tags stripped and whitespace
/// collapsed. Used for the description fallback.
fn plain_text(fragment: &str) -> String {
    let mut out = String::with_capacity(fragment.len());
    let mut in_tag = false;
    let mut in_entity = false;
    let mut entity = String::new();
    for ch in fragment.chars() {
        if in_tag {
            if ch == '>' {
                in_tag = false;
                out.push(' ');
            }
            continue;
        }
        if in_entity {
            if ch == ';' {
                out.push_str(&decode_entity(&entity));
                in_entity = false;
                entity.clear();
            } else if entity.len() < 10 {
                entity.push(ch);
            } else {
                out.push('&');
                out.push_str(&entity);
                in_entity = false;
                entity.clear();
            }
            continue;
        }
        match ch {
            '<' => in_tag = true,
            '&' => {
                in_entity = true;
                entity.clear();
            }
            c if c.is_whitespace() => out.push(' '),
            c => out.push(c),
        }
    }
    if in_entity {
        out.push('&');
        out.push_str(&entity);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn decode_entity(entity: &str) -> String {
    match entity.to_ascii_lowercase().as_str() {
        "amp" => "&".into(),
        "lt" => "<".into(),
        "gt" => ">".into(),
        "quot" => "\"".into(),
        "apos" | "#39" => "'".into(),
        "nbsp" => " ".into(),
        "mdash" => "—".into(),
        "ndash" => "–".into(),
        _ => {
            if let Some(hex) = entity
                .strip_prefix("#x")
                .or_else(|| entity.strip_prefix("#X"))
            {
                if let Ok(n) = u32::from_str_radix(hex, 16) {
                    if let Some(ch) = char::from_u32(n) {
                        return ch.to_string();
                    }
                }
            }
            if let Some(dec) = entity.strip_prefix('#') {
                if let Ok(n) = dec.parse::<u32>() {
                    if let Some(ch) = char::from_u32(n) {
                        return ch.to_string();
                    }
                }
            }
            format!("&{entity};")
        }
    }
}

/// Read the inner text of the first `<title>` element.
pub fn extract_title(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let open = lower.find("<title")?;
    let start = lower[open..].find('>')? + open + 1;
    let end = lower[start..].find("</title>")? + start;
    let title = plain_text(&html[start..end]);
    if title.is_empty() { None } else { Some(title) }
}

fn attrs_of(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0usize;
    while let Some(hit) = lower[from..].find(name) {
        let at = from + hit;
        let before_ok = at == 0
            || !(lower.as_bytes()[at - 1].is_ascii_alphanumeric()
                || lower.as_bytes()[at - 1] == b'-');
        let after = at + name.len();
        let after_ok = after >= lower.len()
            || !(lower.as_bytes()[after].is_ascii_alphanumeric()
                || lower.as_bytes()[after] == b'-');
        if before_ok && after_ok {
            let mut i = after;
            while i < lower.len() && lower.as_bytes()[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < lower.len() && lower.as_bytes()[i] == b'=' {
                i += 1;
                while i < lower.len() && lower.as_bytes()[i].is_ascii_whitespace() {
                    i += 1;
                }
                if i < tag.len() {
                    let quote = tag.as_bytes()[i];
                    if quote == b'"' || quote == b'\'' {
                        let rest = &tag[i + 1..];
                        if let Some(end) = rest.find(quote as char) {
                            return Some(plain_text(&rest[..end]));
                        }
                        return None;
                    }
                    let rest = &tag[i..];
                    let end = rest
                        .find(|c: char| c.is_whitespace() || c == '>')
                        .unwrap_or(rest.len());
                    return Some(plain_text(&rest[..end]));
                }
            }
        }
        from = after.max(at + 1);
    }
    None
}

/// The page summary: `<meta name="description">`, then `og:description`, then
/// the first paragraph's visible text.
pub fn extract_description(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let mut from = 0usize;
    while let Some(hit) = lower[from..].find("<meta") {
        let start = from + hit;
        let end = lower[start..].find('>').map(|e| start + e + 1)?;
        let tag = &html[start..end];
        let name = attrs_of(tag, "name").unwrap_or_default();
        let property = attrs_of(tag, "property").unwrap_or_default();
        if name.eq_ignore_ascii_case("description")
            || property.eq_ignore_ascii_case("og:description")
            || name.eq_ignore_ascii_case("twitter:description")
        {
            if let Some(content) = attrs_of(tag, "content") {
                let trimmed = content.trim();
                if !trimmed.is_empty() {
                    return Some(trim_text(trimmed, 240));
                }
            }
        }
        from = end;
    }
    let plower = html.to_ascii_lowercase();
    let mut from = 0usize;
    while let Some(hit) = plower[from..].find("<p") {
        let start = from + hit;
        let open_end = plower[start..].find('>').map(|e| start + e + 1)?;
        let close = plower[open_end..]
            .find("</p>")
            .map(|e| open_end + e)
            .unwrap_or(html.len());
        let text = plain_text(&html[open_end..close]);
        if text.len() >= 24 {
            return Some(trim_text(&text, 240));
        }
        from = close.saturating_add(4).min(html.len());
        if from >= html.len() {
            break;
        }
    }
    None
}

fn trim_text(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Convert a moment to `Thu, 01 Jan 1970 00:00:00 GMT` (RFC 2822).
pub fn rfc2822(time: SystemTime) -> String {
    let secs = time
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (hour, minute, second) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    let (year, month, day) = civil_from_days(days);
    let weekday = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"][days.rem_euclid(7) as usize];
    let month_name = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ][(month.saturating_sub(1)) as usize];
    format!("{weekday}, {day:02} {month_name} {year} {hour:02}:{minute:02}:{second:02} GMT")
}

/// Howard Hinnant's civil-from-days algorithm.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Build the feed text without touching the disk.
pub fn build_feed(root: &Path, site_title: &str) -> Result<(String, Vec<FeedItem>), String> {
    if !root.is_dir() {
        return Err("Open a site folder before generating a feed.".into());
    }
    let mut items = Vec::new();
    for path in collect_pages(root) {
        let Ok(html) = fs::read_to_string(&path) else {
            continue;
        };
        let modified = fs::metadata(&path)
            .and_then(|m| m.modified())
            .unwrap_or(UNIX_EPOCH);
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().replace(['-', '_'], " "))
            .unwrap_or_else(|| "Untitled".into());
        let title = extract_title(&html).unwrap_or_else(|| {
            let mut chars = stem.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => "Untitled".into(),
            }
        });
        let description =
            extract_description(&html).unwrap_or_else(|| format!("A page from {site_title}."));
        items.push(FeedItem {
            title,
            description,
            link: relative_url(root, &path),
            pub_date: rfc2822(modified),
            path,
            modified,
        });
    }
    items.sort_by(|a, b| {
        b.modified
            .cmp(&a.modified)
            .then_with(|| a.link.cmp(&b.link))
    });
    items.truncate(50);
    if items.is_empty() {
        return Err("No HTML or PHP pages were found in this site.".into());
    }

    let channel_link = if root.join("index.html").is_file() {
        "index.html".to_string()
    } else if root.join("index.php").is_file() {
        "index.php".to_string()
    } else {
        items[0].link.clone()
    };
    let build_date = items[0].pub_date.clone();

    let mut xml = String::new();
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str("<rss version=\"2.0\">\n");
    xml.push_str("  <channel>\n");
    xml.push_str(&format!("    <title>{}</title>\n", xml_escape(site_title)));
    xml.push_str(&format!("    <link>{}</link>\n", xml_escape(&channel_link)));
    xml.push_str(&format!(
        "    <description>{}</description>\n",
        xml_escape(&format!("Pages published in {site_title}."))
    ));
    xml.push_str("    <language>en-us</language>\n");
    xml.push_str(&format!(
        "    <lastBuildDate>{build_date}</lastBuildDate>\n"
    ));
    xml.push_str("    <generator>WebCraft</generator>\n");
    for item in &items {
        xml.push_str("    <item>\n");
        xml.push_str(&format!(
            "      <title>{}</title>\n",
            xml_escape(&item.title)
        ));
        xml.push_str(&format!("      <link>{}</link>\n", xml_escape(&item.link)));
        xml.push_str(&format!(
            "      <description>{}</description>\n",
            xml_escape(&item.description)
        ));
        xml.push_str(&format!(
            "      <guid isPermaLink=\"false\">{}</guid>\n",
            xml_escape(&item.link)
        ));
        xml.push_str(&format!("      <pubDate>{}</pubDate>\n", item.pub_date));
        xml.push_str("    </item>\n");
    }
    xml.push_str("  </channel>\n");
    xml.push_str("</rss>\n");
    Ok((xml, items))
}

/// Write `feed.xml` in the project root and report how many pages it lists.
pub fn write_feed(root: &Path, site_title: &str) -> Result<(PathBuf, usize), String> {
    let (xml, items) = build_feed(root, site_title)?;
    let path = root.join("feed.xml");
    fs::write(&path, xml).map_err(|e| format!("Could not write feed.xml: {e}"))?;
    Ok((path, items.len()))
}

/// Insert the feed `<link>` just before `</head>`. Idempotent: a page that
/// already advertises a feed is left untouched.
pub fn insert_rss_link(html: &str) -> LinkInsert {
    let lower = html.to_ascii_lowercase();
    if lower.contains("application/rss+xml") {
        return LinkInsert::AlreadyThere;
    }
    if let Some(at) = lower.find("</head>") {
        let line_start = html[..at].rfind('\n').map(|i| i + 1).unwrap_or(0);
        let indent: String = html[line_start..at]
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect();
        let mut next = String::with_capacity(html.len() + LINK_SNIPPET.len() + 2);
        next.push_str(&html[..at]);
        if at > 0 && !html[..at].ends_with('\n') {
            next.push('\n');
        }
        next.push_str(&indent);
        next.push_str("  ");
        next.push_str(LINK_SNIPPET);
        next.push('\n');
        next.push_str(&html[at..]);
        return LinkInsert::Added(next);
    }
    if let Some(open) = lower.find("<head") {
        if let Some(off) = lower[open..].find('>') {
            let at = open + off + 1;
            let mut next = String::with_capacity(html.len() + LINK_SNIPPET.len() + 2);
            next.push_str(&html[..at]);
            next.push('\n');
            next.push_str("  ");
            next.push_str(LINK_SNIPPET);
            next.push_str(&html[at..]);
            return LinkInsert::Added(next);
        }
    }
    LinkInsert::NoHead
}

impl App {
    /// Site ▸ Generate RSS Feed (`feed.xml`): scan the open site and write the
    /// feed into its root, then report what happened.
    pub fn generate_rss_feed(&mut self) {
        let root = self.root.clone();
        let title = self.site_name.clone();
        match write_feed(&root, &title) {
            Ok((path, count)) => {
                let name = path
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "feed.xml".into());
                self.toast(format!(
                    "Wrote {name} with {count} page{}",
                    if count == 1 { "" } else { "s" }
                ));
            }
            Err(message) => self.toast(message),
        }
    }

    /// Site ▸ Insert RSS Link in Head: add the `<link rel="alternate">` element
    /// to the page in front of the person, without saving behind their back.
    pub fn insert_rss_link(&mut self) {
        if self.tabs.get(self.active).map(|t| t.kind) != Some(0) {
            let candidate = ["index.html", "index.htm", "index.php"]
                .iter()
                .map(|name| self.root.join(name))
                .find(|path| path.is_file());
            match candidate {
                Some(path) => self.open_path(path),
                None => {
                    self.toast("Open an HTML page first");
                    return;
                }
            }
        }
        if self.screen != Screen::Editor {
            self.screen = Screen::Editor;
        }
        let index = self.active;
        let Some(tab) = self.tabs.get(index) else {
            self.toast("Open an HTML page first");
            return;
        };
        let current = tab.text.clone();
        match crate::feed::insert_rss_link(&current) {
            LinkInsert::Added(next) => {
                self.undo.push((index, current, next.clone()));
                self.tabs[index].text = next;
                self.tabs[index].tokens_stale = true;
                self.reload();
                self.toast("RSS link added to <head> (save to keep it)");
            }
            LinkInsert::AlreadyThere => self.toast("This page already links to a feed"),
            LinkInsert::NoHead => self.toast("This page has no <head> element"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn temp_dir(tag: &str) -> PathBuf {
        let mut path = std::env::temp_dir();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        path.push(format!(
            "webcraft-feed-{tag}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("temp dir");
        path
    }

    #[test]
    fn escaped_xml_entities() {
        assert_eq!(
            xml_escape("a & b < tag > \"q\" 's'"),
            "a &amp; b &lt; tag &gt; &quot;q&quot; &apos;s&apos;"
        );
    }

    #[test]
    fn reads_title_and_description() {
        let html = "<html><head><title> My &amp; Page </title>\
            <meta name=\"description\" content=\"Short summary &mdash; here\">\
            </head><body><p>Longer body copy that should not win.</p></body></html>";
        assert_eq!(extract_title(html).as_deref(), Some("My & Page"));
        assert_eq!(
            extract_description(html).as_deref(),
            Some("Short summary — here")
        );
    }

    #[test]
    fn description_falls_back_to_first_paragraph() {
        let html = "<body><p></p><p>This paragraph is long enough to describe the page.</p></body>";
        assert_eq!(
            extract_description(html).as_deref(),
            Some("This paragraph is long enough to describe the page.")
        );
    }

    #[test]
    fn rfc2822_epoch() {
        assert_eq!(rfc2822(UNIX_EPOCH), "Thu, 01 Jan 1970 00:00:00 GMT");
        assert_eq!(
            rfc2822(UNIX_EPOCH + Duration::from_secs(86_400 * 365)),
            "Fri, 01 Jan 1971 00:00:00 GMT"
        );
    }

    #[test]
    fn inserts_link_once_before_head_close() {
        let html = "<!DOCTYPE html>\n<html>\n<head>\n  <title>x</title>\n</head>\n<body></body>\n</html>\n";
        let once = match insert_rss_link(html) {
            LinkInsert::Added(next) => next,
            other => panic!("expected Added, got {other:?}"),
        };
        assert!(once.contains("application/rss+xml"));
        assert!(once.find("application/rss+xml").unwrap() < once.find("</head>").unwrap());
        assert_eq!(insert_rss_link(&once), LinkInsert::AlreadyThere);
        assert_eq!(insert_rss_link("<body>no head</body>"), LinkInsert::NoHead);
    }

    #[test]
    fn writes_feed_for_project_pages() {
        let dir = temp_dir("site");
        fs::create_dir_all(dir.join("about")).unwrap();
        fs::write(
            dir.join("index.html"),
            "<html><head><title>Home page</title><meta name=\"description\" content=\"Welcome\"></head><body></body></html>",
        )
        .unwrap();
        fs::write(
            dir.join("about").join("team.html"),
            "<html><head><title>Team &amp; people</title></head><body><p>Meet the small team behind the studio.</p></body></html>",
        )
        .unwrap();
        fs::write(dir.join("notes.txt"), "not a page").unwrap();
        fs::create_dir_all(dir.join("node_modules")).unwrap();
        fs::write(
            dir.join("node_modules").join("skip.html"),
            "<title>Skip</title>",
        )
        .unwrap();

        let (xml, items) = build_feed(&dir, "Test Studio").unwrap();
        assert_eq!(items.len(), 2);
        assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"));
        assert!(xml.contains("<rss version=\"2.0\">"));
        assert!(xml.contains("<title>Home page</title>"));
        assert!(xml.contains("<title>Team &amp; people</title>"));
        assert!(xml.contains("<link>about/team.html</link>"));
        assert!(!xml.contains("Skip"));

        let (path, count) = write_feed(&dir, "Test Studio").unwrap();
        assert_eq!(count, 2);
        assert!(path.is_file());
        assert_eq!(path.file_name().and_then(|n| n.to_str()), Some("feed.xml"));
        let written = fs::read_to_string(&path).unwrap();
        assert!(written.contains("<generator>WebCraft</generator>"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_site_folder_is_reported() {
        let missing = std::env::temp_dir().join("webcraft-feed-missing-not-here");
        let _ = fs::remove_dir_all(&missing);
        assert!(build_feed(&missing, "x").is_err());
    }
}
