// -----------------------------------------------------------------------
// Viewport-relative units reaching computed values through the cascade
// -----------------------------------------------------------------------

/// The computed style of a lone element the stylesheet matches by class, in a
/// document laid out in a `width` by `height` viewport.
fn in_viewport(css: &str, width: f32, height: f32) -> ComputedStyle {
    let dom = TestDom::single("div").with_class("x");
    let sheet = crate::parser::parse_stylesheet(css).expect("test css must parse");
    let media = MediaEnvironment {
        viewport: Viewport { width, height },
        ..Default::default()
    };
    StyleResolver::resolve(&dom, ent(0), None, &[sheet], StyleContext::on(media))
}

#[test]
fn a_vw_length_is_a_hundredth_of_the_viewport_width() {
    let style = in_viewport(".x { width: 50vw; }", 800.0, 600.0);

    assert_eq!(style.width, LengthPercentageAuto::Px(400.0));
}

#[test]
fn a_vh_length_is_a_hundredth_of_the_viewport_height() {
    let style = in_viewport(".x { height: 100vh; }", 800.0, 600.0);

    assert_eq!(style.height, LengthPercentageAuto::Px(600.0));
}

#[test]
fn vmin_and_vmax_measure_the_shorter_and_the_longer_side() {
    let landscape = in_viewport(".x { width: 10vmin; height: 10vmax; }", 800.0, 600.0);
    assert_eq!(landscape.width, LengthPercentageAuto::Px(60.0));
    assert_eq!(landscape.height, LengthPercentageAuto::Px(80.0));

    let portrait = in_viewport(".x { width: 10vmin; height: 10vmax; }", 600.0, 800.0);
    assert_eq!(
        (portrait.width, portrait.height),
        (
            LengthPercentageAuto::Px(60.0),
            LengthPercentageAuto::Px(80.0)
        ),
        "turning the viewport on its side leaves both of them where they were"
    );
}

#[test]
fn viewport_units_stand_wherever_a_length_does() {
    let style = in_viewport(
        ".x { width: calc(50vw - 10px); padding: 1vh 2px; \
         margin-top: min(10vw, 30px); background-size: 5vmin; }",
        800.0,
        600.0,
    );

    assert_eq!(style.width, LengthPercentageAuto::Px(390.0));
    assert_eq!(style.padding.top, LengthPercentage::Px(6.0));
    assert_eq!(style.padding.right, LengthPercentage::Px(2.0));
    assert_eq!(style.margin.top, LengthPercentageAuto::Px(30.0));
    assert_eq!(
        style.background_size,
        vec![BackgroundSize::Explicit {
            width: BackgroundSizeValue::Length(LengthPercentage::Px(30.0)),
            height: BackgroundSizeValue::Auto,
        }],
    );
}

#[test]
fn a_font_size_in_viewport_units_is_what_em_then_measures() {
    let style = in_viewport(".x { font-size: 10vw; width: 2em; }", 200.0, 100.0);

    assert_eq!(style.font_size, 20.0);
    assert_eq!(
        style.width,
        LengthPercentageAuto::Px(40.0),
        "the font size the viewport decided is the one `em` is worth"
    );
}

#[test]
fn font_relative_and_viewport_units_meet_in_one_length() {
    let style = in_viewport(
        ".x { font-size: 20px; width: calc(2rem + 10vw); }",
        800.0,
        600.0,
    );

    assert_eq!(style.width, LengthPercentageAuto::Px(120.0));
}

#[test]
fn a_computed_style_says_which_viewport_axis_it_measured() {
    let width = in_viewport(".x { width: 50vw; }", 800.0, 600.0);
    assert!(width.unit_dependencies.viewport_width());
    assert!(!width.unit_dependencies.viewport_height());

    let height = in_viewport(".x { width: 50vh; }", 800.0, 600.0);
    assert!(height.unit_dependencies.viewport_height());
    assert!(!height.unit_dependencies.viewport_width());

    let shorter = in_viewport(".x { width: 50vmin; }", 800.0, 600.0);
    assert!(shorter.unit_dependencies.viewport_width());
    assert!(
        shorter.unit_dependencies.viewport_height(),
        "either side changing can change which one is the shorter"
    );

    let neither = in_viewport(".x { width: 50%; }", 800.0, 600.0);
    assert!(!neither.unit_dependencies.any());
}

#[test]
fn a_value_with_a_viewport_unit_is_not_read_where_it_is_written() {
    let sheet =
        crate::parser::parse_stylesheet(".x { width: 50vw; }").expect("test css must parse");

    assert_eq!(
        sheet.rules[0].declarations[0].parsed(),
        None,
        "what `50vw` is worth is not known where it is written"
    );
}

#[test]
fn a_custom_property_holding_a_viewport_unit_is_measured_against_the_viewport() {
    let style = in_viewport(".x { --side: 25vw; width: var(--side); }", 800.0, 600.0);

    assert_eq!(style.width, LengthPercentageAuto::Px(200.0));
    assert!(style.unit_dependencies.viewport_width());
}
