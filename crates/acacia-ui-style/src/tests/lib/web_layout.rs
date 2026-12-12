#[test]
fn replaced_elements_default_to_inline_display() {
    let mut builder = TestDom::multi();
    let body = builder.add_node("body", None, &[], None);
    let img = builder.add_node("img", None, &[], Some(body));
    let video = builder.add_node("video", None, &[], Some(body));
    let svg = builder.add_node("svg", None, &[], Some(body));
    let canvas = builder.add_node("canvas", None, &[], Some(body));
    let dom = builder.build();
    let body_style = resolve_style(&dom, body, None, &[]);

    for (tag, idx) in [("img", img), ("video", video), ("svg", svg), ("canvas", canvas)] {
        let style = resolve_style(&dom, idx, Some(&body_style), &[]);
        assert_eq!(style.display, Display::Inline, "{tag} defaults to display: inline");
    }
}

#[test]
fn text_decoration_does_not_propagate_into_inline_replaced_elements() {
    let mut builder = TestDom::multi();
    let u = builder.add_node("u", None, &[], None);
    let span = builder.add_node("span", None, &[], Some(u));
    let img = builder.add_node("img", None, &[], Some(u));
    let video = builder.add_node("video", None, &[], Some(u));
    let svg = builder.add_node("svg", None, &[], Some(u));
    let canvas = builder.add_node("canvas", None, &[], Some(u));
    let dom = builder.build();

    let u_style = resolve_style(&dom, u, None, &[]);
    assert!(u_style.text_decoration_line.underline);

    let span_style = resolve_style(&dom, span, Some(&u_style), &[]);
    assert!(
        span_style.text_decoration_line.underline,
        "non-replaced inline span inherits underline propagation"
    );

    for (tag, idx) in [("img", img), ("video", video), ("svg", svg), ("canvas", canvas)] {
        let style = resolve_style(&dom, idx, Some(&u_style), &[]);
        assert!(
            style.text_decoration_line.is_none(),
            "CSS Text Decoration 3 §3 stops propagation into inline replaced <{tag}>"
        );
    }
}
