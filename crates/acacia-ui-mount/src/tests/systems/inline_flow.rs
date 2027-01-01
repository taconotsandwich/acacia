#[test]
fn display_inline_on_div_and_inline_block_elements_participate_in_ifc() {
    let html = r#"
        <style>
            html, body { margin: 0; width: 400px; }
            #wrap { width: 300px; font-size: 16px; line-height: 20px; }
            .inline-div { display: inline; }
            .ib { display: inline-block; width: 40px; height: 20px; }
            .as-block { display: block; width: 60px; height: 20px; }
        </style>
        <body>
            <div id="wrap"><div id="d1" class="inline-div">Alpha</div> <div id="d2" class="inline-div">Beta</div></div>
            <div id="ibs"><div id="ib1" class="ib"></div><div id="ib2" class="ib"></div></div>
            <div id="blk-mix">Lead <span id="blk-span" class="as-block"></span></div>
        </body>
    "#;
    let (world, entity) = input_canvas(html, 400, 300);
    let state = canvas(&world, entity);

    let wrap = node_index(&world, entity, "#wrap");
    assert!(state.inline_layout.contexts.contains_key(&wrap));
    let r1 = state.layout_rect(&world, node_index(&world, entity, "#d1")).unwrap();
    let r2 = state.layout_rect(&world, node_index(&world, entity, "#d2")).unwrap();
    assert!((r1.y() - r2.y()).abs() < 1.0 && r2.x() > r1.x(), "r1={r1:?} r2={r2:?}");

    let ibs = node_index(&world, entity, "#ibs");
    assert!(state.inline_layout.contexts.contains_key(&ibs));
    let ib1 = state.layout_rect(&world, node_index(&world, entity, "#ib1")).unwrap();
    let ib2 = state.layout_rect(&world, node_index(&world, entity, "#ib2")).unwrap();
    assert!((ib1.y() - ib2.y()).abs() < 0.5 && (ib2.x() - (ib1.x() + ib1.width())).abs() < 0.5);

    let blk_span = state
        .layout_rect(&world, node_index(&world, entity, "#blk-span"))
        .unwrap();
    assert!(blk_span.y() >= 19.5, "span with display:block starts below line: {blk_span:?}");
}

#[test]
fn inline_horizontal_edges_and_box_decoration_break_slice_vs_clone() {
    let html = r#"
        <style>
            html, body { margin: 0; width: 400px; }
            #row { width: 320px; font-size: 16px; line-height: 20px; }
            #edge {
                margin-left: 10px;
                margin-right: 12px;
                border-width: 2px;
                border-style: solid;
                padding: 0 6px;
            }
            #slice-box { width: 90px; font-size: 16px; line-height: 20px; }
            #sliced { border-width: 3px; border-style: solid; padding: 0 5px; box-decoration-break: slice; }
            #clone-box { width: 105px; font-size: 16px; line-height: 20px; }
            #cloned {
                margin-left: 6px;
                border-width: 3px;
                border-style: solid;
                padding: 0 5px;
                box-decoration-break: clone;
            }
        </style>
        <body>
            <div id="row">A <span id="edge">B</span> <span id="after">C</span></div>
            <div id="slice-box"><span id="sliced">word1 word2</span></div>
            <div id="clone-box"><span id="cloned">word1 word2</span></div>
        </body>
    "#;
    let (world, entity) = input_canvas(html, 400, 300);
    let state = canvas(&world, entity);

    let edge_rect = state
        .layout_rect(&world, node_index(&world, entity, "#edge"))
        .unwrap();
    let after_rect = state
        .layout_rect(&world, node_index(&world, entity, "#after"))
        .unwrap();
    assert!(
        after_rect.x() >= edge_rect.x() + edge_rect.width() + 11.5,
        "after starts after edge margin-right: edge={edge_rect:?} after={after_rect:?}"
    );
    assert!(edge_rect.width() > 16.0, "border+padding widened edge box: {edge_rect:?}");

    let sliced = node_index(&world, entity, "#sliced");
    let sliced_frags = state.inline_layout.fragments(sliced);
    assert_eq!(sliced_frags.len(), 2, "sliced wrapped into 2 lines: {sliced_frags:?}");

    let cloned = node_index(&world, entity, "#cloned");
    let cloned_frags = state.inline_layout.fragments(cloned);
    assert_eq!(cloned_frags.len(), 2, "cloned wrapped into 2 lines: {cloned_frags:?}");
    // Fragment 0 has margin-left (6px) so fragment 0 starts further right than fragment 1 (cloned border+padding only).
    assert!(
        cloned_frags[0].x() >= 5.5 && cloned_frags[1].x() <= 0.5,
        "margin-left applies only to first fragment; border+padding clones on second: {cloned_frags:?}"
    );
}

#[test]
fn inline_pseudo_elements_and_br_wbr_behave_per_css() {
    let html = r#"
        <style>
            html, body { margin: 0; width: 400px; }
            #para { width: 300px; font-size: 16px; line-height: 20px; }
            #para::before { content: "Pre "; }
            #tag::after { content: "!"; }
            #wbr-box { width: 70px; font-size: 16px; line-height: 20px; }
            #br-trail { width: 200px; font-size: 16px; line-height: 20px; }
            #br-double { width: 200px; font-size: 16px; line-height: 20px; }
        </style>
        <body>
            <p id="para"><span id="tag">Body</span></p>
            <div id="br-trail">Line1<br></div>
            <div id="br-double">Line1<br><br>Line3</div>
            <div id="wbr-box">super<wbr>califragilistic</div>
        </body>
    "#;
    let (world, entity) = input_canvas(html, 400, 300);
    let state = canvas(&world, entity);

    let para = node_index(&world, entity, "#para");
    let tag = node_index(&world, entity, "#tag");
    assert!(state.generated.get(para, acacia_ui_style::PseudoElement::Before).is_none());
    assert!(state.generated.get(tag, acacia_ui_style::PseudoElement::After).is_none());
    assert!(state.shaped_text(&world, para).is_some());
    assert!(state.shaped_text(&world, tag).is_some());
    let tag_rect = state.layout_rect(&world, tag).unwrap();
    assert!(tag_rect.x() > 20.0, "para::before text shifted #tag right: {tag_rect:?}");

    let trail_h = state
        .layout_rect(&world, node_index(&world, entity, "#br-trail"))
        .unwrap()
        .height();
    let double_h = state
        .layout_rect(&world, node_index(&world, entity, "#br-double"))
        .unwrap()
        .height();
    assert!((trail_h - 20.0).abs() < 1.0, "trailing <br> adds no extra line: {trail_h}");
    assert!(double_h >= 58.0, "double <br> inserts blank line (3 lines): {double_h}");

    let wbr_box = node_index(&world, entity, "#wbr-box");
    let wbr_rect = state.layout_rect(&world, wbr_box).unwrap();
    assert!(wbr_rect.height() >= 39.0, "<wbr> allowed wrapping in narrow box: {wbr_rect:?}");
    let wbr_node = UIWorldViews::new(&world).tree(&state).children(wbr_box)[1];
    assert!(
        state.shaped_text(&world, wbr_node).is_none(),
        "<wbr> emits no visible glyph shapes"
    );
}

#[test]
fn a_br_inside_an_inline_box_breaks_a_line_as_tall_as_that_box_says() {
    let html = r#"
        <style>
            html, body { margin: 0; width: 400px; }
            #para { width: 300px; font-size: 16px; line-height: 20px; }
            #tall { line-height: 60px; }
            br { line-height: 4px; }
        </style>
        <body><div id="para">A<br><span id="tall"><br></span>B</div></body>
    "#;
    let (world, entity) = input_canvas(html, 400, 300);
    let state = canvas(&world, entity);

    let height = state
        .layout_rect(&world, node_index(&world, entity, "#para"))
        .unwrap()
        .height();
    assert!(
        (height - 100.0).abs() < 1.0,
        "lines of 20, 60 and 20: the blank line the span breaks takes the span's height, got {height}"
    );
}

#[test]
fn a_box_wraps_when_the_padding_of_the_span_around_it_does_not_fit() {
    let html = r#"
        <style>
            html, body { margin: 0; width: 400px; }
            #row { width: 300px; font-size: 16px; line-height: 20px; }
            #pad { padding: 0 20px; }
            #box { display: inline-block; width: 270px; height: 10px; }
        </style>
        <body><div id="row"><span id="lead">A</span><span id="pad"><span id="box"></span></span></div></body>
    "#;
    let (world, entity) = input_canvas(html, 400, 300);
    let state = canvas(&world, entity);

    let lead = state
        .layout_rect(&world, node_index(&world, entity, "#lead"))
        .unwrap();
    let boxed = state
        .layout_rect(&world, node_index(&world, entity, "#box"))
        .unwrap();
    assert!(
        lead.width() < 20.0,
        "the box alone fits after the lead, so only the padding can push it on: {lead:?}"
    );
    assert!(
        boxed.y() >= lead.y() + 19.5,
        "270 pixels of box and 40 of padding do not fit beside the lead: lead={lead:?} box={boxed:?}"
    );
}

#[test]
fn flex_baseline_and_inline_vertical_align_position_items_accurately() {
    let html = r#"
        <style>
            html, body { margin: 0; width: 500px; }
            #flex { display: flex; align-items: baseline; width: 400px; }
            #big { font-size: 32px; line-height: 40px; }
            #small { font-size: 14px; line-height: 20px; }
            #line { width: 400px; font-size: 16px; line-height: 20px; }
            .tall-box { display: inline-block; width: 20px; height: 40px; }
            #top-box { vertical-align: top; }
            #bottom-box { vertical-align: bottom; }
            #mid-box { height: 20px; vertical-align: middle; }
            #sup { font-size: 12px; line-height: 14px; vertical-align: super; }
            #sub { font-size: 12px; line-height: 14px; vertical-align: sub; }
        </style>
        <body>
            <div id="flex"><div id="big">Big</div><div id="small">Small</div></div>
            <div id="line">
                <span id="base-text">Base</span>
                <div id="top-box" class="tall-box"></div>
                <div id="bottom-box" class="tall-box"></div>
                <div id="mid-box" class="tall-box"></div>
                <span id="sup">2</span>
                <span id="sub">x</span>
            </div>
        </body>
    "#;
    let (world, entity) = input_canvas(html, 500, 400);
    let state = canvas(&world, entity);
    let views = UIWorldViews::new(&world);
    let view = views.tree(&state);

    let big_id = node_index(&world, entity, "#big");
    let small_id = node_index(&world, entity, "#small");
    let big_rect = state.layout_rect(&world, big_id).unwrap();
    let small_rect = state.layout_rect(&world, small_id).unwrap();
    assert!(
        small_rect.y() > big_rect.y() + 5.0,
        "small flex item shifted down to align baselines: big={big_rect:?} small={small_rect:?}"
    );
    // A text's lines sit in its own rect, the content area of its font.
    let baseline = |text: Entity| {
        state.layout_rect(&world, text).unwrap().y() + view.shaped_text(text).unwrap().lines[0].y
    };
    let big_line_y = baseline(view.children(big_id)[0]);
    let small_line_y = baseline(view.children(small_id)[0]);
    assert!(
        (big_line_y - small_line_y).abs() < 1.5,
        "flex align-items:baseline aligns actual text baselines: big={big_line_y} small={small_line_y}"
    );

    let line_rect = state
        .layout_rect(&world, node_index(&world, entity, "#line"))
        .unwrap();
    let top_rect = state
        .layout_rect(&world, node_index(&world, entity, "#top-box"))
        .unwrap();
    let bottom_rect = state
        .layout_rect(&world, node_index(&world, entity, "#bottom-box"))
        .unwrap();
    assert!((top_rect.y() - line_rect.y()).abs() < 0.5, "top-aligned box at line top: {top_rect:?}");
    assert!(
        ((bottom_rect.y() + bottom_rect.height()) - (line_rect.y() + line_rect.height())).abs() < 0.5,
        "bottom-aligned box at line bottom: bottom={bottom_rect:?} line={line_rect:?}"
    );
    let sup_node = node_index(&world, entity, "#sup");
    let sub_node = node_index(&world, entity, "#sub");
    let sup_text = view.children(sup_node)[0];
    let sub_text = view.children(sub_node)[0];
    let sup_rect = state.layout_rect(&world, sup_node).unwrap();
    let sub_rect = state.layout_rect(&world, sub_node).unwrap();
    let sup_base = sup_rect.y() + view.shaped_text(sup_text).unwrap().lines[0].y;
    let sub_base = sub_rect.y() + view.shaped_text(sub_text).unwrap().lines[0].y;
    assert!(
        sup_base < sub_base - 4.0,
        "super sits visibly higher than sub: sup_base={sup_base} sub_base={sub_base}"
    );
}

/// A `normal` line height is the first available font's ascent, descent and
/// line gap, each on whole device pixels as Chrome puts them: JetBrains
/// Mono's 20.4px ascent and 6px descent at 20px make a 26px line at one
/// device pixel per layout pixel and a 26.5px one at two.
#[test]
fn a_normal_line_height_is_the_first_fonts_ascent_descent_and_line_gap() {
    use acacia_text::FontMetrics;

    let html = r#"
        <style>
            html, body { margin: 0; width: 500px; }
            div { width: 400px; font-size: 20px; }
            #explicit { line-height: 30px; }
            #number { line-height: 2; }
            #percent { line-height: 150%; }
        </style>
        <body>
            <div id="normal">a</div>
            <div id="explicit">a</div>
            <div id="number">a</div>
            <div id="percent">a</div>
        </body>
    "#;
    for (scale, expected) in [(1.0_f32, 26.0), (2.0, 26.5)] {
        let (world, entity) = crate::test_support::systems::input_canvas_scaled(
            html,
            (500.0 * scale) as u32,
            (400.0 * scale) as u32,
            scale.into(),
        );
        let state = canvas(&world, entity);
        let height = |selector| {
            let node = node_index(&world, entity, selector);
            state.layout_rect(&world, node).unwrap().height()
        };

        let style = state.style(&world, node_index(&world, entity, "#normal"));
        let font = state
            .font_metrics
            .unit_metrics(&style.font_family, style.font_weight, style.font_style);
        let (Some(ascent), Some(descent), Some(line_gap)) = (font.ascent, font.descent, font.line_gap) else {
            panic!("the test font states its vertical metrics: {font:?}");
        };
        let on_device_pixels = |em: f32| (em * 20.0 * scale).round() / scale;

        let normal = height("#normal");
        assert_eq!(
            normal,
            on_device_pixels(ascent) + on_device_pixels(descent) + on_device_pixels(line_gap),
            "{scale}: each metric on whole device pixels; font={font:?}"
        );
        assert_eq!(normal, expected, "{scale}: font={font:?}");
        assert_ne!(
            normal,
            (ascent + descent + line_gap) * 20.0,
            "{scale}: not the font's own fractional sum"
        );
        assert_eq!(height("#explicit"), 30.0, "{scale}");
        assert_eq!(height("#number"), 40.0, "{scale}");
        assert_eq!(height("#percent"), 30.0, "{scale}");
    }
}

#[test]
fn css21_10_8_1_inline_boxes_align_against_the_box_they_are_in_by_its_font() {
    use acacia_text::FontMetrics;

    let html = r#"
        <style>
            html, body { margin: 0; width: 500px; }
            #line { width: 400px; font-size: 16px; line-height: 40px; }
            .super { vertical-align: super; }
            #top { vertical-align: text-top; font-size: 8px; line-height: 8px; }
        </style>
        <body>
            <div id="line"><span id="plain">a</span><span id="outer"
                class="super">b<span id="inner" class="super">c</span></span><span id="top">t</span></div>
        </body>
    "#;
    let (world, entity) = input_canvas(html, 500, 400);
    let state = canvas(&world, entity);
    let views = UIWorldViews::new(&world);
    let view = views.tree(&state);
    let text_of = |selector| view.children(node_index(&world, entity, selector))[0];
    let baseline = |text: Entity| {
        state.layout_rect(&world, text).unwrap().y() + view.shaped_text(text).unwrap().lines[0].y
    };
    let plain = baseline(text_of("#plain"));

    let style = state.style(&world, node_index(&world, entity, "#line"));
    let font = state
        .font_metrics
        .unit_metrics(&style.font_family, style.font_weight, style.font_style);
    let (Some(ascent), Some(descent)) = (font.ascent, font.descent) else {
        panic!("the test font states its ascent and descent: {font:?}");
    };

    // `super` raises a box by a third of its parent's em and change; the
    // inner box is raised from where the outer one already sits.
    let outer = baseline(text_of("#outer"));
    let inner = baseline(text_of("#inner"));
    assert!((plain - outer - 16.0 * 0.35).abs() < 0.5, "plain={plain} outer={outer}");
    assert!((outer - inner - 16.0 * 0.35).abs() < 0.5, "outer={outer} inner={inner}");

    // `text-top` puts the top of the box, its 8px line height around its
    // own content area, at the top of the parent's content area.
    let top_box_ascent = ascent * 8.0 + (8.0 - (ascent + descent) * 8.0) * 0.5;
    let top = baseline(text_of("#top"));
    assert!(
        (top - (plain - ascent * 16.0 + top_box_ascent)).abs() < 0.5,
        "plain={plain} text-top={top}"
    );

    // The text's box is its font's content area, not the 40px line.
    let plain_rect = state.layout_rect(&world, text_of("#plain")).unwrap();
    assert!(
        (plain_rect.height() - (ascent + descent) * 16.0).abs() < 0.5,
        "content area of 16px text: {plain_rect:?}"
    );
    assert!(
        (plain_rect.y() + ascent * 16.0 - plain).abs() < 0.5,
        "the content area reaches the font's ascent above the baseline: {plain_rect:?} baseline={plain}"
    );
}

#[test]
fn inline_relative_position_and_definite_percentage_height() {
    let html = r#"
        <style>
            html, body { margin: 0; width: 400px; }
            #host { width: 120px; height: 20px; }
            #fill { display: inline-block; width: 100%; height: 100%; }
            #rel-box { width: 200px; font-size: 16px; line-height: 20px; }
            #rel-span { position: relative; left: 15px; top: 5px; }
            #rel-btn { position: relative; left: 30px; top: 10px; width: 60px; height: 20px; }
        </style>
        <body>
            <div id="host"><div id="fill"></div></div>
            <div id="rel-box"><span id="rel-span">Hi</span><span id="static-span">Hi</span><button
                id="rel-btn">Go</button></div>
        </body>
    "#;
    let (world, entity) = input_canvas(html, 400, 300);
    let state = canvas(&world, entity);

    let fill_rect = state
        .layout_rect(&world, node_index(&world, entity, "#fill"))
        .unwrap();
    assert!(
        (fill_rect.width() - 120.0).abs() < 0.5 && (fill_rect.height() - 20.0).abs() < 0.5,
        "percentage-sized inline-block resolves against definite parent dimensions: {fill_rect:?}"
    );

    let rel_box = state
        .layout_rect(&world, node_index(&world, entity, "#rel-box"))
        .unwrap();
    let span_rect = state
        .layout_rect(&world, node_index(&world, entity, "#rel-span"))
        .unwrap();
    let static_rect = state
        .layout_rect(&world, node_index(&world, entity, "#static-span"))
        .unwrap();
    let btn_rect = state
        .layout_rect(&world, node_index(&world, entity, "#rel-btn"))
        .unwrap();
    // An inline box's rect is its content area, which a span of the same
    // font beside it shares in static flow (CSS 2.1 §10.6.1).
    assert!(
        (span_rect.x() - (rel_box.x() + 15.0)).abs() < 0.5 && (span_rect.y() - (static_rect.y() + 5.0)).abs() < 0.5,
        "relative span shifted visually: span={span_rect:?} static={static_rect:?} box={rel_box:?}"
    );
    assert!(
        btn_rect.x() >= rel_box.x() + span_rect.width() + 29.0 && (btn_rect.y() - (rel_box.y() + 10.0)).abs() < 0.5,
        "relative inline-block kept static flow slot and applied left/top: btn={btn_rect:?}"
    );
}

#[test]
fn inline_spans_ignore_width_height_in_block_but_blockify_in_flex_float_and_abspos() {
    let html = r#"
        <style>
            html, body { margin: 0; width: 400px; }
            #block { width: 300px; font-size: 16px; line-height: 20px; }
            #in-block { width: 200px; height: 90px; margin-top: 30px; margin-bottom: 30px; }
            #flex { display: flex; width: 300px; }
            #in-flex { width: 120px; height: 40px; }
            #abs-span { position: absolute; left: 0; top: 0; width: 75px; height: 25px; }
            #float-span { float: left; width: 65px; height: 35px; }
        </style>
        <body>
            <div id="block"><span id="in-block">Hi</span></div>
            <div id="flex"><span id="in-flex">Flex</span></div>
            <span id="abs-span">Abs</span>
            <span id="float-span">Float</span>
        </body>
    "#;
    let (world, entity) = input_canvas(html, 400, 300);
    let state = canvas(&world, entity);

    let in_block = node_index(&world, entity, "#in-block");
    assert_eq!(state.style(&world, in_block).display, Display::Inline);
    let r_block = state.layout_rect(&world, in_block).unwrap();
    assert!(
        r_block.width() < 100.0 && r_block.height() < 30.0,
        "in-flow inline span ignores width/height: {r_block:?}"
    );
    let block_rect = state
        .layout_rect(&world, node_index(&world, entity, "#block"))
        .unwrap();
    assert!(
        block_rect.height() < 30.0,
        "in-flow inline span ignores vertical margins: {block_rect:?}"
    );

    let in_flex = node_index(&world, entity, "#in-flex");
    assert_eq!(state.style(&world, in_flex).display, Display::Block);
    let r_flex = state.layout_rect(&world, in_flex).unwrap();
    assert!((r_flex.width() - 120.0).abs() < 0.5 && (r_flex.height() - 40.0).abs() < 0.5, "{r_flex:?}");

    let abs = node_index(&world, entity, "#abs-span");
    assert_eq!(state.style(&world, abs).display, Display::Block);
    let r_abs = state.layout_rect(&world, abs).unwrap();
    assert!((r_abs.width() - 75.0).abs() < 0.5 && (r_abs.height() - 25.0).abs() < 0.5, "{r_abs:?}");

    let flt = node_index(&world, entity, "#float-span");
    assert_eq!(state.style(&world, flt).display, Display::Block);
    let r_flt = state.layout_rect(&world, flt).unwrap();
    assert!((r_flt.width() - 65.0).abs() < 0.5 && (r_flt.height() - 35.0).abs() < 0.5, "{r_flt:?}");
}
