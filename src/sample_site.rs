//! Sample site text embedded in the program.
//!
//! The welcome screen writes these two strings into the person's Documents
//! folder the first time the app runs. Keeping them here means the crate needs
//! no separate .html/.css files beside the executable.

pub const SAMPLE_HTML: &str = r####"<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.0 Transitional//EN" "http://www.w3.org/TR/xhtml1/DTD/xhtml1-transitional.dtd">
<html xmlns="http://www.w3.org/1999/xhtml">
<head>
<meta http-equiv="Content-Type" content="text/html; charset=utf-8" />
<title>Northlight Field Journal</title>
<link href="screen.css" rel="stylesheet" type="text/css" />
<style type="text/css">
<!--
body {
	margin: 0px;
	padding: 0px;
	background-color: #3B3C2D;
}
div.Table_01 {
	position: relative;
	top: -8px;
	width: 1000px;
	height: 1100px;
	margin-right: auto;
	margin-left: auto;
	background-color: #384030;
}
div.wallx201_ {
	position: absolute;
	left: 0px;
	top: 0px;
	width: 10px;
	height: 1090px;
	background-color: #56603F;
}
div.logo_ {
	position: absolute;
	left: 10px;
	top: 0px;
	width: 395px;
	height: 142px;
	background-color: #181B12;
	overflow: hidden;
}
div.empty2x0head201_ {
	position: absolute;
	left: 405px;
	top: 0px;
	width: 372px;
	height: 142px;
	background-color: #181B12;
}
div.empty2x0head202_ {
	position: absolute;
	left: 777px;
	top: 0px;
	width: 223px;
	height: 142px;
	background-color: #181B12;
	border-top: 38px solid #B8B0A8;
}
div.empty2x0nav201_ {
	position: absolute;
	left: 10px;
	top: 142px;
	width: 980px;
	height: 38px;
	background-color: #B8B0A8;
}
-->
</style>
</head>
<body>
<div class="Table_01">
  <div class="wallx201_"></div>
  <div class="logo_">
    <h1 class="wordmark"><span>NORTH</span><br /><span>LIGHT</span></h1>
    <p class="tagline">field notes from the quiet edge &mdash; est. 2019</p>
  </div>
  <div class="empty2x0head201_">
    <p class="headline">A field guide to the northern shore</p>
    <p class="subline">notes, maps &amp; photographs from the long trail</p>
  </div>
  <div class="empty2x0head202_">
    <span class="field-tag">JOURNAL 04</span>
  </div>
  <div class="empty2x0nav201_">
    <a href="#">Home</a>
    <a href="#">Journal</a>
    <a href="#">Field Notes</a>
    <a href="#">Projects</a>
    <a href="#">About</a>
  </div>
  <div class="hero">
    <div class="hero-copy">
      <p class="kicker">TRAIL 7 // NORTH COAST</p>
      <h2>Walk slow.<br />Look closer.</h2>
      <p class="lede">A working notebook of shoreline walks, small discoveries and the people who keep the trail open.</p>
      <a class="btn" href="#">Read the journal</a>
    </div>
    <div class="hero-panel">
      <div class="panel-head">TRAIL STATUS</div>
      <ul class="status-list">
        <li><span>Visibility</span><b>clear</b></li>
        <li><span>Tide</span><b>low</b></li>
        <li><span>Wind</span><b class="warn">rising</b></li>
        <li><span>Morale</span><b>high</b></li>
      </ul>
    </div>
    <div class="orbit watermark"></div>
  </div>
  <div class="notes">
    <div class="section-head">
      <h3>From the notebook</h3>
      <a href="#">All entries</a>
    </div>
    <div class="notes-body">
      <div class="note-grid">
        <article class="note-card warm">
          <span class="num">01 / TIDE LINE</span>
          <h4>The hour before low water</h4>
          <p>Rock pools open like small rooms. Every colour is a little louder in the shallows.</p>
          <span>6 min read</span>
        </article>
        <article class="note-card">
          <span class="num">02 / WEATHER</span>
          <h4>Reading the west sky</h4>
          <p>A flat horizon usually means the wind is about to turn. The gulls know it first.</p>
          <span>4 min read</span>
        </article>
        <article class="note-card">
          <span class="num">03 / PEOPLE</span>
          <h4>The keeper of the boardwalk</h4>
          <p>Every spring, one volunteer replaces the same eleven planks. He has done it for years.</p>
          <span>8 min read</span>
        </article>
      </div>
      <table class="trail-table">
        <thead>
          <tr><th>Segment</th><th>State</th></tr>
        </thead>
        <tbody>
          <tr><td>Harbour path</td><td>open</td></tr>
          <tr><td>Dune boardwalk</td><td>open</td></tr>
          <tr><td>North bluff</td><td>soft</td></tr>
          <tr><td>Lighthouse steps</td><td>closed</td></tr>
        </tbody>
      </table>
    </div>
  </div>
  <div class="closing">
    <div class="closing-row">
      <div>
        <p class="quote">&ldquo;The coast keeps its own hours. We only borrow them.&rdquo;</p>
        <p class="byline">MARGARET ELLIS &mdash; LIGHTHOUSE KEEPER, 1962</p>
      </div>
      <div class="closing-meta">
        <span>TRAIL 7</span>
        <span>54.2&deg; N</span>
        <span>NORTH COAST</span>
      </div>
    </div>
  </div>
  <div class="footer">
    <span>NORTHLIGHT</span>
    <span>Made by hand. No trackers.</span>
  </div>
</div>
</body>
</html>
"####;

pub const SAMPLE_CSS: &str = r####"@charset "utf-8";
/* northlight field journal - presentation layer */

html {
	color-scheme: light;
}

* {
	box-sizing: border-box;
}

body {
	font-family: Verdana, Geneva, sans-serif;
	font-size: 12px;
	color: #D8D8C8;
}

.logo_ {
	border-bottom: 1px solid #2b2f22;
}

.wordmark {
	margin: 0;
	padding: 12px 0 0 22px;
	font-family: "Arial Black", Impact, sans-serif;
	font-size: 52px;
	line-height: 50px;
	letter-spacing: 1px;
	color: #E8A13C;
	text-shadow: 0 0 6px rgba(232, 161, 60, 0.55), 0 0 22px rgba(232, 161, 60, 0.22);
}

.wordmark .glyph-o {
	display: inline-block;
	width: 38px;
	height: 38px;
	margin: 0 2px;
	vertical-align: -3px;
}

.tagline {
	margin: 6px 0 0 24px;
	font-size: 9px;
	letter-spacing: 2px;
	text-transform: uppercase;
	color: #7f8a6c;
}

.headline {
	margin: 26px 24px 0;
	font-family: Georgia, "Times New Roman", serif;
	font-size: 24px;
	line-height: 1.2;
	color: #F0F0F0;
}

.subline {
	margin: 8px 24px 0;
	font-size: 10px;
	letter-spacing: 1.5px;
	text-transform: uppercase;
	color: #8f9a7d;
}

.field-tag {
	display: block;
	padding: 12px 14px;
	font-size: 9px;
	letter-spacing: 2px;
	color: #3c3a2c;
}

.empty2x0nav201_ {
	border-bottom: 1px solid #a29a92;
}

.empty2x0nav201_ a {
	display: inline-block;
	padding: 12px 18px;
	font-size: 10px;
	letter-spacing: 1px;
	text-transform: uppercase;
	text-decoration: none;
	color: #2b2b24;
}

.empty2x0nav201_ a:hover {
	background: #a9a198;
	color: #111;
}

.hero {
	position: absolute;
	left: 10px;
	top: 180px;
	width: 980px;
	height: 350px;
	padding: 54px 60px;
	overflow: hidden;
	background: linear-gradient(120deg, rgba(232, 161, 60, 0.06), rgba(56, 64, 48, 0) 55%);
}

.kicker {
	margin: 0 0 14px;
	font-size: 9px;
	letter-spacing: 3px;
	color: #8f9a7d;
}

.hero h2 {
	margin: 0 0 18px;
	font-family: Georgia, "Times New Roman", serif;
	font-size: 46px;
	font-weight: normal;
	line-height: 1.08;
	color: #E9E9D2;
}

.lede {
	max-width: 430px;
	margin: 0 0 26px;
	font-size: 12px;
	line-height: 1.9;
	color: #b9bba4;
}

.btn {
	display: inline-block;
	padding: 10px 22px;
	border: 1px solid #8f9a7d;
	font-size: 9px;
	letter-spacing: 2px;
	text-transform: uppercase;
	text-decoration: none;
	color: #E9E9D2;
}

.btn:hover {
	background: #E8A13C;
	border-color: #E8A13C;
	color: #12160d;
}

.hero-panel {
	position: absolute;
	right: 58px;
	top: 58px;
	width: 250px;
	border: 1px solid #4c513c;
	background: rgba(20, 24, 16, 0.35);
}

.panel-head {
	padding: 9px 12px;
	border-bottom: 1px solid #4c513c;
	font-size: 9px;
	letter-spacing: 2px;
	color: #aab094;
}

.status-list {
	margin: 0;
	padding: 8px 12px;
	list-style: none;
}

.status-list li {
	display: flex;
	justify-content: space-between;
	padding: 7px 0;
	border-bottom: 1px dotted #4c513c;
	font-size: 10px;
	color: #aab094;
}

.status-list li:last-child {
	border-bottom: 0;
}

.status-list b {
	font-weight: normal;
	color: #d8dcc4;
}

.status-list b.bad {
	color: #e8703a;
}

.status-list b.warn {
	color: #d8b45d;
}

.watermark {
	position: absolute;
	right: -40px;
	bottom: -60px;
	width: 520px;
	height: 520px;
	opacity: 0.05;
}

.footer {
	position: absolute;
	left: 10px;
	bottom: 0;
	width: 980px;
	height: 30px;
	display: flex;
	align-items: center;
	justify-content: space-between;
	padding: 0 20px;
	background: #2e3326;
	font-size: 9px;
	letter-spacing: 1px;
	color: #7f8a6c;
}

.closing {
	position: absolute;
	left: 10px;
	top: 970px;
	width: 980px;
	height: 100px;
	padding: 18px 60px 0;
	border-top: 1px solid #4c513c;
}

.closing-row {
	display: flex;
	align-items: flex-start;
	justify-content: space-between;
	gap: 40px;
}

.quote {
	max-width: 520px;
	margin: 0;
	font-family: Georgia, "Times New Roman", serif;
	font-size: 19px;
	line-height: 1.5;
	font-style: italic;
	color: #e4e2c8;
}

.byline {
	margin: 10px 0 0;
	font-size: 9px;
	letter-spacing: 2px;
	color: #8f9a7d;
}

.closing-meta {
	display: flex;
	flex-direction: column;
	gap: 8px;
	padding: 6px 0 0;
	font-size: 9px;
	letter-spacing: 2px;
	color: #7f8a6c;
	text-align: right;
}

.notes {
	position: absolute;
	left: 10px;
	top: 540px;
	width: 980px;
	height: 420px;
	padding: 30px 60px;
	overflow: hidden;
}

.section-head {
	display: flex;
	align-items: center;
	justify-content: space-between;
	padding-bottom: 14px;
	margin-bottom: 20px;
	border-bottom: 1px solid #4c513c;
}

.section-head h3 {
	margin: 0;
	font-size: 11px;
	font-weight: normal;
	letter-spacing: 3px;
	text-transform: uppercase;
	color: #d8dcc4;
}

.section-head a {
	font-size: 9px;
	letter-spacing: 2px;
	text-transform: uppercase;
	text-decoration: none;
	color: #E8A13C;
}

.notes-body {
	display: grid;
	grid-template-columns: 1.65fr 1fr;
	gap: 28px;
	align-items: start;
}

.note-grid {
	display: grid;
	grid-template-columns: 1fr 1fr;
	gap: 14px;
}

.note-card {
	display: flex;
	flex-direction: column;
	justify-content: space-between;
	min-height: 118px;
	padding: 14px;
	border: 1px solid #4c513c;
	border-radius: 3px;
	background: rgba(20, 24, 16, 0.35);
}

.note-card.warm {
	background: linear-gradient(145deg, rgba(232, 161, 60, 0.18), rgba(20, 24, 16, 0.15));
}

.note-card .num {
	font-size: 8px;
	letter-spacing: 2px;
	color: #d8b45d;
}

.note-card h4 {
	margin: 8px 0 6px;
	font-family: Georgia, "Times New Roman", serif;
	font-size: 15px;
	font-weight: normal;
	line-height: 1.25;
	color: #E9E9D2;
}

.note-card p {
	margin: 0 0 10px;
	font-size: 10px;
	line-height: 1.65;
	color: #aab094;
}

.note-card > span:last-child {
	font-size: 8px;
	letter-spacing: 1.5px;
	text-transform: uppercase;
	color: #7f8a6c;
}

.trail-table {
	width: 100%;
	border-collapse: collapse;
}

.trail-table th {
	padding: 0 0 8px;
	border-bottom: 1px solid #4c513c;
	font-size: 8px;
	font-weight: normal;
	letter-spacing: 2px;
	text-align: left;
	text-transform: uppercase;
	color: #7f8a6c;
}

.trail-table td {
	padding: 8px 0;
	border-bottom: 1px dotted #4c513c;
	font-size: 10px;
	color: #b9bba4;
}

.trail-table td:last-child {
	text-align: right;
	color: #d8b45d;
}

/* compass ring, drawn as a soft ornament */
.orbit {
	position: relative;
	display: inline-block;
	border-radius: 50%;
}

.orbit::before {
	content: "";
	position: absolute;
	inset: 0;
	border-radius: 50%;
	border: 2px solid #E8A13C;
	box-shadow: inset 0 0 0 18px transparent, inset 0 0 0 20px rgba(232, 161, 60, 0.35);
}

.orbit::after {
	content: "";
	position: absolute;
	left: 50%;
	top: 8%;
	width: 1px;
	height: 84%;
	background: linear-gradient(to bottom, transparent, #E8A13C 20%, #E8A13C 80%, transparent);
	transform: translateX(-50%) rotate(28deg);
}
"####;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_page_is_a_complete_document() {
        assert!(SAMPLE_HTML.starts_with("<!DOCTYPE html"));
        assert!(SAMPLE_HTML.trim_end().ends_with("</html>"));
        assert!(SAMPLE_HTML.contains("href=\"screen.css\""));
    }

    #[test]
    fn sample_stylesheet_keeps_its_charset_and_rules() {
        assert!(SAMPLE_CSS.starts_with("@charset \"utf-8\";"));
        assert!(SAMPLE_CSS.contains(".hero"));
        assert!(SAMPLE_CSS.contains(".trail-table"));
    }
}
