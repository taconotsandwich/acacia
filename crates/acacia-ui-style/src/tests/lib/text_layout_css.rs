use crate::{CssDropReason, parse_stylesheet_with_diagnostics};

#[test]
fn font_face_rules_parse_and_incomplete_rules_are_dropped() {
    let css = r#"
        @font-face {
            font-family: "DisplayFace";
            src: local("LocalFallback"), url("fonts/display-bold.ttf") format("truetype");
            font-weight: bold;
            font-style: italic;
        }
        @font-face {
            font-family: "MissingSrc";
        }
    "#;
    let (sheet, diagnostics) = parse_stylesheet_with_diagnostics(css);
    assert_eq!(sheet.font_faces.len(), 1);
    let face = &sheet.font_faces[0];
    assert_eq!(face.family, "DisplayFace");
    assert_eq!(face.src, "fonts/display-bold.ttf");
    assert_eq!(face.weight, 700);
    assert_eq!(face.style, FontStyle::Italic);
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].reason, CssDropReason::UnsupportedAtRule);
}

#[test]
fn direction_defaults_to_ltr_and_resolves_logical_text_align_start_end() {
    let sheet = parse_stylesheet(
        r#"
        .rtl { direction: rtl; }
        .start { text-align: start; }
        .end { text-align: end; }
        "#,
    )
    .unwrap();
    let sheets = [sheet];

    let default_dom = TestDom::single("div");
    let default_style = resolve_style(&default_dom, 0, None, &sheets);
    assert_eq!(default_style.direction, Direction::Ltr);
    assert_eq!(default_style.text_align_spec, TextAlignSpec::Start);
    assert_eq!(default_style.text_align, TextAlign::Left);

    let mut builder = TestDom::multi();
    let parent = builder.add_node("div", None, &["end"], None);
    let rtl_child = builder.add_node("div", None, &["rtl"], Some(parent));
    let start_in_rtl = builder.add_node("div", None, &["rtl", "start"], None);
    let dom = builder.build();

    let parent_style = resolve_style(&dom, parent, None, &sheets);
    assert_eq!(parent_style.direction, Direction::Ltr);
    assert_eq!(parent_style.text_align, TextAlign::Right);

    let child_style = resolve_style(&dom, rtl_child, Some(&parent_style), &sheets);
    assert_eq!(child_style.direction, Direction::Rtl);
    assert_eq!(child_style.text_align_spec, TextAlignSpec::End);
    assert_eq!(child_style.text_align, TextAlign::Left);

    let start_rtl = resolve_style(&dom, start_in_rtl, None, &sheets);
    assert_eq!(start_rtl.direction, Direction::Rtl);
    assert_eq!(start_rtl.text_align, TextAlign::Right);
}

#[test]
fn unicode_bidi_and_ua_bdi_bdo_and_all_unset() {
    let sheet = parse_stylesheet(
        r#"
        .parent { direction: rtl; unicode-bidi: isolate-override; }
        .reset { all: unset; }
        "#,
    )
    .unwrap();
    let sheets = [sheet];

    let bdi_dom = TestDom::single("bdi");
    assert_eq!(resolve_style(&bdi_dom, 0, None, &sheets).unicode_bidi, UnicodeBidi::Isolate);

    let bdo_dom = TestDom::single("bdo");
    assert_eq!(
        resolve_style(&bdo_dom, 0, None, &sheets).unicode_bidi,
        UnicodeBidi::BidiOverride
    );

    let mut builder = TestDom::multi();
    let parent = builder.add_node("div", None, &["parent"], None);
    let reset = builder.add_node("div", None, &["parent", "reset"], Some(parent));
    let dom = builder.build();
    let reset_style = resolve_style(&dom, reset, None, &sheets);
    assert_eq!(reset_style.direction, Direction::Rtl);
    assert_eq!(reset_style.unicode_bidi, UnicodeBidi::IsolateOverride);
}

#[test]
fn box_text_decoration_propagates_with_ancestor_color_and_stops_at_atomic_or_out_of_flow() {
    let sheet = parse_stylesheet(
        r#"
        .under { color: #ff0000; text-decoration: underline solid; }
        .blue { color: #0000ff; }
        .none { text-decoration: none; color: #00ff00; }
        .strike { text-decoration: line-through #112233; }
        .inline_block { display: inline-block; }
        .floated { float: left; }
        .abs { position: absolute; }
        "#,
    )
    .unwrap();
    let sheets = [sheet];

    let mut builder = TestDom::multi();
    let root = builder.add_node("div", None, &["under"], None);
    let blue_span = builder.add_node("span", None, &["blue"], Some(root));
    let none_span = builder.add_node("span", None, &["none"], Some(root));
    let strike_span = builder.add_node("span", None, &["strike"], Some(root));
    let ib_span = builder.add_node("span", None, &["inline_block"], Some(root));
    let fl_span = builder.add_node("span", None, &["floated"], Some(root));
    let abs_span = builder.add_node("span", None, &["abs"], Some(root));
    let dom = builder.build();

    let root_style = resolve_style(&dom, root, None, &sheets);
    assert!(root_style.text_decoration_line.underline);

    let blue_style = resolve_style(&dom, blue_span, Some(&root_style), &sheets);
    assert!(blue_style.text_decoration_line.underline);
    assert_eq!(
        blue_style.text_decoration_color,
        ColorOrCurrent::Color(acacia_core::Color::RED)
    );

    let none_style = resolve_style(&dom, none_span, Some(&root_style), &sheets);
    assert!(none_style.text_decoration_line.underline);
    assert_eq!(
        none_style.text_decoration_color,
        ColorOrCurrent::Color(acacia_core::Color::RED)
    );

    let strike_style = resolve_style(&dom, strike_span, Some(&root_style), &sheets);
    assert!(strike_style.text_decoration_line.underline);
    assert!(strike_style.text_decoration_line.line_through);

    for isolated in [ib_span, fl_span, abs_span] {
        let isolated_style = resolve_style(&dom, isolated, Some(&root_style), &sheets);
        assert!(isolated_style.text_decoration_line.is_none());
    }
}
