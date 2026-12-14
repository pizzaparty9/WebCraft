//! The Build Plan: a plain-language inventory of everything a website can be
//! made from.
//!
//! Each entry is a working, self-contained piece of the page. Adding one puts
//! its markup into the open HTML document and leaves a tiny invisible marker
//! (`wc-block:<id>`) beside it. The marker is what makes the plan resumable:
//! close the editor, reopen the page, and the plan still knows which parts are
//! already there. It also powers the test pages and the self-test, so a part is
//! never merely ticked by hand.
//!
//! The module owns both the catalogue and the screen. Keeping them together
//! means a block cannot appear in the list without also taking part in the
//! plan audit.

use std::collections::HashSet;

use eframe::egui::{
    self, Align, Align2, Color32, Context, FontId, Layout, Margin, RichText, ScrollArea, Sense,
    Stroke, Vec2,
};

use crate::App;
use crate::theme;

const OK_GREEN: Color32 = Color32::from_rgb(0x63, 0xc2, 0x55);
const WARN_AMBER: Color32 = Color32::from_rgb(0xd8, 0xb4, 0x5d);
const ERR_RED: Color32 = Color32::from_rgb(0xd8, 0x6a, 0x5a);

/// Where a piece belongs when it is added to an ordinary page.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Place {
    /// The page frame itself (doctype, html, head, body). Never inserted into a
    /// half-finished page; the plan offers a fresh page instead.
    Doc,
    /// Metadata and links that belong inside `<head>`.
    Head,
    /// A `<style>` block for `<head>`.
    Style,
    /// Ordinary visible content at the end of `<body>`.
    Body,
}

pub struct PlanGroup {
    pub title: &'static str,
    pub hint: &'static str,
}

pub struct PlanBlock {
    pub id: &'static str,
    pub group: usize,
    pub title: &'static str,
    pub blurb: &'static str,
    pub place: Place,
    pub snippet: &'static str,
}

pub const GROUPS: &[PlanGroup] = &[
    PlanGroup {
        title: "Page & head",
        hint: "The quiet machinery around the page: its frame, title, styles and scripts.",
    },
    PlanGroup {
        title: "Structure & layout",
        hint: "The large landmarks that give a page its shape and let people move around.",
    },
    PlanGroup {
        title: "Text & links",
        hint: "Headings, paragraphs, lists and the small pieces that carry the words.",
    },
    PlanGroup {
        title: "Media",
        hint: "Pictures, figures, sound, video, embeds and drawn graphics.",
    },
    PlanGroup {
        title: "Data & forms",
        hint: "Tables, labelled fields and controls for collecting something from a visitor.",
    },
    PlanGroup {
        title: "Building blocks",
        hint: "Reusable sections that appear across real sites: cards, alerts, galleries and more.",
    },
    PlanGroup {
        title: "Style & sharing",
        hint: "Rules that make a site feel finished, plus the metadata search engines read.",
    },
];

/// The whole catalogue, in display order. The order inside a group is the order
/// in which the generated test page presents the pieces.
pub const BLOCKS: &[PlanBlock] = &[
    // --------------------------------------------------------------- setup
    PlanBlock {
        id: "page-shell",
        group: 0,
        title: "Page shell",
        blurb: "Doctype, html, head and body: the frame every page stands on.",
        place: Place::Doc,
        snippet: "",
    },
    PlanBlock {
        id: "charset",
        group: 0,
        title: "Character set",
        blurb: "Tells the browser the page is UTF-8, so accents and symbols appear correctly.",
        place: Place::Head,
        snippet: r##"<!-- wc-block:charset -->
<meta charset="utf-8">"##,
    },
    PlanBlock {
        id: "viewport",
        group: 0,
        title: "Mobile viewport",
        blurb: "Makes the layout fit the width of a phone instead of shrinking the desktop page.",
        place: Place::Head,
        snippet: r##"<!-- wc-block:viewport -->
<meta name="viewport" content="width=device-width, initial-scale=1">"##,
    },
    PlanBlock {
        id: "title-desc",
        group: 0,
        title: "Title & description",
        blurb: "The tab title and the one-line summary search engines show under a result.",
        place: Place::Head,
        snippet: r##"<!-- wc-block:title-desc -->
<title>Page title</title>
<meta name="description" content="A short, clear description of this page.">"##,
    },
    PlanBlock {
        id: "stylesheet",
        group: 0,
        title: "Linked stylesheet",
        blurb: "Connects a separate CSS file so the page's look stays in one place.",
        place: Place::Head,
        snippet: r##"<!-- wc-block:stylesheet -->
<link rel="stylesheet" href="styles.css">"##,
    },
    PlanBlock {
        id: "script",
        group: 0,
        title: "Script file",
        blurb: "Loads JavaScript after the page has been read, without slowing the first paint.",
        place: Place::Head,
        snippet: r##"<!-- wc-block:script -->
<script src="script.js" defer></script>"##,
    },
    PlanBlock {
        id: "favicon",
        group: 0,
        title: "Favicon",
        blurb: "The small mark shown on the browser tab and in bookmarks.",
        place: Place::Head,
        snippet: r##"<!-- wc-block:favicon -->
<link rel="icon" href="favicon.svg" type="image/svg+xml">"##,
    },
    PlanBlock {
        id: "manifest",
        group: 0,
        title: "App manifest",
        blurb: "Lets the site be installed on a phone or desktop with its own icon and name.",
        place: Place::Head,
        snippet: r##"<!-- wc-block:manifest -->
<link rel="manifest" href="site.webmanifest">"##,
    },
    PlanBlock {
        id: "theme-color",
        group: 0,
        title: "Browser colour",
        blurb: "Tints the browser's own toolbar to match the site on mobile devices.",
        place: Place::Head,
        snippet: r##"<!-- wc-block:theme-color -->
<meta name="theme-color" content="#1f4e6b">"##,
    },
    PlanBlock {
        id: "preconnect",
        group: 0,
        title: "Early connection",
        blurb: "Starts the connection to a font or asset server before it is needed.",
        place: Place::Head,
        snippet: r##"<!-- wc-block:preconnect -->
<link rel="preconnect" href="https://cdn.example.com" crossorigin>"##,
    },
    // ----------------------------------------------------------- structure
    PlanBlock {
        id: "header",
        group: 1,
        title: "Site header",
        blurb: "The banner at the top: name, mark and the first way into the site.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:header -->
<header class="site-header">
  <a class="brand" href="index.html">Site name</a>
  <nav aria-label="Main">
    <a href="index.html">Home</a>
    <a href="about.html">About</a>
    <a href="contact.html">Contact</a>
  </nav>
</header>"##,
    },
    PlanBlock {
        id: "nav",
        group: 1,
        title: "Navigation",
        blurb: "A short row of links to the main pages, marked up so screen readers can find it.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:nav -->
<nav class="site-nav" aria-label="Main navigation">
  <a href="index.html">Home</a>
  <a href="about.html">About</a>
  <a href="contact.html">Contact</a>
</nav>"##,
    },
    PlanBlock {
        id: "main",
        group: 1,
        title: "Main content",
        blurb: "The one landmark that holds the reason the visitor came to the page.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:main -->
<main class="page">
  <h1>Page heading</h1>
  <p>Page content goes here.</p>
</main>"##,
    },
    PlanBlock {
        id: "section",
        group: 1,
        title: "Section",
        blurb: "A titled chapter of the page, useful for breaking a long story into parts.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:section -->
<section class="section" id="section-one">
  <h2>Section heading</h2>
  <p>Section content.</p>
</section>"##,
    },
    PlanBlock {
        id: "article",
        group: 1,
        title: "Article",
        blurb: "A self-contained piece such as a news story, a note or a project.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:article -->
<article class="article">
  <header>
    <p class="eyebrow">Notes</p>
    <h2>Article title</h2>
    <p><time datetime="2026-01-01">1 January 2026</time></p>
  </header>
  <p>Article text. A short standfirst or the first paragraph of the piece.</p>
</article>"##,
    },
    PlanBlock {
        id: "aside",
        group: 1,
        title: "Side note",
        blurb: "A smaller aside for related links, a tip or a short backstory.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:aside -->
<aside class="side-note">
  <h2>Side note</h2>
  <p>A related thought, a small tip or a link that would interrupt the main text.</p>
</aside>"##,
    },
    PlanBlock {
        id: "footer",
        group: 1,
        title: "Footer",
        blurb: "The closing strip: copyright, contact details and the quiet links.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:footer -->
<footer class="site-footer">
  <p>&copy; 2026 Site name. Made with care.</p>
  <p><a href="mailto:hello@example.com">hello@example.com</a></p>
</footer>"##,
    },
    PlanBlock {
        id: "hero",
        group: 1,
        title: "Hero banner",
        blurb: "A wide opening panel with a headline, a sentence and one action.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:hero -->
<section class="hero" style="padding:72px 8vw;background:linear-gradient(135deg,#111827,#1f4e6b);color:#f5f7fa;">
  <p style="margin:0 0 10px;font-size:12px;letter-spacing:.18em;text-transform:uppercase;opacity:.7;">Independent studio</p>
  <h1 style="margin:0 0 14px;font-size:42px;line-height:1.05;">A clear opening line for the page</h1>
  <p style="margin:0 0 22px;max-width:44ch;line-height:1.7;opacity:.85;">One or two sentences that say what this page offers and who it is for.</p>
  <a href="#section-one" style="display:inline-block;padding:11px 20px;border:1px solid #9ec5e8;color:#fff;text-decoration:none;font-size:12px;letter-spacing:.12em;text-transform:uppercase;">See more</a>
</section>"##,
    },
    PlanBlock {
        id: "columns",
        group: 1,
        title: "Two columns",
        blurb: "A simple pair of columns that stacks on a narrow screen.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:columns -->
<div class="columns" style="display:grid;grid-template-columns:repeat(auto-fit,minmax(220px,1fr));gap:24px;">
  <div>
    <h2>First column</h2>
    <p>Text or a small list for the first side of the page.</p>
  </div>
  <div>
    <h2>Second column</h2>
    <p>Text or a small list for the second side of the page.</p>
  </div>
</div>"##,
    },
    PlanBlock {
        id: "grid",
        group: 1,
        title: "Three-up grid",
        blurb: "Three equal panels that reflow into one column on a phone.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:grid -->
<div class="grid" style="display:grid;grid-template-columns:repeat(auto-fit,minmax(180px,1fr));gap:16px;">
  <div style="padding:18px;border:1px solid #d8dde4;border-radius:8px;background:#fff;">
    <h3>One</h3><p>A short description of the first item.</p>
  </div>
  <div style="padding:18px;border:1px solid #d8dde4;border-radius:8px;background:#fff;">
    <h3>Two</h3><p>A short description of the second item.</p>
  </div>
  <div style="padding:18px;border:1px solid #d8dde4;border-radius:8px;background:#fff;">
    <h3>Three</h3><p>A short description of the third item.</p>
  </div>
</div>"##,
    },
    PlanBlock {
        id: "divider",
        group: 1,
        title: "Divider",
        blurb: "A thin rule that separates two passages without adding a heading.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:divider -->
<hr style="border:0;border-top:1px solid #d8dde4;margin:28px 0;">"##,
    },
    // ---------------------------------------------------------------- text
    PlanBlock {
        id: "heading-1",
        group: 2,
        title: "Page heading",
        blurb: "The single most important heading on the page (use one h1 per page).",
        place: Place::Body,
        snippet: r##"<!-- wc-block:heading-1 -->
<h1>Page heading</h1>"##,
    },
    PlanBlock {
        id: "heading-2",
        group: 2,
        title: "Section heading",
        blurb: "A second-level heading that starts a new part of the page.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:heading-2 -->
<h2>Section heading</h2>"##,
    },
    PlanBlock {
        id: "heading-3",
        group: 2,
        title: "Small heading",
        blurb: "A third-level heading for a smaller division inside a section.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:heading-3 -->
<h3>Small heading</h3>"##,
    },
    PlanBlock {
        id: "paragraph",
        group: 2,
        title: "Paragraph",
        blurb: "A normal block of body text, with a comfortable line length.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:paragraph -->
<p>Write a clear paragraph here. Short sentences and a little white space make a page easy to read.</p>"##,
    },
    PlanBlock {
        id: "lead",
        group: 2,
        title: "Lead paragraph",
        blurb: "A slightly larger opening paragraph that introduces the page.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:lead -->
<p style="font-size:20px;line-height:1.6;color:#3f4650;max-width:60ch;">A gently larger opening paragraph that says what the visitor is about to read.</p>"##,
    },
    PlanBlock {
        id: "emphasis",
        group: 2,
        title: "Emphasis & fine print",
        blurb: "Bold, italic and small text used sparingly for stress and detail.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:emphasis -->
<p><strong>An important point</strong>, <em>a softer aside</em> and <small>a line of fine print</small>.</p>"##,
    },
    PlanBlock {
        id: "link",
        group: 2,
        title: "Text link",
        blurb: "A working link to another page or an outside address.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:link -->
<p><a href="https://example.com">Read more</a></p>"##,
    },
    PlanBlock {
        id: "button",
        group: 2,
        title: "Button",
        blurb: "A real button for an action on the page, with a plain label.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:button -->
<button type="button">Get started</button>"##,
    },
    PlanBlock {
        id: "list-bulleted",
        group: 2,
        title: "Bulleted list",
        blurb: "A short list where the order of the items does not matter.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:list-bulleted -->
<ul>
  <li>First item</li>
  <li>Second item</li>
  <li>Third item</li>
</ul>"##,
    },
    PlanBlock {
        id: "list-numbered",
        group: 2,
        title: "Numbered list",
        blurb: "A list of steps or ranked items where the order matters.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:list-numbered -->
<ol>
  <li>First step</li>
  <li>Second step</li>
  <li>Third step</li>
</ol>"##,
    },
    PlanBlock {
        id: "description-list",
        group: 2,
        title: "Term & definition",
        blurb: "A definition list for glossaries, specifications and question pairs.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:description-list -->
<dl>
  <dt>Term</dt>
  <dd>A short explanation of the term.</dd>
  <dt>Another term</dt>
  <dd>Its explanation sits here.</dd>
</dl>"##,
    },
    PlanBlock {
        id: "quote",
        group: 2,
        title: "Quotation",
        blurb: "A pull quote with a source line, set apart from the main text.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:quote -->
<blockquote style="margin:0;padding:16px 20px;border-left:3px solid #4b8fce;background:#f5f8fb;">
  <p style="margin:0 0 6px;">"A short quotation that sets the tone of the page."</p>
  <footer style="font-size:12px;color:#6b7280;">&mdash; Name, role</footer>
</blockquote>"##,
    },
    PlanBlock {
        id: "code",
        group: 2,
        title: "Code sample",
        blurb: "A fixed-width block for code, markup or a snippet worth copying.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:code -->
<pre style="overflow:auto;padding:14px;background:#111827;color:#e5e7eb;border-radius:6px;"><code>&lt;p&gt;Hello, world.&lt;/p&gt;</code></pre>"##,
    },
    PlanBlock {
        id: "inline-code",
        group: 2,
        title: "Keys & code in a line",
        blurb: "Short code, a key press and program output, styled inside a sentence.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:inline-code -->
<p>Run <code>npm start</code>, press <kbd>Ctrl</kbd> + <kbd>S</kbd> or read <samp>Build finished</samp>.</p>"##,
    },
    PlanBlock {
        id: "abbreviation",
        group: 2,
        title: "Abbreviation & definition",
        blurb: "Explains a shortened word on hover and marks the first definition of a term.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:abbreviation -->
<p><abbr title="HyperText Markup Language">HTML</abbr> is the language of the web. <dfn>Markup</dfn> means the tags that describe a page.</p>"##,
    },
    PlanBlock {
        id: "highlight",
        group: 2,
        title: "Highlight",
        blurb: "Marks a few words as especially relevant, without turning them into a link.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:highlight -->
<p>Only the <mark>most important phrase</mark> is highlighted.</p>"##,
    },
    PlanBlock {
        id: "sub-sup",
        group: 2,
        title: "Subscript & superscript",
        blurb: "Small raised or lowered text for formulas, units and footnotes.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:sub-sup -->
<p>Water is H<sub>2</sub>O and the area is 12 m<sup>2</sup>.</p>"##,
    },
    PlanBlock {
        id: "address",
        group: 2,
        title: "Contact address",
        blurb: "A postal address or contact block, marked up so it can be found.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:address -->
<address style="font-style:normal;">
  Studio name<br>
  12 Example Street<br>
  Sample City<br>
  <a href="mailto:hello@example.com">hello@example.com</a>
</address>"##,
    },
    PlanBlock {
        id: "date-time",
        group: 2,
        title: "Date & time",
        blurb: "A human-readable date that also carries a machine-readable value.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:date-time -->
<p>Published on <time datetime="2026-01-01">1 January 2026</time>.</p>"##,
    },
    PlanBlock {
        id: "line-break",
        group: 2,
        title: "Line break",
        blurb: "Starts a new line inside one paragraph, as in a poem or an address.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:line-break -->
<p>First line<br>Second line<br>Third line</p>"##,
    },
    PlanBlock {
        id: "inline-quote",
        group: 2,
        title: "Short quotation",
        blurb: "A quotation kept inside the sentence, with a link to where it came from.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:inline-quote -->
<p>As the guide says, <q cite="https://example.com/guide">start with the words, then add the decoration</q>.</p>"##,
    },
    // --------------------------------------------------------------- media
    PlanBlock {
        id: "image",
        group: 3,
        title: "Image",
        blurb: "A picture with alternative text, in a neutral drawn placeholder.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:image -->
<img src="data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='640' height='360'%3E%3Crect width='640' height='360' fill='%232c3036'/%3E%3Ccircle cx='320' cy='150' r='56' fill='%234b8fce'/%3E%3Cpath d='M0 300l180-110 120 80 100-60 240 130v20H0z' fill='%235d646e'/%3E%3C/svg%3E" alt="A neutral placeholder picture" width="640" height="360">"##,
    },
    PlanBlock {
        id: "figure",
        group: 3,
        title: "Figure & caption",
        blurb: "An image paired with a caption that explains it.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:figure -->
<figure style="margin:0;">
  <img src="data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='640' height='360'%3E%3Crect width='640' height='360' fill='%232c3036'/%3E%3Ccircle cx='320' cy='150' r='56' fill='%234b8fce'/%3E%3Cpath d='M0 300l180-110 120 80 100-60 240 130v20H0z' fill='%235d646e'/%3E%3C/svg%3E" alt="A neutral placeholder picture" width="640" height="360">
  <figcaption style="font-size:12px;color:#6b7280;margin-top:6px;">A short caption that tells the reader what they are looking at.</figcaption>
</figure>"##,
    },
    PlanBlock {
        id: "picture",
        group: 3,
        title: "Responsive picture",
        blurb: "Offers different image files for narrow and wide screens.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:picture -->
<picture>
  <source media="(min-width: 720px)" srcset="data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='960' height='420'%3E%3Crect width='960' height='420' fill='%232c3036'/%3E%3Ccircle cx='480' cy='180' r='64' fill='%234b8fce'/%3E%3C/svg%3E">
  <img src="data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='640' height='360'%3E%3Crect width='640' height='360' fill='%232c3036'/%3E%3Ccircle cx='320' cy='150' r='56' fill='%234b8fce'/%3E%3C/svg%3E" alt="A neutral placeholder picture" width="640" height="360">
</picture>"##,
    },
    PlanBlock {
        id: "video",
        group: 3,
        title: "Video",
        blurb: "A player with controls and a text fallback for older browsers.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:video -->
<video controls width="640">
  <source src="movie.mp4" type="video/mp4">
  Your browser does not support the video element.
</video>"##,
    },
    PlanBlock {
        id: "audio",
        group: 3,
        title: "Audio",
        blurb: "A compact sound player with a download fallback.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:audio -->
<audio controls>
  <source src="sound.mp3" type="audio/mpeg">
  <a href="sound.mp3">Download the audio file</a>
</audio>"##,
    },
    PlanBlock {
        id: "iframe",
        group: 3,
        title: "Embedded page",
        blurb: "Places another page or a map inside a bordered frame.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:iframe -->
<iframe src="about:blank" title="Embedded content" width="640" height="360" style="border:1px solid #d8dde4;border-radius:6px;"></iframe>"##,
    },
    PlanBlock {
        id: "svg",
        group: 3,
        title: "Drawn graphic",
        blurb: "A crisp inline SVG that stays sharp at every size and needs no file.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:svg -->
<svg width="120" height="120" viewBox="0 0 120 120" role="img" aria-label="A simple drawn mark">
  <circle cx="60" cy="60" r="52" fill="none" stroke="#4b8fce" stroke-width="6"></circle>
  <path d="M34 62l18 18 34-38" fill="none" stroke="#4b8fce" stroke-width="8" stroke-linecap="round" stroke-linejoin="round"></path>
</svg>"##,
    },
    PlanBlock {
        id: "canvas",
        group: 3,
        title: "Canvas",
        blurb: "A blank drawing surface for charts, games or generated graphics.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:canvas -->
<canvas id="drawing" width="480" height="240" style="border:1px solid #d8dde4;border-radius:6px;">Your browser does not support canvas.</canvas>"##,
    },
    PlanBlock {
        id: "image-map",
        group: 3,
        title: "Clickable image map",
        blurb: "Two or more clickable regions inside one picture, each with its own link.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:image-map -->
<img src="data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='480' height='240'%3E%3Crect width='240' height='240' fill='%231f4e6b'/%3E%3Crect x='240' width='240' height='240' fill='%233f5f4b'/%3E%3C/svg%3E" alt="Two coloured halves" usemap="#sample-map" width="480" height="240">
<map name="sample-map">
  <area shape="rect" coords="0,0,240,240" href="#left" alt="Left half">
  <area shape="rect" coords="240,0,480,240" href="#right" alt="Right half">
</map>"##,
    },
    PlanBlock {
        id: "object-embed",
        group: 3,
        title: "Embedded object",
        blurb: "A general-purpose frame for a document, with a readable fallback inside.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:object-embed -->
<object data="about:blank" type="text/html" width="480" height="240" style="border:1px solid #d8dde4;">
  <p>This embedded content could not be shown. <a href="about:blank">Open it in a new tab</a>.</p>
</object>"##,
    },
    PlanBlock {
        id: "noscript",
        group: 3,
        title: "No-script message",
        blurb: "A short note shown only when the visitor's browser has scripts turned off.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:noscript -->
<noscript><p style="padding:12px;background:#fff4d6;color:#5b4300;">This page works without scripting, but some conveniences need JavaScript.</p></noscript>"##,
    },
    // ---------------------------------------------------------- data/forms
    PlanBlock {
        id: "table",
        group: 4,
        title: "Table",
        blurb: "Rows and columns for data that genuinely belongs in a grid.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:table -->
<table style="border-collapse:collapse;width:100%;">
  <caption style="text-align:left;padding:0 0 8px;font-weight:bold;">Sample data</caption>
  <thead>
    <tr><th scope="col" style="text-align:left;padding:8px;border-bottom:1px solid #d8dde4;">Name</th><th scope="col" style="text-align:left;padding:8px;border-bottom:1px solid #d8dde4;">Value</th></tr>
  </thead>
  <tbody>
    <tr><td style="padding:8px;border-bottom:1px solid #eef1f4;">First row</td><td style="padding:8px;border-bottom:1px solid #eef1f4;">12</td></tr>
    <tr><td style="padding:8px;border-bottom:1px solid #eef1f4;">Second row</td><td style="padding:8px;border-bottom:1px solid #eef1f4;">24</td></tr>
  </tbody>
</table>"##,
    },
    PlanBlock {
        id: "form",
        group: 4,
        title: "Contact form",
        blurb: "A labelled name, email and message form with a send button.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:form -->
<form action="#" method="post">
  <p>
    <label for="contact-name">Name</label><br>
    <input id="contact-name" name="name" type="text" autocomplete="name">
  </p>
  <p>
    <label for="contact-email">Email</label><br>
    <input id="contact-email" name="email" type="email" autocomplete="email">
  </p>
  <p>
    <label for="contact-message">Message</label><br>
    <textarea id="contact-message" name="message" rows="4"></textarea>
  </p>
  <button type="submit">Send</button>
</form>"##,
    },
    PlanBlock {
        id: "fieldset",
        group: 4,
        title: "Grouped fields",
        blurb: "A fieldset and legend that keep related choices together.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:fieldset -->
<fieldset>
  <legend>Contact preferences</legend>
  <label><input type="checkbox" name="newsletter"> Send me the newsletter</label><br>
  <label><input type="checkbox" name="updates"> Send me product updates</label>
</fieldset>"##,
    },
    PlanBlock {
        id: "search",
        group: 4,
        title: "Search field",
        blurb: "A small search form with a clearly labelled input and button.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:search -->
<form role="search" action="#" method="get">
  <label for="site-search">Search this site</label>
  <input id="site-search" type="search" name="q" placeholder="Type a word">
  <button type="submit">Search</button>
</form>"##,
    },
    PlanBlock {
        id: "choice",
        group: 4,
        title: "Tick & choice",
        blurb: "A checkbox for one answer and a pair of radios for one-of-two.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:choice -->
<p><label><input type="checkbox" name="agree"> I agree to the terms</label></p>
<p>
  <label><input type="radio" name="plan" value="basic"> Basic</label>
  <label><input type="radio" name="plan" value="plus"> Plus</label>
</p>"##,
    },
    PlanBlock {
        id: "select",
        group: 4,
        title: "Drop-down list",
        blurb: "A compact select control for choosing one option from a list.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:select -->
<p><label for="topic">Choose a topic</label><br>
<select id="topic" name="topic">
  <option value="">Please choose</option>
  <option value="one">First option</option>
  <option value="two">Second option</option>
</select></p>"##,
    },
    PlanBlock {
        id: "textarea",
        group: 4,
        title: "Long answer",
        blurb: "A multi-line text box for a message or a longer reply.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:textarea -->
<p><label for="reply">Your message</label><br>
<textarea id="reply" name="reply" rows="5" cols="40"></textarea></p>"##,
    },
    PlanBlock {
        id: "range",
        group: 4,
        title: "Slider",
        blurb: "A range control for a value such as volume, price or size.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:range -->
<p><label for="volume">Volume</label>
<input id="volume" type="range" name="volume" min="0" max="100" value="60"></p>"##,
    },
    PlanBlock {
        id: "progress",
        group: 4,
        title: "Progress",
        blurb: "A simple bar that shows how far a task has got.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:progress -->
<p><label for="upload-progress">Upload</label>
<progress id="upload-progress" max="100" value="64">64%</progress></p>"##,
    },
    PlanBlock {
        id: "datalist",
        group: 4,
        title: "Suggested answers",
        blurb: "A text field that offers a list of suggestions as the visitor types.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:datalist -->
<p><label for="city">City</label><br>
<input id="city" name="city" list="cities" placeholder="Start typing">
<datalist id="cities">
  <option value="Amsterdam"></option>
  <option value="Berlin"></option>
  <option value="Lisbon"></option>
</datalist></p>"##,
    },
    PlanBlock {
        id: "meter",
        group: 4,
        title: "Measurement bar",
        blurb: "Shows a value inside a known range, such as storage or a score.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:meter -->
<p><label for="storage">Storage used</label>
<meter id="storage" min="0" max="100" low="40" high="80" optimum="20" value="62">62%</meter></p>"##,
    },
    PlanBlock {
        id: "file-upload",
        group: 4,
        title: "File upload",
        blurb: "Lets the visitor choose a file, limited to sensible kinds.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:file-upload -->
<p><label for="attachment">Attachment</label><br>
<input id="attachment" name="attachment" type="file" accept="image/*,.pdf"></p>"##,
    },
    PlanBlock {
        id: "date-input",
        group: 4,
        title: "Date picker",
        blurb: "A native date field with a calendar, no extra script required.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:date-input -->
<p><label for="start-date">Start date</label><br>
<input id="start-date" name="start" type="date" value="2026-01-01"></p>"##,
    },
    PlanBlock {
        id: "color-input",
        group: 4,
        title: "Colour picker",
        blurb: "A small swatch that opens the system colour chooser.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:color-input -->
<p><label for="brand-colour">Brand colour</label>
<input id="brand-colour" name="colour" type="color" value="#4b8fce"></p>"##,
    },
    // ----------------------------------------------------------- components
    PlanBlock {
        id: "card",
        group: 5,
        title: "Card",
        blurb: "A small framed summary: a visual, a title and one line of copy.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:card -->
<article class="card" style="max-width:340px;border:1px solid #d8dde4;border-radius:10px;overflow:hidden;background:#fff;">
  <div style="height:140px;background:linear-gradient(135deg,#1f4e6b,#111827);"></div>
  <div style="padding:16px;">
    <h3 style="margin:0 0 6px;">Card title</h3>
    <p style="margin:0;color:#5b6470;">One short line that explains the card.</p>
  </div>
</article>"##,
    },
    PlanBlock {
        id: "card-grid",
        group: 5,
        title: "Card row",
        blurb: "Three cards side by side, reflowing to a single column.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:card-grid -->
<div style="display:grid;grid-template-columns:repeat(auto-fit,minmax(200px,1fr));gap:16px;">
  <article style="border:1px solid #d8dde4;border-radius:10px;overflow:hidden;background:#fff;">
    <div style="height:100px;background:linear-gradient(135deg,#1f4e6b,#111827);"></div>
    <div style="padding:14px;"><h3 style="margin:0 0 4px;">One</h3><p style="margin:0;color:#5b6470;">First short line.</p></div>
  </article>
  <article style="border:1px solid #d8dde4;border-radius:10px;overflow:hidden;background:#fff;">
    <div style="height:100px;background:linear-gradient(135deg,#3f5f4b,#15251b);"></div>
    <div style="padding:14px;"><h3 style="margin:0 0 4px;">Two</h3><p style="margin:0;color:#5b6470;">Second short line.</p></div>
  </article>
  <article style="border:1px solid #d8dde4;border-radius:10px;overflow:hidden;background:#fff;">
    <div style="height:100px;background:linear-gradient(135deg,#5a4636,#241a12);"></div>
    <div style="padding:14px;"><h3 style="margin:0 0 4px;">Three</h3><p style="margin:0;color:#5b6470;">Third short line.</p></div>
  </article>
</div>"##,
    },
    PlanBlock {
        id: "accordion",
        group: 5,
        title: "Accordion",
        blurb: "Collapsible question-and-answer pairs that work without JavaScript.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:accordion -->
<div class="accordion">
  <details open>
    <summary>First question</summary>
    <p>The answer to the first question.</p>
  </details>
  <details>
    <summary>Second question</summary>
    <p>The answer to the second question.</p>
  </details>
</div>"##,
    },
    PlanBlock {
        id: "breadcrumb",
        group: 5,
        title: "Breadcrumb",
        blurb: "A small trail that shows where the current page sits in the site.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:breadcrumb -->
<nav aria-label="Breadcrumb">
  <ol style="display:flex;gap:8px;list-style:none;padding:0;font-size:13px;">
    <li><a href="index.html">Home</a></li>
    <li aria-hidden="true">/</li>
    <li><a href="section.html">Section</a></li>
    <li aria-hidden="true">/</li>
    <li aria-current="page">This page</li>
  </ol>
</nav>"##,
    },
    PlanBlock {
        id: "pagination",
        group: 5,
        title: "Pagination",
        blurb: "Previous, next and page numbers for a list that runs over several pages.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:pagination -->
<nav aria-label="Pagination">
  <ul style="display:flex;gap:6px;list-style:none;padding:0;">
    <li><a href="?page=1" aria-label="Previous page">&larr; Previous</a></li>
    <li><a href="?page=1">1</a></li>
    <li><a href="?page=2" aria-current="page">2</a></li>
    <li><a href="?page=3">3</a></li>
    <li><a href="?page=3" aria-label="Next page">Next &rarr;</a></li>
  </ul>
</nav>"##,
    },
    PlanBlock {
        id: "alert",
        group: 5,
        title: "Notice",
        blurb: "A calm inline message that draws attention to something important.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:alert -->
<div role="status" style="padding:12px 16px;border:1px solid #b6d4ef;background:#eef6fd;border-radius:8px;color:#1f3b57;">
  A short notice for the visitor, such as a saved change or a small warning.
</div>"##,
    },
    PlanBlock {
        id: "badge",
        group: 5,
        title: "Badge",
        blurb: "A tiny label for a status, a category or a count.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:badge -->
<p>Status <span style="display:inline-block;padding:2px 8px;border-radius:999px;background:#e5f4ea;color:#23663a;font-size:12px;">Live</span></p>"##,
    },
    PlanBlock {
        id: "dialog",
        group: 5,
        title: "Modal dialog",
        blurb: "A dialog panel that can open over the page when an action needs focus.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:dialog -->
<dialog open style="max-width:420px;border:1px solid #c7cdd5;border-radius:10px;padding:20px;">
  <h2 style="margin:0 0 8px;">Dialog title</h2>
  <p style="margin:0 0 14px;">A short message or a small form belongs here.</p>
  <form method="dialog"><button>Close</button></form>
</dialog>"##,
    },
    PlanBlock {
        id: "gallery",
        group: 5,
        title: "Photo strip",
        blurb: "A horizontal gallery that can be swiped or scrolled.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:gallery -->
<div class="gallery" style="display:flex;gap:12px;overflow-x:auto;scroll-snap-type:x mandatory;padding-bottom:6px;">
  <div role="img" aria-label="Placeholder one" style="flex:0 0 220px;height:150px;border-radius:8px;scroll-snap-align:start;background:linear-gradient(135deg,#1f4e6b,#111827);"></div>
  <div role="img" aria-label="Placeholder two" style="flex:0 0 220px;height:150px;border-radius:8px;scroll-snap-align:start;background:linear-gradient(135deg,#3f5f4b,#15251b);"></div>
  <div role="img" aria-label="Placeholder three" style="flex:0 0 220px;height:150px;border-radius:8px;scroll-snap-align:start;background:linear-gradient(135deg,#5a4636,#241a12);"></div>
</div>"##,
    },
    PlanBlock {
        id: "sidebar-layout",
        group: 5,
        title: "Sidebar layout",
        blurb: "A wide main column with a narrower sidebar for links or facts.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:sidebar-layout -->
<div style="display:grid;grid-template-columns:minmax(0,2fr) minmax(200px,1fr);gap:24px;">
  <main>
    <h2>Main column</h2>
    <p>The longer story sits here, with room to breathe.</p>
  </main>
  <aside style="padding:16px;border:1px solid #d8dde4;border-radius:8px;background:#f7f9fb;">
    <h3 style="margin-top:0;">Sidebar</h3>
    <p>Links, facts or a short note.</p>
  </aside>
</div>"##,
    },
    PlanBlock {
        id: "feature-list",
        group: 5,
        title: "Feature list",
        blurb: "A row of short benefits, each with a bold title and one line.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:feature-list -->
<ul style="display:grid;grid-template-columns:repeat(auto-fit,minmax(200px,1fr));gap:12px;list-style:none;padding:0;">
  <li style="padding:14px;border:1px solid #d8dde4;border-radius:8px;"><strong>Fast</strong><br>Pages open without waiting.</li>
  <li style="padding:14px;border:1px solid #d8dde4;border-radius:8px;"><strong>Clear</strong><br>Every part has one job.</li>
  <li style="padding:14px;border:1px solid #d8dde4;border-radius:8px;"><strong>Kind</strong><br>Works with a keyboard and a screen reader.</li>
</ul>"##,
    },
    PlanBlock {
        id: "testimonial",
        group: 5,
        title: "Testimonial",
        blurb: "A customer's own words, set apart and credited.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:testimonial -->
<figure style="margin:0;padding:20px;border-left:3px solid #4b8fce;background:#f5f8fb;">
  <blockquote style="margin:0 0 10px;"><p>"A short quotation from a happy customer."</p></blockquote>
  <figcaption style="font-size:12px;color:#6b7280;">Name, role at Company</figcaption>
</figure>"##,
    },
    PlanBlock {
        id: "pricing",
        group: 5,
        title: "Pricing choices",
        blurb: "Two side-by-side plans with a short list of what each one includes.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:pricing -->
<div style="display:grid;grid-template-columns:repeat(auto-fit,minmax(200px,1fr));gap:16px;">
  <section style="padding:20px;border:1px solid #d8dde4;border-radius:10px;background:#fff;">
    <h3>Starter</h3><p style="font-size:26px;margin:6px 0;">Free</p>
    <ul><li>One page</li><li>Basic help</li></ul>
    <p><a href="#signup">Choose Starter</a></p>
  </section>
  <section style="padding:20px;border:1px solid #4b8fce;border-radius:10px;background:#f5f8fb;">
    <h3>Studio</h3><p style="font-size:26px;margin:6px 0;">$12</p>
    <ul><li>Ten pages</li><li>Priority help</li></ul>
    <p><a href="#signup">Choose Studio</a></p>
  </section>
</div>"##,
    },
    PlanBlock {
        id: "stats",
        group: 5,
        title: "Numbers strip",
        blurb: "Three big numbers with small labels to give a quick sense of scale.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:stats -->
<dl style="display:grid;grid-template-columns:repeat(auto-fit,minmax(140px,1fr));gap:16px;margin:0;text-align:center;">
  <div><dt style="font-size:12px;color:#6b7280;">Projects</dt><dd style="margin:0;font-size:30px;font-weight:bold;">128</dd></div>
  <div><dt style="font-size:12px;color:#6b7280;">Years</dt><dd style="margin:0;font-size:30px;font-weight:bold;">9</dd></div>
  <div><dt style="font-size:12px;color:#6b7280;">Clients</dt><dd style="margin:0;font-size:30px;font-weight:bold;">64</dd></div>
</dl>"##,
    },
    PlanBlock {
        id: "team",
        group: 5,
        title: "People row",
        blurb: "A small team list with a plain portrait placeholder and a role.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:team -->
<ul style="display:grid;grid-template-columns:repeat(auto-fit,minmax(170px,1fr));gap:16px;list-style:none;padding:0;">
  <li style="text-align:center;padding:16px;border:1px solid #d8dde4;border-radius:8px;">
    <div style="width:72px;height:72px;margin:0 auto 10px;border-radius:50%;background:linear-gradient(135deg,#1f4e6b,#111827);"></div>
    <strong>Alex Doe</strong><br><span style="font-size:12px;color:#6b7280;">Design</span>
  </li>
  <li style="text-align:center;padding:16px;border:1px solid #d8dde4;border-radius:8px;">
    <div style="width:72px;height:72px;margin:0 auto 10px;border-radius:50%;background:linear-gradient(135deg,#3f5f4b,#15251b);"></div>
    <strong>Sam Roe</strong><br><span style="font-size:12px;color:#6b7280;">Build</span>
  </li>
</ul>"##,
    },
    PlanBlock {
        id: "timeline",
        group: 5,
        title: "Timeline",
        blurb: "A vertical list of moments that shows how something changed over time.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:timeline -->
<ol style="list-style:none;padding:0;margin:0;border-left:2px solid #d8dde4;">
  <li style="margin:0 0 18px 18px;"><strong>2024</strong><br>A first release.</li>
  <li style="margin:0 0 18px 18px;"><strong>2025</strong><br>A bigger, calmer version.</li>
  <li style="margin:0 0 0 18px;"><strong>2026</strong><br>What comes next.</li>
</ol>"##,
    },
    PlanBlock {
        id: "cta",
        group: 5,
        title: "Call to action",
        blurb: "A closing panel with one clear invitation and one button.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:cta -->
<section style="padding:32px;border-radius:12px;background:linear-gradient(135deg,#1f4e6b,#111827);color:#f5f7fa;text-align:center;">
  <h2 style="margin:0 0 8px;">Ready to start?</h2>
  <p style="margin:0 0 18px;opacity:.85;">One short sentence that invites the visitor to act.</p>
  <a href="#contact" style="display:inline-block;padding:10px 20px;background:#fff;color:#1f4e6b;border-radius:6px;text-decoration:none;font-weight:bold;">Get in touch</a>
</section>"##,
    },
    PlanBlock {
        id: "cookie-notice",
        group: 5,
        title: "Cookie notice",
        blurb: "A small panel that asks the visitor to accept a few remembered choices.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:cookie-notice -->
<div role="region" aria-label="Cookie notice" style="padding:12px 16px;border:1px solid #c7cdd5;border-radius:10px;background:#fff;box-shadow:0 10px 30px rgba(0,0,0,.18);">
  <span style="font-size:13px;">This site uses a few cookies to remember your choices.</span>
  <button type="button" style="margin-left:12px;">That's fine</button>
</div>"##,
    },
    PlanBlock {
        id: "skip-link",
        group: 5,
        title: "Skip link",
        blurb: "The first thing a keyboard user can reach: a jump straight to the content.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:skip-link -->
<style>.skip-link { position: absolute; left: -9999px; top: 0; background: #1f4e6b; color: #fff; padding: 10px 14px; z-index: 50; }
.skip-link:focus { left: 8px; }</style>
<a class="skip-link" href="#main">Skip to content</a>"##,
    },
    PlanBlock {
        id: "back-to-top",
        group: 5,
        title: "Back to top",
        blurb: "A quiet link at the end of a long page that returns to the beginning.",
        place: Place::Body,
        snippet: r##"<!-- wc-block:back-to-top -->
<p style="text-align:right;"><a href="#top" style="display:inline-block;padding:8px 12px;border:1px solid #d8dde4;border-radius:6px;text-decoration:none;">Back to top &uarr;</a></p>"##,
    },
    // ------------------------------------------------------------- styling
    PlanBlock {
        id: "custom-properties",
        group: 6,
        title: "Colour variables",
        blurb: "Named colours, spacing and fonts kept in one place for the whole site.",
        place: Place::Style,
        snippet: r##"<style>
/* wc-block:custom-properties */
:root {
  --ink: #1f2328;
  --paper: #ffffff;
  --muted: #5b6470;
  --accent: #4b8fce;
  --space: 1rem;
}
</style>"##,
    },
    PlanBlock {
        id: "base-reset",
        group: 6,
        title: "Base reset",
        blurb: "Predictable sizing and media that never spills out of its column.",
        place: Place::Style,
        snippet: r##"<style>
/* wc-block:base-reset */
*, *::before, *::after { box-sizing: border-box; }
body { margin: 0; font-family: system-ui, -apple-system, "Segoe UI", sans-serif; line-height: 1.6; color: #1f2328; background: #ffffff; }
img, video, canvas, svg { max-width: 100%; height: auto; }
</style>"##,
    },
    PlanBlock {
        id: "container",
        group: 6,
        title: "Page container",
        blurb: "A comfortable maximum width with equal side margins.",
        place: Place::Style,
        snippet: r##"<style>
/* wc-block:container */
.container {
  width: min(100% - 2rem, 70rem);
  margin-inline: auto;
}
</style>"##,
    },
    PlanBlock {
        id: "media-query",
        group: 6,
        title: "Phone breakpoint",
        blurb: "A rule that lets a wide layout fold into one column on a small screen.",
        place: Place::Style,
        snippet: r##"<style>
/* wc-block:media-query */
@media (max-width: 720px) {
  .columns, .grid { grid-template-columns: 1fr !important; }
  .site-header { flex-wrap: wrap; gap: 10px; }
}
</style>"##,
    },
    PlanBlock {
        id: "dark-mode",
        group: 6,
        title: "Dark mode",
        blurb: "Respects the visitor's system setting with a calm dark palette.",
        place: Place::Style,
        snippet: r##"<style>
/* wc-block:dark-mode */
@media (prefers-color-scheme: dark) {
  :root { color-scheme: dark; }
  body { background: #14171b; color: #e6e9ee; }
  a { color: #9ec5e8; }
}
</style>"##,
    },
    PlanBlock {
        id: "print",
        group: 6,
        title: "Print styles",
        blurb: "Hides navigation and keeps the words legible on paper.",
        place: Place::Style,
        snippet: r##"<style>
/* wc-block:print */
@media print {
  nav, .site-header, .site-footer, .gallery { display: none !important; }
  body { background: #fff; color: #000; font-size: 12pt; }
  a { color: #000; text-decoration: underline; }
}
</style>"##,
    },
    PlanBlock {
        id: "keyframes",
        group: 6,
        title: "Fade-up animation",
        blurb: "A gentle entrance for a panel, with motion turned off for those who ask.",
        place: Place::Style,
        snippet: r##"<style>
/* wc-block:keyframes */
@keyframes fade-up {
  from { opacity: 0; transform: translateY(10px); }
  to { opacity: 1; transform: translateY(0); }
}
.fade-up { animation: fade-up .5s ease both; }
@media (prefers-reduced-motion: reduce) {
  .fade-up { animation: none; }
}
</style>"##,
    },
    PlanBlock {
        id: "hover-motion",
        group: 6,
        title: "Link & button motion",
        blurb: "Small, quick hover changes that make controls feel alive.",
        place: Place::Style,
        snippet: r##"<style>
/* wc-block:hover-motion */
a, button { transition: color .18s ease, background-color .18s ease, border-color .18s ease; }
a:hover { color: #2b6da3; }
button:hover { background: #eef4fa; }
</style>"##,
    },
    PlanBlock {
        id: "sticky-header",
        group: 6,
        title: "Sticky header",
        blurb: "Keeps the site header in view while the page scrolls beneath it.",
        place: Place::Style,
        snippet: r##"<style>
/* wc-block:sticky-header */
.site-header {
  position: sticky;
  top: 0;
  z-index: 20;
  background: rgba(255, 255, 255, .94);
  backdrop-filter: blur(8px);
}
</style>"##,
    },
    PlanBlock {
        id: "open-graph",
        group: 6,
        title: "Sharing card",
        blurb: "The title, description and image shown when the page is shared.",
        place: Place::Head,
        snippet: r##"<!-- wc-block:open-graph -->
<meta property="og:title" content="Page title">
<meta property="og:description" content="A short description for the sharing card.">
<meta property="og:type" content="website">
<meta property="og:image" content="share.png">"##,
    },
    PlanBlock {
        id: "json-ld",
        group: 6,
        title: "Search engine facts",
        blurb: "Structured data that tells search engines what the page is about.",
        place: Place::Head,
        snippet: r##"<!-- wc-block:json-ld -->
<script type="application/ld+json">
{
  "@context": "https://schema.org",
  "@type": "WebSite",
  "name": "Site name",
  "url": "https://example.com/"
}
</script>"##,
    },
    PlanBlock {
        id: "canonical",
        group: 6,
        title: "Canonical & robots",
        blurb: "Names the preferred address for the page and how it may be indexed.",
        place: Place::Head,
        snippet: r##"<!-- wc-block:canonical -->
<link rel="canonical" href="https://example.com/">
<meta name="robots" content="index, follow">"##,
    },
    PlanBlock {
        id: "focus-visible",
        group: 6,
        title: "Visible focus",
        blurb: "A clear outline for keyboard users without a permanent ring on every click.",
        place: Place::Style,
        snippet: r##"<style>
/* wc-block:focus-visible */
:focus-visible { outline: 3px solid #4b8fce; outline-offset: 2px; }
</style>"##,
    },
    PlanBlock {
        id: "fluid-type",
        group: 6,
        title: "Fluid type",
        blurb: "Headings that grow smoothly with the window instead of jumping at breakpoints.",
        place: Place::Style,
        snippet: r##"<style>
/* wc-block:fluid-type */
h1 { font-size: clamp(1.8rem, 1.2rem + 2.5vw, 3.4rem); line-height: 1.1; }
h2 { font-size: clamp(1.3rem, 1.1rem + 1vw, 2rem); }
</style>"##,
    },
    PlanBlock {
        id: "aspect-ratio",
        group: 6,
        title: "Media frame",
        blurb: "Holds pictures and video at a steady shape so the page never jumps while loading.",
        place: Place::Style,
        snippet: r##"<style>
/* wc-block:aspect-ratio */
.media-frame { aspect-ratio: 16 / 9; width: 100%; overflow: hidden; border-radius: 8px; background: #14171b; }
.media-frame > img, .media-frame > video { width: 100%; height: 100%; object-fit: cover; }
</style>"##,
    },
    PlanBlock {
        id: "visually-hidden",
        group: 6,
        title: "Screen-reader text",
        blurb: "Hides a label from sight but keeps it available to assistive technology.",
        place: Place::Style,
        snippet: r##"<style>
/* wc-block:visually-hidden */
.visually-hidden { position: absolute; width: 1px; height: 1px; padding: 0; margin: -1px; overflow: hidden; clip: rect(0 0 0 0); white-space: nowrap; border: 0; }
</style>"##,
    },
    PlanBlock {
        id: "smooth-scroll",
        group: 6,
        title: "Smooth scrolling",
        blurb: "Gentle in-page jumps, turned off for visitors who prefer less motion.",
        place: Place::Style,
        snippet: r##"<style>
/* wc-block:smooth-scroll */
html { scroll-behavior: smooth; }
@media (prefers-reduced-motion: reduce) { html { scroll-behavior: auto; } }
</style>"##,
    },
];

pub fn block(id: &str) -> Option<&'static PlanBlock> {
    BLOCKS.iter().find(|b| b.id == id)
}

/// A tiny invisible sign that a part has already been placed. It is the same
/// for HTML comments and CSS comments, so one scan covers both.
pub fn marker(id: &str) -> String {
    format!("wc-block:{id}")
}

/// Whether the page already holds this part.
pub fn present(html: &str, id: &str) -> bool {
    if id == "page-shell" {
        let lower = html.to_ascii_lowercase();
        return lower.contains("<!doctype") && lower.contains("<html") && lower.contains("<body");
    }
    html.contains(&marker(id))
}

/// The set of parts present in a document, computed once per frame.
pub fn present_set(html: &str) -> HashSet<&'static str> {
    BLOCKS
        .iter()
        .filter(|b| present(html, b.id))
        .map(|b| b.id)
        .collect()
}

/// The first part that is not on the page yet, skipping the shell because a
/// half-built page cannot accept a second frame.
pub fn next_missing(html: &str) -> Option<&'static PlanBlock> {
    BLOCKS
        .iter()
        .find(|b| b.place != Place::Doc && !present(html, b.id))
}

pub fn group_progress(present: &HashSet<&'static str>, group: usize) -> (usize, usize) {
    let mut done = 0;
    let mut total = 0;
    for block in BLOCKS.iter().filter(|b| b.group == group) {
        total += 1;
        if present.contains(block.id) {
            done += 1;
        }
    }
    (done, total)
}

/// A complete, self-contained page that holds every catalogue part. It is the
/// "test template": if a part is described wrongly, it shows up here first.
pub fn build_test_page() -> String {
    let mut head = String::new();
    for group in 0..GROUPS.len() {
        for block in BLOCKS.iter().filter(|b| b.group == group) {
            if matches!(block.place, Place::Head | Place::Style) {
                head.push_str(block.snippet);
                head.push('\n');
            }
        }
    }

    let mut body = String::new();
    for (group_index, group) in GROUPS.iter().enumerate() {
        let mut section = String::new();
        for block in BLOCKS
            .iter()
            .filter(|b| b.group == group_index && b.place == Place::Body)
        {
            section.push_str(&format!(
                "<div class=\"plan-item\"><p class=\"plan-label\">{}</p>\n{}\n</div>\n",
                block.title, block.snippet
            ));
        }
        if section.is_empty() {
            continue;
        }
        body.push_str(&format!(
            "<section class=\"plan-group\">\n<h2>{}</h2>\n<p class=\"plan-hint\">{}</p>\n{}</section>\n",
            group.title, group.hint, section
        ));
    }

    format!(
        r##"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Build Plan - Test Page</title>
<style>
  body {{ margin: 0; background: #eef1f4; color: #1f2328; font-family: system-ui, -apple-system, "Segoe UI", sans-serif; line-height: 1.6; }}
  .plan-intro {{ padding: 38px 6vw 8px; }}
  .plan-intro h1 {{ margin: 0 0 8px; font-size: 30px; }}
  .plan-intro p {{ margin: 0; max-width: 70ch; color: #4b5563; }}
  .plan-group {{ margin: 0 6vw 26px; padding: 18px 20px 8px; background: #fff; border: 1px solid #d8dde4; border-radius: 10px; }}
  .plan-group > h2 {{ margin: 0 0 2px; font-size: 20px; }}
  .plan-hint {{ margin: 0 0 14px; color: #6b7280; font-size: 13px; }}
  .plan-item {{ margin: 0 0 14px; padding: 12px 14px; border: 1px dashed #cfd5dc; border-radius: 8px; }}
  .plan-label {{ margin: 0 0 8px; font-size: 10px; letter-spacing: .14em; text-transform: uppercase; color: #7b8492; }}
  .site-header {{ display: flex; justify-content: space-between; align-items: center; gap: 16px; padding: 16px 6vw; border-bottom: 1px solid #d8dde4; background: #fff; }}
  .site-header nav a, .site-nav a {{ margin-right: 14px; color: #1f4e6b; }}
  .site-footer {{ padding: 18px 6vw; border-top: 1px solid #d8dde4; background: #fff; color: #5b6470; }}
  a {{ color: #2b6da3; }}
</style>
{head}
</head>
<body>
<div class="plan-intro">
  <h1>Build Plan - Test Page</h1>
  <p>This page is generated by WebCraft. Every part in the plan appears below in a dashed frame, so each one can be seen, clicked and checked. The markers are invisible in the browser; the editor uses them to remember what has been added.</p>
</div>
{body}
</body>
</html>
"##
    )
}

#[derive(Clone)]
pub struct AuditRow {
    pub id: &'static str,
    pub title: &'static str,
    pub group: &'static str,
    pub present: bool,
}

pub struct Report {
    pub source: String,
    pub rows: Vec<AuditRow>,
    pub done: usize,
    pub total: usize,
    /// Parser notes for the page or test template that was checked.
    pub parse_errors: Vec<String>,
    /// Pieces whose own markup did not parse cleanly on its own.
    pub snippet_errors: Vec<String>,
}

impl Report {
    pub fn complete(&self) -> bool {
        self.done == self.total && self.parse_errors.is_empty() && self.snippet_errors.is_empty()
    }

    pub fn missing_titles(&self) -> Vec<&'static str> {
        self.rows
            .iter()
            .filter(|r| !r.present)
            .map(|r| r.title)
            .collect()
    }
}

pub fn audit(html: &str, source: impl Into<String>) -> Report {
    let rows: Vec<AuditRow> = BLOCKS
        .iter()
        .map(|b| AuditRow {
            id: b.id,
            title: b.title,
            group: GROUPS.get(b.group).map(|g| g.title).unwrap_or("Other"),
            present: present(html, b.id),
        })
        .collect();
    let done = rows.iter().filter(|r| r.present).count();
    let total = rows.len();
    let (_, errors) = dw_engine::api_dom(html);
    let parse_errors = errors
        .into_iter()
        .take(8)
        .map(|(line, note)| format!("line {}: {}", line + 1, note))
        .collect();
    Report {
        source: source.into(),
        rows,
        done,
        total,
        parse_errors,
        snippet_errors: Vec::new(),
    }
}

/// Build the test template and check both the whole page and each piece on its
/// own. This is the check the person can run from the Build Plan window; the
/// unit tests run exactly the same function so a passing window means a passing
/// test suite.
pub fn self_test() -> Report {
    let page = build_test_page();
    let mut report = audit(&page, "Built-in test template");
    for block in BLOCKS.iter() {
        if block.place == Place::Doc {
            continue;
        }
        let doc = match block.place {
            Place::Head | Place::Style => format!(
                "<!DOCTYPE html><html><head>{}</head><body></body></html>",
                block.snippet
            ),
            _ => format!(
                "<!DOCTYPE html><html><head></head><body>{}</body></html>",
                block.snippet
            ),
        };
        let (_, errors) = dw_engine::api_dom(&doc);
        if let Some((line, note)) = errors.into_iter().next() {
            report
                .snippet_errors
                .push(format!("{} (line {}): {}", block.title, line + 1, note));
        }
        if !present(&page, block.id) {
            report
                .snippet_errors
                .push(format!("{} is missing from the test page", block.title));
        }
    }
    report
}

// ---------------------------------------------------------------------------
// The screen
// ---------------------------------------------------------------------------

impl App {
    pub fn open_build_plan(&mut self) {
        self.plan_report = None;
        self.dialog = crate::Dialog::BuildPlan;
    }

    /// Add one catalogue part at the right end of the open HTML page.
    pub fn insert_plan_block(&mut self, id: &str) {
        let Some(block) = block(id) else { return };
        if block.place == Place::Doc {
            self.create_document("plan-page", "Website Build Plan", 0);
            self.toast("New page created with the page shell");
            return;
        }
        if self
            .tabs
            .get(self.active)
            .map(|t| t.kind != 0)
            .unwrap_or(true)
        {
            self.toast("Open an HTML page before adding a part");
            return;
        }
        let html = self.html_text();
        let head_wanted = matches!(block.place, Place::Head | Place::Style);
        // A fresh parse keeps the node index correct even when a very large
        // document is still waiting for its deferred reload.
        let (fresh, _) = dw_engine::api_dom(&html);
        let mut target = fresh.iter().position(|n| {
            n.kind == 0
                && n.tag
                    .eq_ignore_ascii_case(if head_wanted { "head" } else { "body" })
        });
        let mut snippet = block.snippet.to_string();
        if target.is_none() {
            // A page without a head can still accept one; a page without a
            // body gets the block wrapped so it stays valid markup.
            if head_wanted {
                if let Some(root) = fresh
                    .iter()
                    .position(|n| n.kind == 0 && n.tag.eq_ignore_ascii_case("html"))
                {
                    snippet = format!("<head>\n{}\n</head>", snippet);
                    target = Some(root);
                }
            } else if let Some(root) = fresh
                .iter()
                .position(|n| n.kind == 0 && n.tag.eq_ignore_ascii_case("html"))
            {
                snippet = format!("<body>\n{}\n</body>", snippet);
                target = Some(root);
            }
        }
        let Some(target) = target else {
            self.toast("This document has no page shell; add the Page shell part first");
            return;
        };
        let next = dw_engine::api_insert_html(&html, target, &snippet, true);
        self.set_html(next);
        self.plan_report = None;
        self.toast(format!("Added {}", block.title));
    }

    /// Add the first part that the open page is still missing.
    pub fn add_next_plan_block(&mut self) {
        let html = self.html_text();
        match next_missing(&html) {
            Some(block) => {
                let id = block.id;
                self.insert_plan_block(id);
            }
            None => self.toast("Every part is already on this page"),
        }
    }

    /// Add every missing part from one group. The person asked to tackle the
    /// site one part at a time; this is the deliberate "fill in this chapter"
    /// shortcut for a group they already understand.
    pub fn add_plan_group(&mut self, group: usize) {
        let html = self.html_text();
        let mut added = 0;
        for block in BLOCKS
            .iter()
            .filter(|b| b.group == group && b.place != Place::Doc)
        {
            if !present(&self.html_text(), block.id) {
                self.insert_plan_block(block.id);
                added += 1;
            }
        }
        if added == 0 {
            self.toast("This group is already complete");
        } else {
            self.toast(format!("Added {added} part(s)"));
        }
        let _ = html;
    }

    pub fn create_plan_test_page(&mut self) {
        let html = build_test_page();
        let path = Self::unique_path(&self.root, "build-plan-test.html");
        if std::fs::write(&path, &html).is_err() {
            self.toast("Could not write the test page");
            return;
        }
        self.scan_files();
        self.open_path(path.clone());
        self.push_recent(&path);
        self.screen = crate::Screen::Editor;
        self.plan_report = Some(audit(&self.html_text(), "Build Plan test page"));
        let report = self.plan_report.as_ref().unwrap();
        self.toast(format!(
            "Test page created - {} of {} parts found",
            report.done, report.total
        ));
    }

    pub fn check_plan_page(&mut self) {
        if self
            .tabs
            .get(self.active)
            .map(|t| t.kind != 0)
            .unwrap_or(true)
        {
            self.toast("Open an HTML page to check it");
            return;
        }
        let name = self
            .tabs
            .get(self.active)
            .map(|t| t.name.clone())
            .unwrap_or_else(|| "This page".into());
        self.plan_report = Some(audit(&self.html_text(), name));
        let report = self.plan_report.as_ref().unwrap();
        if report.complete() {
            self.toast("Every part is present and the markup parses cleanly");
        } else {
            self.toast(format!(
                "{} of {} parts found; {} missing",
                report.done,
                report.total,
                report.total - report.done
            ));
        }
    }

    pub fn run_plan_self_test(&mut self) {
        let report = self_test();
        let ok = report.complete();
        self.plan_report = Some(report);
        if ok {
            self.toast("Self-test passed: every part is present and every snippet parses");
        } else {
            self.toast("Self-test found something to fix");
        }
    }

    pub fn dlg_build_plan(&mut self, ctx: &Context) {
        let mut open = true;
        let html = self.html_text();
        let present = present_set(&html);
        let total = BLOCKS.len();
        let done = present.len();
        let filter = self.plan_filter.trim().to_lowercase();
        let only_missing = self.plan_only_missing;

        // One action per frame; inserting changes the document, and letting
        // several inserts race inside one paint would lose an edit.
        let mut add: Option<&'static str> = None;
        let mut add_group: Option<usize> = None;
        let mut add_next = false;
        let mut test_page = false;
        let mut self_test = false;
        let mut check_page = false;

        egui::Window::new("Build Plan")
            .collapsible(false)
            .resizable(true)
            .default_size(Vec2::new(790.0, 640.0))
            .min_size(Vec2::new(560.0, 420.0))
            .open(&mut open)
            .frame(theme::dialog_frame(ctx).inner_margin(Margin::same(0)))
            .show(ctx, |ui| {
                // Heading band -------------------------------------------------
                let band = egui::Rect::from_min_size(
                    ui.cursor().min,
                    Vec2::new(ui.available_width(), 72.0),
                );
                ui.allocate_rect(band, Sense::hover());
                theme::vgrad(
                    ui.painter(),
                    band,
                    Color32::from_rgb(0x3d, 0x40, 0x46),
                    Color32::from_rgb(0x2f, 0x31, 0x36),
                );
                ui.painter().text(
                    egui::Pos2::new(band.left() + 16.0, band.top() + 20.0),
                    Align2::LEFT_CENTER,
                    "Website Build Plan",
                    FontId::proportional(17.0),
                    theme::TEXT,
                );
                ui.painter().text(
                    egui::Pos2::new(band.left() + 16.0, band.top() + 42.0),
                    Align2::LEFT_CENTER,
                    "Every kind of part a site can be made from. Add them one at a time.",
                    FontId::proportional(10.5),
                    theme::TEXT_DIM,
                );
                ui.painter().text(
                    egui::Pos2::new(band.right() - 16.0, band.center().y),
                    Align2::RIGHT_CENTER,
                    format!("{done} / {total}"),
                    FontId::proportional(15.0),
                    if done == total { OK_GREEN } else { theme::TEXT },
                );

                ui.add_space(10.0);
                // Progress + quick actions -----------------------------------
                ui.horizontal(|ui| {
                    ui.add_space(14.0);
                    let bar = egui::ProgressBar::new(done as f32 / total.max(1) as f32)
                        .desired_width(260.0)
                        .text(format!("{done} of {total} parts on this page"));
                    ui.add(bar);
                    ui.add_space(8.0);
                    if let Some(next) = next_missing(&html) {
                        let label = format!("Add next: {}", next.title);
                        if ui
                            .add(
                                egui::Button::new(RichText::new(label).size(10.5))
                                    .stroke(Stroke::new(1.0, theme::TEXT)),
                            )
                            .on_hover_text("Add the first part this page is still missing")
                            .clicked()
                        {
                            add_next = true;
                        }
                    } else if done == total {
                        ui.label(
                            RichText::new("All parts present")
                                .size(10.0)
                                .color(OK_GREEN),
                        );
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(14.0);
                        if ui
                            .add(egui::Button::new(
                                RichText::new("Check this page").size(10.0),
                            ))
                            .on_hover_text("List what this page still lacks and parse its markup")
                            .clicked()
                        {
                            check_page = true;
                        }
                        if ui
                            .add(egui::Button::new(RichText::new("Run self-test").size(10.0)))
                            .on_hover_text(
                                "Build the test template in memory and verify every part",
                            )
                            .clicked()
                        {
                            self_test = true;
                        }
                        if ui
                            .add(egui::Button::new(
                                RichText::new("Make test page").size(10.0),
                            ))
                            .on_hover_text("Write a test page containing every part and open it")
                            .clicked()
                        {
                            test_page = true;
                        }
                    });
                });
                ui.add_space(8.0);

                // Filter row --------------------------------------------------
                ui.horizontal(|ui| {
                    ui.add_space(14.0);
                    ui.label(RichText::new("Find").size(9.5).color(theme::TEXT_DIM));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.plan_filter)
                            .desired_width(190.0)
                            .hint_text("a part, a group..."),
                    );
                    if ui
                        .checkbox(
                            &mut self.plan_only_missing,
                            RichText::new("Only missing").size(9.5),
                        )
                        .changed()
                    {
                        // The checkbox writes straight into the field; nothing
                        // else to do until the next frame.
                    }
                    if !self.plan_filter.is_empty() && ui.small_button("Clear").clicked() {
                        self.plan_filter.clear();
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(14.0);
                        ui.label(
                            RichText::new("Progress is saved in the page itself")
                                .size(9.0)
                                .color(theme::TEXT_FAINT),
                        );
                    });
                });
                ui.add_space(4.0);
                ui.separator();

                // Report ------------------------------------------------------
                if let Some(report) = &self.plan_report {
                    let ok = report.complete();
                    let (tone, headline) = if ok {
                        (
                            OK_GREEN,
                            format!(
                                "Passed - {} of {} parts verified",
                                report.done, report.total
                            ),
                        )
                    } else {
                        (
                            WARN_AMBER,
                            format!(
                                "{} of {} parts found in {}",
                                report.done, report.total, report.source
                            ),
                        )
                    };
                    egui::Frame::NONE
                        .fill(Color32::from_rgb(0x26, 0x28, 0x2d))
                        .stroke(Stroke::new(1.0, Color32::from_rgb(0x3a, 0x3e, 0x45)))
                        .inner_margin(Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(if ok { "OK" } else { "!" })
                                        .size(10.0)
                                        .color(tone),
                                );
                                ui.label(RichText::new(headline).size(10.0).color(theme::TEXT));
                            });
                            if !report.parse_errors.is_empty() {
                                ui.label(
                                    RichText::new(format!(
                                        "Markup notes: {}",
                                        report.parse_errors.join(" | ")
                                    ))
                                    .size(9.0)
                                    .color(ERR_RED),
                                );
                            }
                            if !report.snippet_errors.is_empty() {
                                for note in report.snippet_errors.iter().take(4) {
                                    ui.label(RichText::new(note).size(9.0).color(ERR_RED));
                                }
                            }
                            let missing = report.missing_titles();
                            if !missing.is_empty() {
                                let names = missing
                                    .iter()
                                    .take(10)
                                    .copied()
                                    .collect::<Vec<_>>()
                                    .join(", ");
                                let more = if missing.len() > 10 {
                                    format!(" and {} more", missing.len() - 10)
                                } else {
                                    String::new()
                                };
                                ui.label(
                                    RichText::new(format!("Missing: {names}{more}"))
                                        .size(9.0)
                                        .color(theme::TEXT_DIM),
                                );
                            }
                        });
                    ui.add_space(6.0);
                }

                // Catalogue ---------------------------------------------------
                let list_h = (ui.available_height() - 6.0).max(180.0);
                ScrollArea::vertical()
                    .id_salt("build_plan_scroll")
                    .max_height(list_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.add_space(4.0);
                        for (group_index, group) in GROUPS.iter().enumerate() {
                            let (g_done, g_total) = group_progress(&present, group_index);
                            let mut visible = 0usize;
                            let mut rows = Vec::new();
                            for block in BLOCKS.iter().filter(|b| b.group == group_index) {
                                let is_present = present.contains(block.id);
                                if only_missing && is_present {
                                    continue;
                                }
                                if !filter.is_empty() {
                                    let hay =
                                        format!("{} {} {}", block.title, block.blurb, group.title)
                                            .to_lowercase();
                                    if !hay.contains(&filter) {
                                        continue;
                                    }
                                }
                                rows.push((block, is_present));
                                visible += 1;
                            }
                            if visible == 0 && !filter.is_empty() {
                                continue;
                            }

                            ui.add_space(10.0);
                            ui.horizontal(|ui| {
                                ui.add_space(14.0);
                                ui.label(
                                    RichText::new(group.title)
                                        .size(11.5)
                                        .strong()
                                        .color(theme::TEXT),
                                );
                                ui.label(
                                    RichText::new(format!("{g_done}/{g_total}"))
                                        .size(9.5)
                                        .color(if g_done == g_total {
                                            OK_GREEN
                                        } else {
                                            theme::TEXT_DIM
                                        }),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.add_space(14.0);
                                    if g_done < g_total {
                                        if ui
                                            .small_button(
                                                RichText::new("Add missing in group").size(9.0),
                                            )
                                            .clicked()
                                        {
                                            add_group = Some(group_index);
                                        }
                                    }
                                });
                            });
                            ui.label(
                                RichText::new(group.hint)
                                    .size(9.0)
                                    .color(theme::TEXT_FAINT)
                                    .italics(),
                            );
                            ui.add_space(4.0);

                            for (block, is_present) in rows {
                                let row = egui::Rect::from_min_size(
                                    ui.cursor().min,
                                    Vec2::new(ui.available_width(), 44.0),
                                );
                                let response = ui.allocate_rect(row, Sense::hover());
                                if response.hovered() {
                                    ui.painter().rect_filled(
                                        row,
                                        0,
                                        Color32::from_rgba_unmultiplied(255, 255, 255, 8),
                                    );
                                }
                                ui.painter().circle_filled(
                                    egui::Pos2::new(row.left() + 24.0, row.center().y),
                                    4.0,
                                    if is_present {
                                        OK_GREEN
                                    } else {
                                        theme::TEXT_FAINT
                                    },
                                );
                                ui.painter().text(
                                    egui::Pos2::new(row.left() + 38.0, row.center().y - 8.0),
                                    Align2::LEFT_CENTER,
                                    block.title,
                                    FontId::proportional(10.5),
                                    theme::TEXT,
                                );
                                ui.painter().text(
                                    egui::Pos2::new(row.left() + 38.0, row.center().y + 8.0),
                                    Align2::LEFT_CENTER,
                                    block.blurb,
                                    FontId::proportional(9.0),
                                    theme::TEXT_DIM,
                                );
                                let button = egui::Rect::from_center_size(
                                    egui::Pos2::new(row.right() - 46.0, row.center().y),
                                    Vec2::new(64.0, 22.0),
                                );
                                let label = if is_present { "Added" } else { "Add" };
                                let resp =
                                    ui.put(
                                        button,
                                        egui::Button::new(RichText::new(label).size(9.5).color(
                                            if is_present { OK_GREEN } else { theme::TEXT },
                                        )),
                                    );
                                if resp.clicked() && !is_present {
                                    add = Some(block.id);
                                }
                                if is_present {
                                    resp.on_hover_text("This part is already in the page");
                                } else {
                                    resp.on_hover_text("Add this part to the end of the page");
                                }
                            }
                            ui.add_space(4.0);
                        }
                        ui.add_space(18.0);
                    });
            });

        if add_next {
            self.add_next_plan_block();
        } else if let Some(id) = add {
            self.insert_plan_block(id);
        } else if let Some(group) = add_group {
            self.add_plan_group(group);
        } else if test_page {
            self.create_plan_test_page();
        } else if self_test {
            self.run_plan_self_test();
        } else if check_page {
            self.check_plan_page();
        }

        if !open {
            self.dialog = crate::Dialog::None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_block_has_a_unique_id_and_a_group() {
        let mut seen = HashSet::new();
        for block in BLOCKS {
            assert!(seen.insert(block.id), "duplicate block id: {}", block.id);
            assert!(
                block.group < GROUPS.len(),
                "{} points at a missing group",
                block.id
            );
            assert!(!block.title.trim().is_empty());
            assert!(!block.blurb.trim().is_empty());
        }
    }

    #[test]
    fn every_inserted_block_carries_its_marker() {
        for block in BLOCKS.iter().filter(|b| b.place != Place::Doc) {
            assert!(
                block.snippet.contains(&marker(block.id)),
                "{} has no resumable marker",
                block.id
            );
        }
    }

    #[test]
    fn page_shell_is_recognised_without_a_marker() {
        let shell = "<!DOCTYPE html><html lang=\"en\"><head></head><body></body></html>";
        assert!(present(shell, "page-shell"));
        assert!(!present("<p>loose fragment</p>", "page-shell"));
    }

    #[test]
    fn test_page_holds_every_part() {
        let page = build_test_page();
        for block in BLOCKS {
            assert!(
                present(&page, block.id),
                "test page is missing {}",
                block.id
            );
        }
    }

    #[test]
    fn self_test_passes_and_reports_a_full_plan() {
        let report = self_test();
        assert_eq!(report.done, report.total);
        assert!(report.parse_errors.is_empty(), "{:?}", report.parse_errors);
        assert!(
            report.snippet_errors.is_empty(),
            "{:?}",
            report.snippet_errors
        );
        assert!(report.complete());
    }

    #[test]
    fn audit_reports_what_is_missing() {
        let report = audit("<p>nothing yet</p>", "empty page");
        assert_eq!(report.done, 0);
        assert!(!report.complete());
        assert!(report.missing_titles().contains(&"Site header"));
    }

    #[test]
    fn next_missing_prefers_visible_parts() {
        let page = build_test_page();
        assert!(next_missing(&page).is_none());
        let first = next_missing("<p>blank</p>").expect("a first part");
        assert_ne!(first.place, Place::Doc);
    }

    #[test]
    fn head_and_body_parts_land_in_the_right_element() {
        let html = "<!DOCTYPE html><html><head><title>Sample</title></head><body><p>Hello</p></body></html>";
        let (dom, _) = dw_engine::api_dom(html);
        let head = dom
            .iter()
            .position(|n| n.kind == 0 && n.tag.eq_ignore_ascii_case("head"))
            .expect("a head");
        let body = dom
            .iter()
            .position(|n| n.kind == 0 && n.tag.eq_ignore_ascii_case("body"))
            .expect("a body");

        let meta = block("viewport").expect("viewport");
        let with_meta = dw_engine::api_insert_html(html, head, meta.snippet, true);
        assert!(present(&with_meta, "viewport"));
        assert!(with_meta.find(meta.snippet).unwrap() < with_meta.find("</head>").unwrap());

        let para = block("paragraph").expect("paragraph");
        let with_para = dw_engine::api_insert_html(html, body, para.snippet, true);
        assert!(present(&with_para, "paragraph"));
        assert!(with_para.find(para.snippet).unwrap() < with_para.find("</body>").unwrap());
    }
}
