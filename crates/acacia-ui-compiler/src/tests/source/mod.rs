use crate::authored_element_is_void;
mod composition;

use super::{UiSourceNodeKind, UiSourceRange, parse_ui_source};

#[test]
fn builds_the_authored_tree_with_parents_and_children() {
    let source = parse_ui_source("<html><body><div id=\"main\"><span>hi</span></div></body></html>");
    let body = source.body();
    let div = source.element_by_tag("div").expect("the div is parsed");
    let span = source.element_by_tag("span").expect("the span is parsed");

    assert_eq!(source.node(div).unwrap().parent, Some(body));
    assert_eq!(source.node(span).unwrap().parent, Some(div));
    assert_eq!(source.node(div).unwrap().children, vec![span]);
    let text = source.node(span).unwrap().children[0];
    assert_eq!(source.node(text).unwrap().text(), Some("hi"));
}

#[test]
fn records_the_line_each_node_was_authored_on() {
    let markup = "<html>\n  <body>\n    <div>\n      <span>hi</span>\n    </div>\n  </body>\n</html>\n";
    let source = parse_ui_source(markup);

    let div = source.element_by_tag("div").expect("the div is parsed");
    let span = source.element_by_tag("span").expect("the span is parsed");
    assert_eq!(source.node(div).unwrap().line, 3);
    assert_eq!(source.node(span).unwrap().line, 4);
}

#[test]
fn an_element_covers_the_lines_from_its_opening_tag_to_its_closing_one() {
    let markup = concat!(
        "<html>\n<body>\n<div class=\"card\">\n",
        "<span>hi</span>\n<img src=\"a.png\">\n",
        "</div>\n</body>\n</html>\n"
    );
    let source = parse_ui_source(markup);

    let div = source.element_by_tag("div").expect("the div is parsed");
    let span = source.element_by_tag("span").expect("the span is parsed");
    let image = source.element_by_tag("img").expect("the image is parsed");
    assert_eq!(
        source.range(div),
        Some(UiSourceRange::new(3, 6)),
        "an element covers everything it holds, not the line it opened on"
    );
    assert_eq!(source.range(span), Some(UiSourceRange::line(4)));
    assert_eq!(
        source.range(image),
        Some(UiSourceRange::line(5)),
        "a void element closes where it opened"
    );
}

#[test]
fn the_tags_the_engine_calls_void_are_the_tags_its_parse_closes() {
    for tag in ["img", "input", "link", "br"] {
        let source = parse_ui_source(&format!("<html><body><{tag}><span>after</span></body></html>"));
        let element = source.element_by_tag(tag).expect("the element is parsed");
        let span = source.element_by_tag("span").expect("the span is parsed");

        assert!(
            authored_element_is_void(tag),
            "<{tag}> is written without a closing tag"
        );
        assert!(
            source.node(element).unwrap().children.is_empty(),
            "<{tag}> holds nothing"
        );
        assert_eq!(
            source.node(span).unwrap().parent,
            source.node(element).unwrap().parent,
            "what follows <{tag}> is its sibling, not its child"
        );
    }

    for tag in ["div", "label", "slot"] {
        let source = parse_ui_source(&format!("<html><body><{tag}><span>inside</span></{tag}></body></html>"));
        let element = source.element_by_tag(tag).expect("the element is parsed");
        let span = source.element_by_tag("span").expect("the span is parsed");

        assert!(!authored_element_is_void(tag), "<{tag}> is written with a closing tag");
        assert_eq!(
            source.node(span).unwrap().parent,
            Some(element),
            "<{tag}> holds what was written inside it"
        );
    }
}

#[test]
fn a_run_of_text_covers_the_lines_it_was_written_across() {
    let source = parse_ui_source("<html>\n<body>\n<p>one\ntwo\nthree</p>\n</body>\n</html>\n");

    let paragraph = source.element_by_tag("p").expect("the paragraph is parsed");
    let text = source.node(paragraph).unwrap().children[0];
    assert_eq!(source.range(text), Some(UiSourceRange::new(3, 5)));
}

#[test]
fn keeps_attributes_in_source_order() {
    let source = parse_ui_source(r#"<div class="a b" id="main" acacia-bind-text="score"></div>"#);
    let div = source.element_by_tag("div").expect("the div is parsed");
    let names: Vec<&str> = source
        .node(div)
        .unwrap()
        .element()
        .unwrap()
        .attributes
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();

    assert_eq!(names, ["class", "id", "acacia-bind-text"]);
    assert_eq!(source.attribute(div, "class"), Some("a b"));
}

#[test]
fn collects_stylesheet_links_only() {
    let source = parse_ui_source(concat!(
        "<html><head>",
        "<link rel=\"stylesheet\" href=\"theme.css\">",
        "<link rel=\"icon\" href=\"favicon.png\">",
        "<link rel=\"stylesheet\" href=\"\">",
        "<link rel=\"stylesheet\" href=\"hud.css\">",
        "</head><body></body></html>"
    ));

    assert_eq!(source.stylesheet_links(), vec!["theme.css", "hud.css"]);
}

#[test]
fn direct_text_reads_text_children_only() {
    let source = parse_ui_source("<html><body><p>one<span>two</span>three</p></body></html>");
    let p = source.element_by_tag("p").expect("the paragraph is parsed");

    assert_eq!(source.direct_text(p).as_deref(), Some("onethree"));
    let span = source.element_by_tag("span").expect("the span is parsed");
    assert_eq!(source.direct_text(span).as_deref(), Some("two"));
}

#[test]
fn markup_without_a_body_still_has_one() {
    // The HTML parser implies the document structure, so every authored
    // fragment compiles from the same root.
    let source = parse_ui_source("<div>fragment</div>");
    let body = source.body();

    assert!(matches!(
        &source.node(body).unwrap().kind,
        UiSourceNodeKind::Element(element) if element.tag == "body"
    ));
    assert!(source.element_by_tag("div").is_some());
}

#[test]
fn unclosed_elements_are_recovered_into_a_tree() {
    let source = parse_ui_source("<div><span>unclosed");
    let div = source.element_by_tag("div").expect("the div is parsed");
    let span = source.element_by_tag("span").expect("the span is parsed");

    assert_eq!(source.node(span).unwrap().parent, Some(div));
    assert_eq!(source.direct_text(span).as_deref(), Some("unclosed"));
}

#[test]
fn stray_closing_tags_do_not_end_the_document() {
    let source = parse_ui_source("<div>text</div></div></div>");
    let div = source.element_by_tag("div").expect("the div is parsed");

    assert_eq!(source.direct_text(div).as_deref(), Some("text"));
}

#[test]
fn nested_unclosed_inline_elements_keep_their_nesting() {
    let source = parse_ui_source("<div><p><b>bold<i>italic");
    let paragraph = source.element_by_tag("p").expect("the paragraph is parsed");
    let bold = source.element_by_tag("b").expect("the bold run is parsed");
    let italic = source.element_by_tag("i").expect("the italic run is parsed");

    assert_eq!(source.node(bold).unwrap().parent, Some(paragraph));
    assert_eq!(source.node(italic).unwrap().parent, Some(bold));
}

#[test]
fn template_fragment_preserves_table_row_and_cell_contents() {
    let source = parse_ui_source(concat!(
        "<template name=\"row\"><tr acacia-item-key=\"$key\">",
        "<td acacia-bind-text=\"$item.label\"></td></tr></template>",
    ));
    let template = source.element_by_tag("template").expect("template is parsed");
    let tr = source.element_by_tag("tr").expect("tr inside template is kept");
    let td = source.element_by_tag("td").expect("td inside tr is kept");

    assert_eq!(source.node(tr).unwrap().parent, Some(template));
    assert_eq!(source.node(td).unwrap().parent, Some(tr));
}

#[test]
fn html_foster_parenting_places_content_before_the_table() {
    let source = parse_ui_source(concat!(
        "<div>before<table>one&amp;<tbody><span>outside</span>",
        "two<tr>three<i>italic</i>four<td>cell</td></tr></tbody>",
        "</table>after</div>",
    ));
    let div = source.element_by_tag("div").unwrap();
    let table = source.element_by_tag("table").unwrap();
    let span = source.element_by_tag("span").unwrap();
    let italic = source.element_by_tag("i").unwrap();
    let children = &source.node(div).unwrap().children;

    assert_eq!(children.len(), 7);
    assert_eq!(source.node(children[0]).unwrap().text(), Some("beforeone&"));
    assert_eq!(children[1], span);
    assert_eq!(source.node(children[2]).unwrap().text(), Some("twothree"));
    assert_eq!(children[3], italic);
    assert_eq!(source.node(children[4]).unwrap().text(), Some("four"));
    assert_eq!(children[5], table);
    assert_eq!(source.node(children[6]).unwrap().text(), Some("after"));
    assert_eq!(source.node(span).unwrap().parent, Some(div));
    assert_eq!(source.node(italic).unwrap().parent, Some(div));
    assert_eq!(
        source.direct_text(source.element_by_tag("td").unwrap()).as_deref(),
        Some("cell")
    );
}
