use super::*;
/// The context of an element whose font size is `font_size` in a document
/// whose root font size is `root_font_size`, laid out in no viewport.
fn context(font_size: f32, root_font_size: f32) -> Context {
    Context {
        font_size,
        root_font_size,
        viewport: Viewport::ZERO,
        safe_area: SafeArea::ZERO,
        ..Context::default()
    }
}

/// The context of an element in a document laid out in a `width` by `height`
/// viewport, whose font sizes are the initial one.
fn viewport_context(width: f32, height: f32) -> Context {
    Context {
        viewport: Viewport { width, height },
        ..Context::default()
    }
}

/// `css` with its element-dependent units resolved on such an element.
fn resolved(css: &str, font_size: f32, root_font_size: f32) -> String {
    resolved_in(css, &context(font_size, root_font_size))
}

/// `css` with its element-dependent units resolved in `context`.
fn resolved_in(css: &str, context: &Context) -> String {
    resolve(css, context).expect("the lengths must resolve").0.into_owned()
}

#[test]
fn an_em_is_a_multiple_of_the_elements_own_font_size() {
    assert_eq!(resolved("2em", 20.0, 16.0), "40px");
}

#[test]
fn a_rem_is_a_multiple_of_the_root_font_size() {
    assert_eq!(resolved("2rem", 20.0, 10.0), "20px");
}

#[test]
fn unit_identifiers_are_case_insensitive() {
    assert_eq!(resolved("1EM 1Rem", 20.0, 10.0), "20px 10px");
    assert_eq!(resolved_in("1VW 1Vh", &viewport_context(800.0, 600.0)), "8px 6px");
}

#[test]
fn a_vw_is_a_hundredth_of_the_viewport_width() {
    assert_eq!(resolved_in("100vw", &viewport_context(800.0, 600.0)), "800px");
    assert_eq!(resolved_in("25vw", &viewport_context(800.0, 600.0)), "200px");
}

#[test]
fn a_vh_is_a_hundredth_of_the_viewport_height() {
    assert_eq!(resolved_in("100vh", &viewport_context(800.0, 600.0)), "600px");
    assert_eq!(resolved_in("50vh", &viewport_context(800.0, 600.0)), "300px");
}

#[test]
fn vmin_and_vmax_are_hundredths_of_the_shorter_and_the_longer_side() {
    let landscape = viewport_context(800.0, 600.0);
    assert_eq!(resolved_in("10vmin 10vmax", &landscape), "60px 80px");

    let portrait = viewport_context(600.0, 800.0);
    assert_eq!(
        resolved_in("10vmin 10vmax", &portrait),
        "60px 80px",
        "which side is shorter is what decides, not which one is the width"
    );

    let square = viewport_context(500.0, 500.0);
    assert_eq!(resolved_in("10vmin 10vmax", &square), "50px 50px");
}

#[test]
fn a_viewport_unit_written_inside_a_function_is_resolved_too() {
    assert_eq!(
        resolved_in("min(50vw, calc(100vh - 2rem))", &viewport_context(800.0, 600.0)),
        "min(400px, calc(600px - 32px))"
    );
}

#[test]
fn a_reading_says_which_viewport_axis_it_measured() {
    assert!(dependencies("100vw").viewport_width());
    assert!(!dependencies("100vw").viewport_height());
    assert!(dependencies("100vh").viewport_height());
    assert!(!dependencies("100vh").viewport_width());

    for both_axes in ["100vmin", "100vmax"] {
        let dependencies = dependencies(both_axes);
        assert!(
            dependencies.viewport_width() && dependencies.viewport_height(),
            "`{both_axes}` is worth whichever side wins, so either one changing changes it"
        );
    }
}

#[test]
fn a_viewport_unit_is_no_font_dependency_and_a_font_unit_is_no_viewport_one() {
    let viewport = dependencies("1vw + 1vh");
    assert!(!viewport.font() && !viewport.root_font());
    let font = dependencies("calc(1em + 1rem)");
    assert!(!font.viewport_width() && !font.viewport_height());
}

#[test]
fn a_document_laid_out_in_no_viewport_measures_viewport_units_at_nothing() {
    let context = Context::default();
    assert_eq!(context.viewport, Viewport::ZERO);
    assert_eq!(resolved_in("100vw 100vh", &context), "0px 0px");
}

#[test]
fn a_length_keeps_the_stream_it_was_written_in() {
    assert_eq!(resolved("1px 2em 3px", 16.0, 16.0), "1px 32px 3px");
}

#[test]
fn a_unit_written_inside_a_function_is_resolved_too() {
    assert_eq!(
        resolved("clamp(1em, 50%, calc(2em + 4px))", 10.0, 16.0),
        "clamp(10px, 50%, calc(20px + 4px))"
    );
}

#[test]
fn a_stream_with_nothing_element_dependent_is_left_as_it_was() {
    let (css, dependencies) = resolve("calc(100% - 4px)", &context(20.0, 20.0)).unwrap();
    assert!(
        matches!(css, std::borrow::Cow::Borrowed(_)),
        "a stream that needs no rewriting is not rewritten"
    );
    assert!(!dependencies.any());
}

#[test]
fn a_unit_that_is_not_font_relative_is_left_alone() {
    assert_eq!(resolved("2ic 3px 4%", 20.0, 20.0), "2ic 3px 4%");
    assert!(!dependencies("2ic").any());
}

#[test]
fn a_reading_says_which_units_it_used() {
    assert!(dependencies("2em").font());
    assert!(!dependencies("2em").root_font());
    assert!(dependencies("2rem").root_font());
    assert!(!dependencies("2rem").font());

    let both = dependencies("calc(1em + 1rem)");
    assert!(both.font() && both.root_font() && both.any());

    assert!(dependencies("100vw").any());
}

#[test]
fn a_unit_written_in_a_var_fallback_is_a_dependency_too() {
    assert!(
        dependencies("var(--gap, 2em)").font(),
        "a fallback is part of what the value depends on"
    );
}

#[test]
fn dependencies_are_the_union_of_what_each_value_used() {
    let font = dependencies("2em");
    let root = dependencies("2rem");
    let both = font.union(root).union(dependencies("100vh"));
    assert!(both.font() && both.root_font() && both.viewport_height());
    assert!(!both.viewport_width());
    let both = font.union(root);
    assert!(both.font() && both.root_font());
    assert_eq!(both, root.union(font), "the union does not depend on order");
    assert!(!UnitDependencies::default().any());
}

#[test]
fn a_length_that_is_no_finite_pixel_count_is_refused() {
    assert_eq!(resolve("1e30em", &context(f32::MAX, 16.0)), Err(UnitError::NotFinite));
}

#[test]
fn an_element_whose_font_size_is_the_initial_one_measures_em_at_that_size() {
    let context = Context::default();
    assert_eq!(context.font_size, INITIAL_FONT_SIZE);
    assert_eq!(context.root_font_size, INITIAL_FONT_SIZE);
    assert_eq!(resolve("1em", &context).unwrap().0, "16px");
}

#[test]
fn ch_and_ex_measure_the_first_available_font() {
    let measured = Context {
        font_metrics: FontUnitMetrics {
            zero_advance: Some(0.625),
            x_height: Some(0.375),
            ..FontUnitMetrics::default()
        },
        ..context(20.0, 10.0)
    };
    assert_eq!(resolved_in("2ch 2ex", &measured), "25px 15px");
}

#[test]
fn ch_and_ex_are_half_an_em_in_a_font_that_states_neither() {
    assert_eq!(resolved("2ch 2ex", 20.0, 10.0), "20px 20px");
    let half_measured = Context {
        font_metrics: FontUnitMetrics {
            zero_advance: None,
            x_height: Some(0.375),
            ..FontUnitMetrics::default()
        },
        ..context(20.0, 10.0)
    };
    assert_eq!(resolved_in("2ch 2ex", &half_measured), "20px 15px");
}

#[test]
fn lh_and_rlh_are_the_elements_and_the_roots_computed_line_heights() {
    let lined = Context {
        line_height: 30.0,
        root_line_height: 18.0,
        ..context(20.0, 10.0)
    };
    assert_eq!(resolved_in("1lh 2rlh", &lined), "30px 36px");
}

#[test]
fn a_reading_says_which_font_measurements_it_used() {
    for unit in ["1ch", "1ex"] {
        let read = dependencies(unit);
        assert!(read.font() && read.font_metrics(), "{unit} measures the element's font");
        assert!(!read.root_font());
    }
    let lh = dependencies("1lh");
    assert!(lh.font() && lh.font_metrics() && !lh.root_font());
    let rlh = dependencies("1rlh");
    assert!(rlh.root_font() && !rlh.font() && !rlh.font_metrics());
    assert!(dependencies("1ch").union(dependencies("1px")).font_metrics());
    assert!(dependencies("1ch").any() && !dependencies("1em").font_metrics());
}

#[test]
fn an_element_whose_line_height_is_the_initial_one_measures_lh_at_normal() {
    let context = Context::default();
    assert_eq!(
        context.line_height,
        crate::property::LineHeight::Normal.resolve(INITIAL_FONT_SIZE, FontUnitMetrics::default())
    );
    assert_eq!(context.root_line_height, context.line_height);
    assert_eq!(context.font_metrics, FontUnitMetrics::default());
}

#[test]
fn extended_viewport_and_container_units_resolve_and_track_dependencies() {
    let vp = viewport_context(800.0, 600.0);
    assert_eq!(
        resolved_in("10dvw 10dvh 10svw 10svh 10lvw 10lvh 10dvi 10dvb", &vp),
        "80px 60px 80px 60px 80px 60px 80px 60px"
    );
    // Without an enclosing query container, `cqw`/`cqh` fall back to viewport.
    assert_eq!(resolved_in("10cqw 10cqh", &vp), "80px 60px");

    // With an inline-size container, `cqw`/`cqi` read container width and `cqh` falls back.
    let inline_cq = Context {
        viewport: Viewport {
            width: 800.0,
            height: 600.0,
        },
        container: Some(crate::media::container::ContainerBox {
            width: 300.0,
            height: 200.0,
            kind: crate::property::ContainerType::InlineSize,
        }),
        ..Context::default()
    };
    assert_eq!(
        resolved_in("10cqw 10cqi 10cqh 10cqmin 10cqmax", &inline_cq),
        "30px 30px 60px 30px 60px"
    );

    // With a size container, both axes resolve from the container box.
    let size_cq = Context {
        container: Some(crate::media::container::ContainerBox {
            width: 400.0,
            height: 250.0,
            kind: crate::property::ContainerType::Size,
        }),
        ..inline_cq
    };
    assert_eq!(
        resolved_in("10cqw 10cqh 10cqi 10cqb 10cqmin 10cqmax", &size_cq),
        "40px 25px 40px 25px 25px 40px"
    );
    assert!(dependencies("10cqw").container());
}
