use crate::{StrokeLinecap, StrokeLinejoin, SvgPaint};

#[test]
fn svg_stroke_linecap_and_linejoin_use_web_initials_and_inherit() {
    let svg_dom = TestDom::single("svg");
    let svg_style = resolve_style(&svg_dom, 0, None, &[]);
    assert_eq!(svg_style.stroke_linecap, StrokeLinecap::Butt);
    assert_eq!(svg_style.stroke_linejoin, StrokeLinejoin::Miter);

    let mut builder = TestDom::multi();
    let svg = builder.add_node("svg", None, &[], None);
    let shape = builder.add_node("circle", None, &[], Some(svg));
    let dom = builder.build();
    let sheet = parse_stylesheet("svg { stroke-linecap: round; stroke-linejoin: bevel; }").unwrap();

    let parent_style = resolve_style(&dom, svg, None, std::slice::from_ref(&sheet));
    assert_eq!(parent_style.stroke_linecap, StrokeLinecap::Round);
    assert_eq!(parent_style.stroke_linejoin, StrokeLinejoin::Bevel);

    let child_style = resolve_style(&dom, shape, Some(&parent_style), &[sheet]);
    assert_eq!(child_style.stroke_linecap, StrokeLinecap::Round);
    assert_eq!(child_style.stroke_linejoin, StrokeLinejoin::Bevel);
}

#[test]
fn svg_presentation_attributes_sit_at_author_level_below_every_css_rule() {
    let mut builder = TestDom::multi();
    let svg = builder.add_node("svg", None, &[], None);
    let rect = builder.add_node("rect", None, &[], Some(svg));
    let div = builder.add_node("div", None, &[], None);
    let mut dom = builder.build();

    let set_attrs = |dom: &mut TestDom, idx: u32| {
        dom.nodes[idx as usize].attributes = vec![
            ("fill".to_owned(), "#00ff00".to_owned()),
            ("stroke-linecap".to_owned(), "round".to_owned()),
            ("stroke-linejoin".to_owned(), "bevel".to_owned()),
        ];
    };
    set_attrs(&mut dom, rect);
    set_attrs(&mut dom, div);

    // Without author CSS, presentation attributes apply to SVG elements (and
    // override inherited values), while HTML elements ignore them.
    let svg_style = resolve_style(&dom, svg, None, &[]);
    let rect_style = resolve_style(&dom, rect, Some(&svg_style), &[]);
    assert_eq!(
        rect_style.fill,
        SvgPaint::Color(acacia_core::Color::new(0.0, 1.0, 0.0, 1.0))
    );
    assert_eq!(rect_style.stroke_linecap, StrokeLinecap::Round);
    assert_eq!(rect_style.stroke_linejoin, StrokeLinejoin::Bevel);

    let div_style = resolve_style(&dom, div, None, &[]);
    assert_eq!(div_style.fill, SvgPaint::Color(acacia_core::Color::BLACK));
    assert_eq!(div_style.stroke_linecap, StrokeLinecap::Butt);
    assert_eq!(div_style.stroke_linejoin, StrokeLinejoin::Miter);

    // Even a universal `*` author selector (specificity 0) beats SVG
    // presentation attributes.
    let universal = parse_stylesheet(
        "* { fill: #ff0000; stroke-linecap: square; stroke-linejoin: round; }",
    )
    .unwrap();
    let overridden = resolve_style(&dom, rect, Some(&svg_style), &[universal]);
    assert_eq!(
        overridden.fill,
        SvgPaint::Color(acacia_core::Color::new(1.0, 0.0, 0.0, 1.0))
    );
    assert_eq!(overridden.stroke_linecap, StrokeLinecap::Square);
    assert_eq!(overridden.stroke_linejoin, StrokeLinejoin::Round);

    // `!important` inside a presentation attribute is rejected per SVG rules.
    dom.nodes[rect as usize].attributes = vec![("fill".to_owned(), "#00ff00 !important".to_owned())];
    let rejected = resolve_style(&dom, rect, Some(&svg_style), &[]);
    assert_eq!(rejected.fill, SvgPaint::Color(acacia_core::Color::BLACK));
}
