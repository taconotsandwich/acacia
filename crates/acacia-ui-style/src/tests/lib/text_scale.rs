// -----------------------------------------------------------------------
// The reader's text scale growing the initial font size, as a browser's
// default font size does
// -----------------------------------------------------------------------

/// A surface on which the reader asked text to be `text_scale` times its
/// initial size.
fn scaled(text_scale: f32) -> MediaEnvironment {
    MediaEnvironment {
        text_scale,
        ..Default::default()
    }
}

/// The computed styles of a `div.root` document root and a `span.child`
/// under it, on a surface at `text_scale`.
fn scaled_root_and_child(css: &str, text_scale: f32) -> (ComputedStyle, ComputedStyle) {
    let mut builder = TestDom::multi();
    let root = builder.add_node("div", None, &["root"], None);
    let child = builder.add_node("span", None, &["child"], Some(root));
    let dom = builder.build();
    let sheet = crate::parser::parse_stylesheet(css).expect("test css must parse");
    let scope = StyleContext::on(scaled(text_scale));

    let root_style = StyleResolver::resolve(&dom, ent(root), None, std::slice::from_ref(&sheet), scope);
    let child_style = StyleResolver::resolve(&dom, ent(child), Some(&root_style), &[sheet], scope);
    (root_style, child_style)
}

#[test]
fn the_root_starts_from_the_initial_font_size_times_the_text_scale() {
    let (root, child) = scaled_root_and_child(".child { width: 1em; }", 1.5);

    assert_eq!(root.font_size, 24.0);
    assert_eq!(root.root_font_size, 24.0);
    assert_eq!(child.font_size, 24.0, "the scaled size inherits");
    assert_eq!(child.width, LengthPercentageAuto::Px(24.0));
}

#[test]
fn rem_em_and_percentages_follow_the_text_scale() {
    let (root, child) = scaled_root_and_child(
        ".root { font-size: 125%; } .child { font-size: 1.5em; width: 2rem; height: 1em; }",
        2.0,
    );

    assert_eq!(root.font_size, 40.0, "a percentage on the root is spent against the scaled size");
    assert_eq!(child.font_size, 60.0);
    assert_eq!(child.width, LengthPercentageAuto::Px(80.0));
    assert_eq!(child.height, LengthPercentageAuto::Px(60.0));
}

#[test]
fn a_rem_on_the_roots_own_font_size_is_the_scaled_initial_size() {
    let (root, _) = scaled_root_and_child(".root { font-size: 2rem; }", 1.25);

    assert_eq!(root.font_size, 40.0);
}

#[test]
fn px_sizes_do_not_follow_the_text_scale() {
    let (_, child) = scaled_root_and_child(".child { font-size: 12px; width: 10px; }", 2.0);

    assert_eq!(child.font_size, 12.0, "a px font size is the author's absolute size");
    assert_eq!(child.width, LengthPercentageAuto::Px(10.0));
}

#[test]
fn a_px_font_size_on_the_root_pins_rem() {
    let (root, child) = scaled_root_and_child(".root { font-size: 16px; } .child { width: 1rem; }", 2.0);

    assert_eq!(root.font_size, 16.0);
    assert_eq!(child.width, LengthPercentageAuto::Px(16.0));
}

#[test]
fn font_size_initial_is_the_scaled_initial_size_anywhere() {
    for property in ["font-size", "font", "all"] {
        let css = format!(".root {{ font-size: 10px; }} .child {{ {property}: initial; }}");
        let (_, child) = scaled_root_and_child(&css, 1.5);

        assert_eq!(child.font_size, 24.0, "`{property}: initial`");
    }
}

#[test]
fn a_var_that_substitutes_initial_is_the_scaled_initial_size() {
    let (_, child) = scaled_root_and_child(
        ".root { font-size: 10px; } .child { font-size: var(--unset-size, initial); }",
        1.5,
    );

    assert_eq!(child.font_size, 24.0);
}

#[test]
fn a_font_size_keyword_that_inherits_on_the_root_is_the_scaled_initial_size() {
    for keyword in ["inherit", "unset", "revert"] {
        let (root, _) = scaled_root_and_child(&format!(".root {{ font-size: {keyword}; }}"), 2.0);

        assert_eq!(root.font_size, 32.0, "`{keyword}` on the root has nothing to inherit");
    }
}

#[test]
fn a_font_size_keyword_that_inherits_below_the_root_takes_the_parents_size() {
    for keyword in ["inherit", "unset", "revert"] {
        let (_, child) = scaled_root_and_child(
            &format!(".root {{ font-size: 10px; }} .child {{ font-size: {keyword}; }}"),
            2.0,
        );

        assert_eq!(child.font_size, 10.0, "`{keyword}` below the root inherits");
    }
}

#[test]
fn rlh_on_the_roots_own_line_height_is_the_scaled_initial_line_height() {
    let (root, _) = scaled_root_and_child(".root { line-height: 1rlh; }", 2.0);

    assert_eq!(
        root.line_height,
        LineHeight::Px(LineHeight::Normal.resolve(32.0, acacia_text::FontUnitMetrics::default()))
    );
}

#[test]
fn a_text_scale_that_gives_no_finite_size_leaves_the_initial_size() {
    for text_scale in [0.0, -1.0, f32::INFINITY, f32::NAN, f32::MAX] {
        let (root, _) = scaled_root_and_child("", text_scale);

        assert_eq!(root.font_size, INITIAL_FONT_SIZE, "a text scale of {text_scale}");
    }
}

#[test]
fn an_em_in_a_media_condition_stays_the_initial_font_size() {
    let css = ".root { width: 1px; } @media (min-width: 40em) { .root { width: 2px; } }";
    let mut builder = TestDom::multi();
    let root = builder.add_node("div", None, &["root"], None);
    let dom = builder.build();
    let sheet = crate::parser::parse_stylesheet(css).expect("test css must parse");
    let media = MediaEnvironment {
        viewport: Viewport {
            width: 700.0,
            height: 600.0,
        },
        text_scale: 2.0,
        ..Default::default()
    };

    let style = StyleResolver::resolve(&dom, ent(root), None, &[sheet], StyleContext::on(media));

    assert_eq!(
        style.width,
        LengthPercentageAuto::Px(2.0),
        "40em is 640px in a condition, whatever the text scale"
    );
    assert!(MediaEnvironment::default().changed(scaled(2.0)).is_empty());
}

#[test]
fn form_controls_scale_their_font_and_dimensions_with_the_text_scale() {
    let mut builder = TestDom::multi();
    let html = builder.add_node("html", None, &[], None);
    let body = builder.add_node("body", None, &[], Some(html));
    let button = builder.add_node("button", None, &[], Some(body));
    let text_input = builder.add_node("input", None, &[], Some(body));
    let select = builder.add_node("select", None, &[], Some(body));
    let base_select = builder.add_node("select", None, &["base"], Some(body));
    let textarea = builder.add_node("textarea", None, &[], Some(body));
    let checkbox = builder.add_node("input", None, &[], Some(body));
    builder.nodes[checkbox as usize]
        .attributes
        .push(("type".to_owned(), "checkbox".to_owned()));
    let radio = builder.add_node("input", None, &[], Some(body));
    builder.nodes[radio as usize]
        .attributes
        .push(("type".to_owned(), "radio".to_owned()));
    let range = builder.add_node("input", None, &[], Some(body));
    builder.nodes[range as usize]
        .attributes
        .push(("type".to_owned(), "range".to_owned()));
    let color = builder.add_node("input", None, &[], Some(body));
    builder.nodes[color as usize]
        .attributes
        .push(("type".to_owned(), "color".to_owned()));
    let date = builder.add_node("input", None, &[], Some(body));
    builder.nodes[date as usize]
        .attributes
        .push(("type".to_owned(), "date".to_owned()));
    let file = builder.add_node("input", None, &[], Some(body));
    builder.nodes[file as usize]
        .attributes
        .push(("type".to_owned(), "file".to_owned()));
    let split = builder.add_node("acacia-split-view", None, &[], Some(body));
    let table = builder.add_node("table", None, &[], Some(body));
    builder.nodes[table as usize]
        .attributes
        .push(("acacia-items".to_owned(), "rows".to_owned()));
    let thead = builder.add_node("thead", None, &[], Some(table));
    let head_row = builder.add_node("tr", None, &[], Some(thead));
    let dom = builder.build();
    let sheet = parse_stylesheet("select.base { appearance: base-select; }").unwrap();
    let sheets = [sheet];

    for scale in [1.0f32, 1.5, 2.0] {
        let scope = StyleContext::on(scaled(scale));
        let html_style = StyleResolver::resolve(&dom, ent(html), None, &sheets, scope);
        let body_style = StyleResolver::resolve(&dom, ent(body), Some(&html_style), &sheets, scope);
        let of = |idx| StyleResolver::resolve(&dom, ent(idx), Some(&body_style), &sheets, scope);

        let expected_control_font = (16.0 * scale) * (5.0 / 6.0);
        for (name, idx) in [
            ("button", button),
            ("input", text_input),
            ("select", select),
            ("textarea", textarea),
        ] {
            let s = of(idx);
            assert!(
                (s.font_size - expected_control_font).abs() < 1e-3,
                "{name} at scale {scale}: got {}, want {expected_control_font}",
                s.font_size
            );
        }

        let btn = of(button);
        assert_eq!(
            btn.border_width.top,
            LengthPercentage::Px(2.0),
            "hairline border stays px"
        );
        let sel = of(select);
        assert_eq!(
            sel.border_width.top,
            LengthPercentage::Px(1.0),
            "hairline border stays px"
        );

        let chk = of(checkbox);
        assert_eq!(
            chk.width,
            LengthPercentageAuto::Px(13.0 * scale),
            "checkbox width at {scale}"
        );
        assert_eq!(
            chk.height,
            LengthPercentageAuto::Px(13.0 * scale),
            "checkbox height at {scale}"
        );
        assert_eq!(
            (chk.margin.top, chk.margin.right, chk.margin.bottom, chk.margin.left),
            (
                LengthPercentageAuto::Px(3.0 * scale),
                LengthPercentageAuto::Px(3.0 * scale),
                LengthPercentageAuto::Px(3.0 * scale),
                LengthPercentageAuto::Px(4.0 * scale),
            ),
            "checkbox margins at {scale}"
        );

        let rad = of(radio);
        assert_eq!(
            rad.width,
            LengthPercentageAuto::Px(13.0 * scale),
            "radio width at {scale}"
        );
        assert_eq!(
            (rad.margin.top, rad.margin.right, rad.margin.bottom, rad.margin.left),
            (
                LengthPercentageAuto::Px(3.0 * scale),
                LengthPercentageAuto::Px(3.0 * scale),
                LengthPercentageAuto::Px(0.0),
                LengthPercentageAuto::Px(5.0 * scale),
            ),
            "radio margins at {scale}"
        );

        let rng = of(range);
        assert_eq!(
            rng.width,
            LengthPercentageAuto::Px(129.0 * scale),
            "range width at {scale}"
        );
        assert_eq!(
            rng.height,
            LengthPercentageAuto::Px(16.0 * scale),
            "range height at {scale}"
        );
        assert_eq!(
            rng.margin,
            Sides::all(LengthPercentageAuto::Px(2.0 * scale)),
            "range margin at {scale}"
        );

        let clr = of(color);
        assert_eq!(
            clr.width,
            LengthPercentageAuto::Px(50.0 * scale),
            "color width at {scale}"
        );
        assert_eq!(
            clr.height,
            LengthPercentageAuto::Px(27.0 * scale),
            "color height at {scale}"
        );

        let dt = of(date);
        assert_eq!(
            dt.padding.right,
            LengthPercentage::Px(22.0 * scale),
            "date icon padding at {scale}"
        );

        let bsel = of(base_select);
        assert_eq!(
            (bsel.min_width, bsel.min_height),
            (
                LengthPercentageAuto::Px(24.0 * scale),
                LengthPercentageAuto::Px(24.0 * scale)
            ),
            "base-select minimum size at {scale}"
        );

        let file_style = of(file);
        let file_btn = StyleResolver::resolve_owned_box(
            &dom,
            ent(file),
            PseudoElement::FileSelectorButton,
            true,
            &file_style,
            &sheets,
            scope,
        );
        assert_eq!(
            file_btn.margin.right,
            LengthPercentageAuto::Px(4.0 * scale),
            "file button margin at {scale}"
        );
        assert_eq!(
            file_btn.padding.top,
            LengthPercentage::Px(2.0 * scale),
            "file button top padding at {scale}"
        );
        let LengthPercentage::Px(pad_left) = file_btn.padding.left else {
            panic!("expected px file button left padding, got {:?}", file_btn.padding.left);
        };
        assert!(
            (pad_left - 7.0 * scale).abs() < 1e-4,
            "file button left padding at {scale}: got {pad_left}"
        );
        assert_eq!(file_btn.border_width.top, LengthPercentage::Px(1.0));
        assert_eq!(file_btn.border_radius.top_left, LengthPercentage::Px(2.0));

        let sp = of(split);
        assert_eq!(
            (sp.row_gap, sp.column_gap),
            (LengthPercentage::Px(6.0 * scale), LengthPercentage::Px(6.0 * scale)),
            "split-view gap at {scale}"
        );

        let table_style = of(table);
        let thead_style = StyleResolver::resolve(&dom, ent(thead), Some(&table_style), &sheets, scope);
        let tr_style = StyleResolver::resolve(&dom, ent(head_row), Some(&thead_style), &sheets, scope);
        assert_eq!(
            tr_style.min_height,
            LengthPercentageAuto::Px(24.0 * scale),
            "collection table header min-height at {scale}"
        );
    }
}

#[test]
fn nested_form_controls_do_not_compound_the_control_font_size() {
    let mut builder = TestDom::multi();
    let html = builder.add_node("html", None, &[], None);
    let body = builder.add_node("body", None, &[], Some(html));
    let select = builder.add_node("select", None, &[], Some(body));
    let select_button = builder.add_node("button", None, &[], Some(select));
    let heading = builder.add_node("h1", None, &[], Some(body));
    let heading_button = builder.add_node("button", None, &[], Some(heading));
    let dom = builder.build();

    for scale in [1.0f32, 2.0] {
        let scope = StyleContext::on(scaled(scale));
        let html_s = StyleResolver::resolve(&dom, ent(html), None, &[], scope);
        let body_s = StyleResolver::resolve(&dom, ent(body), Some(&html_s), &[], scope);
        let select_s = StyleResolver::resolve(&dom, ent(select), Some(&body_s), &[], scope);
        let select_btn_s = StyleResolver::resolve(&dom, ent(select_button), Some(&select_s), &[], scope);
        let h1_s = StyleResolver::resolve(&dom, ent(heading), Some(&body_s), &[], scope);
        let h1_btn_s = StyleResolver::resolve(&dom, ent(heading_button), Some(&h1_s), &[], scope);

        assert_eq!(
            select_btn_s.font_size, select_s.font_size,
            "a button inside a customizable select keeps the control font size at scale {scale}"
        );
        assert_eq!(
            h1_btn_s.font_size, select_s.font_size,
            "a button inside a heading keeps the control font size at scale {scale}"
        );
    }
}

#[test]
fn builtin_tooltip_picker_and_picker_parts_follow_the_text_scale() {
    use crate::property::{TrackBreadth, TrackComponent, TrackRepeat, TrackSize};

    let mut builder = TestDom::multi();
    let html = builder.add_node("html", None, &[], None);
    let body = builder.add_node("body", None, &[], Some(html));
    let heading = builder.add_node("h1", None, &[], Some(body));
    let color = builder.add_node("input", None, &[], Some(body));
    builder.nodes[color as usize]
        .attributes
        .push(("type".to_owned(), "color".to_owned()));
    let dom = builder.build();
    let pinned_root = parse_stylesheet("html { font-size: 16px; }").unwrap();

    let repeat_px = |count, px| {
        vec![TrackComponent::Repeat {
            count: TrackRepeat::Count(count),
            tracks: vec![TrackSize::single(TrackBreadth::Px(px))],
        }]
    };

    for scale in [1.0f32, 1.5, 2.0] {
        let scope = StyleContext::on(scaled(scale));
        let html_s = StyleResolver::resolve(&dom, ent(html), None, std::slice::from_ref(&pinned_root), scope);
        let body_s = StyleResolver::resolve(
            &dom,
            ent(body),
            Some(&html_s),
            std::slice::from_ref(&pinned_root),
            scope,
        );
        let h1_s = StyleResolver::resolve(
            &dom,
            ent(heading),
            Some(&body_s),
            std::slice::from_ref(&pinned_root),
            scope,
        );
        let color_s = StyleResolver::resolve(
            &dom,
            ent(color),
            Some(&body_s),
            std::slice::from_ref(&pinned_root),
            scope,
        );

        let tip = StyleResolver::resolve_builtin_tooltip(&dom, ent(heading), true, &h1_s, scope);
        assert_eq!(tip.font_size, 12.0 * scale, "tooltip font-size at {scale}");
        assert_eq!(tip.max_width, LengthPercentageAuto::Px(260.0 * scale));
        assert_eq!(tip.padding.top, LengthPercentage::Px(4.0 * scale));
        assert_eq!(tip.padding.left, LengthPercentage::Px(8.0 * scale));
        assert_eq!(tip.margin.top, LengthPercentageAuto::Px(6.0 * scale));
        assert_eq!(tip.border_width.top, LengthPercentage::Px(1.0));
        assert_eq!(tip.border_radius.top_left, LengthPercentage::Px(4.0));

        let picker = StyleResolver::resolve_builtin_picker(&dom, ent(color), true, &color_s, scope);
        assert_eq!(picker.font_size, 13.0 * scale, "picker font-size at {scale}");
        assert_eq!(picker.padding.top, LengthPercentage::Px(8.0 * scale));
        assert_eq!(picker.column_gap, LengthPercentage::Px(12.0 * scale));
        assert_eq!(picker.margin.top, LengthPercentageAuto::Px(2.0 * scale));
        assert_eq!(picker.border_width.top, LengthPercentage::Px(1.0));

        let part = |name: &str, extra_attr: Option<(&str, &str)>| {
            let mut d = TestDom::single("div").with_attribute("part", name);
            if let Some((k, v)) = extra_attr {
                d = d.with_attribute(k, v);
            }
            StyleResolver::resolve_picker_part(&d, ent(0), &picker, scope)
        };

        let color_part = part("color", None);
        assert_eq!(color_part.width, LengthPercentageAuto::Px(200.0 * scale));
        assert_eq!(color_part.row_gap, LengthPercentage::Px(8.0 * scale));
        assert_eq!(part("area", None).height, LengthPercentageAuto::Px(150.0 * scale));

        let hue = part("hue", None);
        assert_eq!(hue.height, LengthPercentageAuto::Px(12.0 * scale));
        assert_eq!(hue.border_radius.top_left, LengthPercentage::Px(6.0 * scale));

        let area_thumb = part("area-thumb", None);
        assert_eq!(area_thumb.width, LengthPercentageAuto::Px(12.0 * scale));
        assert_eq!(area_thumb.height, LengthPercentageAuto::Px(12.0 * scale));
        assert_eq!(area_thumb.margin.top, LengthPercentageAuto::Px(-6.0 * scale));
        assert_eq!(area_thumb.margin.left, LengthPercentageAuto::Px(-6.0 * scale));
        assert_eq!(area_thumb.border_radius.top_left, LengthPercentage::Px(6.0 * scale));

        let strip_thumb = part("strip-thumb", None);
        assert_eq!(strip_thumb.inset.top, LengthPercentageAuto::Px(-2.0 * scale));
        assert_eq!(strip_thumb.width, LengthPercentageAuto::Px(8.0 * scale));
        assert_eq!(strip_thumb.height, LengthPercentageAuto::Px(16.0 * scale));
        assert_eq!(strip_thumb.margin.left, LengthPercentageAuto::Px(-4.0 * scale));
        assert_eq!(strip_thumb.border_radius.top_left, LengthPercentage::Px(3.0 * scale));

        let nav = part("nav", None);
        assert_eq!(nav.padding.top, LengthPercentage::Px(2.0 * scale));
        assert_eq!(nav.padding.left, LengthPercentage::Px(8.0 * scale));

        assert_eq!(part("grid", None).grid_template_columns, repeat_px(7, 28.0 * scale));
        assert_eq!(
            part("grid", Some(("data-weeks", ""))).grid_template_columns,
            repeat_px(8, 28.0 * scale)
        );
        let month_grid = part("month-grid", None);
        assert_eq!(month_grid.grid_template_columns, repeat_px(3, 56.0 * scale));
        assert_eq!(month_grid.row_gap, LengthPercentage::Px(2.0 * scale));

        let weekday = part("weekday", None);
        assert_eq!(weekday.font_size, 11.0 * scale);
        assert_eq!(weekday.padding.top, LengthPercentage::Px(4.0 * scale));

        assert_eq!(part("hours", None).grid_template_columns, repeat_px(4, 28.0 * scale));
        assert_eq!(part("minutes", None).grid_template_columns, repeat_px(6, 28.0 * scale));
    }
}

/// A page that sizes its own root text, as one laid out in `rem` does.
const PAGE_ROOT_CSS: &str = "html { font-size: 20px; }";

#[test]
fn an_unsized_control_does_not_follow_the_pages_root_font_size() {
    let mut builder = TestDom::multi();
    let html = builder.add_node("html", None, &[], None);
    let body = builder.add_node("body", None, &[], Some(html));
    let controls = ["button", "input", "select", "textarea"].map(|tag| {
        (
            tag,
            builder.add_node(tag, None, &[], Some(body)),
            builder.add_node(tag, None, &["inherits"], Some(body)),
            builder.add_node(tag, None, &["sized"], Some(body)),
        )
    });
    let nested = builder.add_node("button", None, &[], Some(controls[2].1));
    let dom = builder.build();
    let sheet = parse_stylesheet(&format!(
        "{PAGE_ROOT_CSS} .inherits {{ font: inherit; }} .sized {{ font-size: 2rem; }}"
    ))
    .unwrap();
    let sheets = [sheet];

    for scale in [1.0f32, 2.0] {
        let scope = StyleContext::on(scaled(scale));
        let html_style = StyleResolver::resolve(&dom, ent(html), None, &sheets, scope);
        let body_style = StyleResolver::resolve(&dom, ent(body), Some(&html_style), &sheets, scope);
        let of = |idx, parent: &ComputedStyle| StyleResolver::resolve(&dom, ent(idx), Some(parent), &sheets, scope);
        let expected = 13.333_333 * scale;

        for (tag, unsized_control, inherits, sized) in controls {
            let size = of(unsized_control, &body_style).font_size;
            assert!((size - expected).abs() < 1e-3, "{tag} at scale {scale}: got {size}");
            assert_eq!(of(inherits, &body_style).font_size, 20.0, "{tag} with `font: inherit`");
            assert_eq!(of(sized, &body_style).font_size, 40.0, "an author's `rem` on {tag} is the page's");
        }

        let select_style = of(controls[2].1, &body_style);
        let size = of(nested, &select_style).font_size;
        assert!(
            (size - expected).abs() < 1e-3,
            "a button in a select at scale {scale}: got {size}"
        );
    }
}

#[test]
fn native_control_boxes_do_not_follow_the_pages_font_sizes() {
    let mut builder = TestDom::multi();
    let html = builder.add_node("html", None, &[], None);
    let body = builder.add_node("body", None, &[], Some(html));
    let [checkbox, radio, range, color, date, file] =
        ["checkbox", "radio", "range", "color", "date", "file"].map(|kind| {
            let input = builder.add_node("input", None, &[], Some(body));
            builder.nodes[input as usize]
                .attributes
                .push(("type".to_owned(), kind.to_owned()));
            input
        });
    let select = builder.add_node("select", None, &[], Some(body));
    let split = builder.add_node("acacia-split-view", None, &[], Some(body));
    let table = builder.add_node("table", None, &[], Some(body));
    builder.nodes[table as usize]
        .attributes
        .push(("acacia-items".to_owned(), "rows".to_owned()));
    let thead = builder.add_node("thead", None, &[], Some(table));
    let head_row = builder.add_node("tr", None, &[], Some(thead));
    let dom = builder.build();
    let sheet = parse_stylesheet(&format!(
        "{PAGE_ROOT_CSS} input, select {{ font: inherit; }} select {{ appearance: base-select; }}"
    ))
    .unwrap();
    let sheets = [sheet];

    for scale in [1.0f32, 2.0] {
        let scope = StyleContext::on(scaled(scale));
        let px = |value: f32| LengthPercentageAuto::Px(value * scale);
        let html_style = StyleResolver::resolve(&dom, ent(html), None, &sheets, scope);
        let body_style = StyleResolver::resolve(&dom, ent(body), Some(&html_style), &sheets, scope);
        let of = |idx| StyleResolver::resolve(&dom, ent(idx), Some(&body_style), &sheets, scope);

        let style = of(checkbox);
        assert_eq!(style.font_size, 20.0, "the page's own font reached the control");
        assert_eq!((style.width, style.height), (px(13.0), px(13.0)), "checkbox at {scale}");
        assert_eq!((style.margin.top, style.margin.left), (px(3.0), px(4.0)));
        let style = of(radio);
        assert_eq!((style.width, style.height), (px(13.0), px(13.0)), "radio at {scale}");
        assert_eq!((style.margin.top, style.margin.left), (px(3.0), px(5.0)));
        let style = of(range);
        assert_eq!((style.width, style.height), (px(129.0), px(16.0)), "range at {scale}");
        assert_eq!(style.margin, Sides::all(px(2.0)));
        let style = of(color);
        assert_eq!((style.width, style.height), (px(50.0), px(27.0)), "color at {scale}");
        assert_eq!(of(date).padding.right, LengthPercentage::Px(22.0 * scale), "date at {scale}");
        let style = of(select);
        assert_eq!((style.min_width, style.min_height), (px(24.0), px(24.0)), "select at {scale}");

        let button = StyleResolver::resolve_owned_box(
            &dom,
            ent(file),
            PseudoElement::FileSelectorButton,
            true,
            &of(file),
            &sheets,
            scope,
        );
        assert_eq!(button.margin.right, px(4.0), "file button at {scale}");
        assert_eq!(button.padding.top, LengthPercentage::Px(2.0 * scale));
        assert_eq!(button.padding.left, LengthPercentage::Px(7.0 * scale));

        let style = of(split);
        assert_eq!(
            (style.row_gap, style.column_gap),
            (LengthPercentage::Px(6.0 * scale), LengthPercentage::Px(6.0 * scale)),
            "split view at {scale}"
        );

        let thead_style = StyleResolver::resolve(&dom, ent(thead), Some(&of(table)), &sheets, scope);
        let row = StyleResolver::resolve(&dom, ent(head_row), Some(&thead_style), &sheets, scope);
        assert_eq!(
            row.min_height,
            LengthPercentageAuto::Px(30.0),
            "a collection's header row holds the page's text, so it follows that text's size"
        );
    }
}

#[test]
fn tooltip_and_picker_boxes_do_not_follow_the_pages_root_font_size() {
    let mut builder = TestDom::multi();
    let html = builder.add_node("html", None, &[], None);
    let body = builder.add_node("body", None, &[], Some(html));
    let input = builder.add_node("input", None, &[], Some(body));
    let dom = builder.build();
    let sheets = [parse_stylesheet(PAGE_ROOT_CSS).unwrap()];

    for scale in [1.0f32, 2.0] {
        let scope = StyleContext::on(scaled(scale));
        let html_style = StyleResolver::resolve(&dom, ent(html), None, &sheets, scope);
        let body_style = StyleResolver::resolve(&dom, ent(body), Some(&html_style), &sheets, scope);
        let input_style = StyleResolver::resolve(&dom, ent(input), Some(&body_style), &sheets, scope);

        let tip = StyleResolver::resolve_builtin_tooltip(&dom, ent(body), true, &body_style, scope);
        assert_eq!(tip.font_size, 12.0 * scale, "tooltip at {scale}");
        assert_eq!(tip.max_width, LengthPercentageAuto::Px(260.0 * scale));
        assert_eq!(tip.padding.left, LengthPercentage::Px(8.0 * scale));

        let mut picker = StyleResolver::resolve_builtin_picker(&dom, ent(input), true, &input_style, scope);
        assert_eq!(picker.font_size, 13.0 * scale, "picker at {scale}");
        assert_eq!(picker.padding.top, LengthPercentage::Px(8.0 * scale));
        // A mounted document hands a changed root font size down to every
        // node under the root, the picker's among them.
        picker.root_font_size = html_style.font_size;
        let part = |name: &str| {
            let part = TestDom::single("div").with_attribute("part", name);
            StyleResolver::resolve_picker_part(&part, ent(0), &picker, scope)
        };
        assert_eq!(part("color").width, LengthPercentageAuto::Px(200.0 * scale), "part at {scale}");
        assert_eq!(part("weekday").font_size, 11.0 * scale);
    }
}
