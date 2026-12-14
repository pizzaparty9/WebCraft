use dw_engine::{
    api_css_props, api_dom, api_find, api_select_at, api_set_attr, api_set_text,
    api_style_class_media, api_style_class_set,
};

#[test]
fn dom_preserves_nested_elements_and_byte_ranges() {
    let html = "<div>é<span id=\"item\">Hello</span></div>";
    let (nodes, errors) = api_dom(html);

    assert!(errors.is_empty(), "unexpected parse errors: {errors:?}");
    let div = nodes.iter().find(|node| node.tag == "div").unwrap();
    let span = nodes.iter().find(|node| node.tag == "span").unwrap();
    assert_eq!(span.parent, div.id as isize);
    assert_eq!(
        &html[span.start..span.end],
        "<span id=\"item\">Hello</span>"
    );
    assert_eq!(span.attrs[0].name, "id");
    assert_eq!(span.attrs[0].value, "item");
    assert_eq!(api_select_at(html, html.find("Hello").unwrap()), span.id);
}

#[test]
fn editing_text_escapes_markup_and_preserves_surrounding_source() {
    let html = "<div><p>Old</p><p>Keep</p></div>";
    let (nodes, _) = api_dom(html);
    let paragraph = nodes.iter().find(|node| node.tag == "p").unwrap();

    let edited = api_set_text(html, paragraph.id, "A < B & C");
    assert_eq!(edited, "<div><p>A &lt; B &amp; C</p><p>Keep</p></div>");
}

#[test]
fn editing_an_attribute_escapes_quotes_and_preserves_other_attributes() {
    let html = "<img src=\"old.png\" alt=\"old\">";
    let (nodes, _) = api_dom(html);
    let image = nodes.iter().find(|node| node.tag == "img").unwrap();

    let edited = api_set_attr(html, image.id, "alt", "A \"quote\"");
    assert_eq!(edited, "<img src=\"old.png\" alt=\"A &quot;quote&quot;\">");
}

#[test]
fn css_properties_include_later_overrides_for_matching_selectors() {
    let css = "p, .note { color: red; margin: 0; } .note { color: blue; }";

    assert_eq!(
        api_css_props(css, ".note"),
        vec![
            ("color".to_string(), "blue".to_string()),
            ("margin".to_string(), "0".to_string())
        ]
    );
}

#[test]
fn find_reports_byte_ranges_and_one_based_line_numbers() {
    let text = "é hello\nhello";

    assert_eq!(api_find(text, "hello", true), vec![(3, 8, 1), (9, 14, 2)]);
    assert!(api_find(text, "", true).is_empty());
}

#[test]
fn class_first_style_writes_a_clean_rule_instead_of_inline_css() {
    let html = "<html><head></head><body><div class=\"hero card\">Hi</div></body></html>";
    let (nodes, _) = api_dom(html);
    let hero = nodes
        .iter()
        .find(|node| {
            node.attrs
                .iter()
                .any(|a| a.name == "class" && a.value == "hero card")
        })
        .expect("the sample element parses");

    let edited = api_style_class_set(html, hero.id, "color", "#123456");
    assert!(edited.contains("<style data-webcraft=\"classes\">"));
    assert!(edited.contains(".hero {"));
    assert!(edited.contains("color: #123456;"));
    assert!(
        !edited.contains("style=\"color"),
        "no inline style is added"
    );
    // Byte spans around the element still point at the same source text.
    let (nodes_after, _) = api_dom(&edited);
    let again = nodes_after
        .iter()
        .find(|node| {
            node.attrs
                .iter()
                .any(|a| a.name == "class" && a.value == "hero card")
        })
        .unwrap();
    assert_eq!(
        &edited[again.start..again.end],
        "<div class=\"hero card\">Hi</div>"
    );
}

#[test]
fn classless_elements_fall_back_to_inline_styles() {
    let html = "<body><p>Text</p></body>";
    let (nodes, _) = api_dom(html);
    let p = nodes.iter().find(|node| node.tag == "p").unwrap();
    let edited = api_style_class_set(html, p.id, "margin", "0");
    assert_eq!(edited, "<body><p style=\"margin: 0;\">Text</p></body>");
}

#[test]
fn mobile_first_helpers_land_inside_a_media_query() {
    let html = "<html><head></head><body><section class=\"grid\">x</section></body></html>";
    let (nodes, _) = api_dom(html);
    let grid = nodes.iter().find(|node| node.tag == "section").unwrap();
    let edited = api_style_class_media(html, grid.id, "768px", "grid-template-columns", "1fr 1fr");
    assert!(edited.contains("@media (min-width: 768px)"));
    assert!(edited.contains(".grid {"));
    assert!(edited.contains("grid-template-columns: 1fr 1fr;"));
}

#[test]
fn jsp_and_coldfusion_blocks_stay_opaque() {
    let html = "<html><body><% if (x) { %><p>Shown</p><% } %><cfif a GT 1><cfset b = 2></cfif><h1>Real</h1></body></html>";
    let (nodes, errors) = api_dom(html);
    assert!(
        errors.is_empty(),
        "server tags must not be parse errors: {errors:?}"
    );
    assert!(nodes.iter().any(|node| node.tag == "#server"));
    assert!(nodes.iter().any(|node| node.tag == "p"));
    assert!(nodes.iter().any(|node| node.tag == "h1"));
    assert!(
        !nodes
            .iter()
            .any(|node| node.tag == "cfif" || node.tag == "cfset"),
        "ColdFusion tags never become HTML elements"
    );
}
