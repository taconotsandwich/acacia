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
