use dw_engine::{api_css_props, api_dom, api_find, api_select_at, api_set_attr, api_set_text};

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
