use super::*;
use crate::parser::parse_media_condition;

/// The condition `css` states, which the tests here all expect to be readable.
fn condition(css: &str) -> MediaCondition {
    parse_media_condition(css).unwrap_or_else(|error| panic!("`{css}` must read: {error}"))
}

/// A surface `width` by `height` layout pixels, with everything else as an
/// ordinary desktop has it.
fn sized(width: f32, height: f32) -> MediaEnvironment {
    MediaEnvironment {
        viewport: Viewport { width, height },
        ..Default::default()
    }
}

#[test]
fn a_width_condition_compares_the_box_the_document_is_laid_out_in() {
    let minimum = condition("(min-width: 600px)");
    assert!(!minimum.matches(sized(599.0, 800.0)));
    assert!(minimum.matches(sized(600.0, 800.0)), "min- reaches its own bound");
    assert!(minimum.matches(sized(1200.0, 800.0)));

    let maximum = condition("(max-width: 600px)");
    assert!(maximum.matches(sized(600.0, 800.0)), "max- reaches it too");
    assert!(!maximum.matches(sized(601.0, 800.0)));

    let exact = condition("(width: 600px)");
    assert!(exact.matches(sized(600.0, 800.0)));
    assert!(!exact.matches(sized(601.0, 800.0)));
}

#[test]
fn a_font_relative_length_is_a_multiple_of_the_initial_font_size() {
    // The document's own font size is decided by the rules a media query
    // selects, so it cannot be what decides them.
    let condition = condition("(min-width: 40em)");

    assert!(condition.matches(sized(640.0, 480.0)));
    assert!(!condition.matches(sized(639.0, 480.0)));
}

#[test]
fn height_orientation_and_aspect_ratio_read_the_axes_they_name() {
    assert!(condition("(min-height: 480px)").matches(sized(320.0, 480.0)));

    let portrait = condition("(orientation: portrait)");
    assert!(portrait.matches(sized(480.0, 480.0)), "a square stands up");
    assert!(!portrait.matches(sized(481.0, 480.0)));
    assert!(condition("(orientation: landscape)").matches(sized(800.0, 600.0)));

    let wide = condition("(min-aspect-ratio: 16/9)");
    assert!(wide.matches(sized(1920.0, 1080.0)));
    assert!(!wide.matches(sized(1280.0, 1024.0)));
    assert!(
        !wide.matches(sized(800.0, 0.0)),
        "a box with no height has no ratio to compare"
    );
}

#[test]
fn an_orientation_written_alone_asks_for_a_surface_of_any_shape() {
    let any = condition("(orientation)");
    assert!(any.matches(sized(480.0, 800.0)), "portrait");
    assert!(any.matches(sized(800.0, 480.0)), "landscape");
    assert!(!any.matches(sized(0.0, 0.0)), "a surface of no size stands neither way");
    assert_eq!(any.to_string(), "(orientation)");
}

#[test]
fn the_surface_answers_resolution_pointer_hover_and_reduced_motion() {
    let dense = MediaEnvironment {
        resolution: 2.0,
        ..Default::default()
    };
    assert!(condition("(min-resolution: 2dppx)").matches(dense));
    assert!(condition("(min-resolution: 192dpi)").matches(dense));
    assert!(condition("(min-resolution: 2x)").matches(dense));
    assert!(!condition("(min-resolution: 3dppx)").matches(dense));

    let touch = MediaEnvironment {
        pointer: PointerPrecision::Coarse,
        hover: HoverKind::None,
        ..Default::default()
    };
    assert!(condition("(pointer: coarse)").matches(touch));
    assert!(condition("(hover: none)").matches(touch));
    assert!(!condition("(hover: hover)").matches(touch));
    assert!(
        condition("(pointer)").matches(touch),
        "written without a value, a feature asks whether it is worth anything"
    );
    assert!(!condition("(hover)").matches(touch));

    let calm = MediaEnvironment {
        reduced_motion: true,
        ..Default::default()
    };
    assert!(condition("(prefers-reduced-motion: reduce)").matches(calm));
    assert!(condition("(prefers-reduced-motion)").matches(calm));
    assert!(condition("(prefers-reduced-motion: no-preference)").matches(MediaEnvironment::default()));
}

#[test]
fn a_media_type_is_answered_where_the_condition_is_read() {
    // This runtime draws on a screen and on nothing else, so the type is
    // decided at parse time and leaves nothing for the surface to answer.
    assert_eq!(condition("all").facts(), MediaFacts::empty());
    assert!(condition("screen").matches(MediaEnvironment::default()));
    assert!(!condition("print").matches(MediaEnvironment::default()));
    assert!(condition("not print").matches(MediaEnvironment::default()));
    assert!(!condition("not screen").matches(MediaEnvironment::default()));
    assert!(
        !condition("speech and (min-width: 1px)").matches(sized(800.0, 600.0)),
        "a type nothing shows leaves the condition it carries unasked"
    );
    assert_eq!(
        condition("only screen and (min-width: 600px)"),
        condition("(min-width: 600px)"),
        "`only` asks a reader that understands media queries, which this one is"
    );
}

#[test]
fn conditions_combine_with_and_or_and_not() {
    let both = condition("(min-width: 600px) and (max-width: 900px)");
    assert!(both.matches(sized(800.0, 600.0)));
    assert!(!both.matches(sized(1000.0, 600.0)));

    let either = condition("(max-width: 600px) or (min-width: 900px)");
    assert!(either.matches(sized(400.0, 600.0)));
    assert!(either.matches(sized(1000.0, 600.0)));
    assert!(!either.matches(sized(800.0, 600.0)));

    let negated = condition("not (min-width: 600px)");
    assert!(negated.matches(sized(400.0, 600.0)));
    assert!(!negated.matches(sized(800.0, 600.0)));

    let grouped = condition("((max-width: 600px) or (min-width: 900px)) and (hover: hover)");
    assert!(grouped.matches(sized(1000.0, 600.0)));
    assert!(!grouped.matches(sized(800.0, 600.0)));
}

#[test]
fn a_condition_states_the_facts_it_reads() {
    assert_eq!(condition("(min-width: 600px)").facts(), MediaFacts::VIEWPORT_WIDTH);
    assert_eq!(
        condition("(orientation: portrait)").facts(),
        MediaFacts::VIEWPORT_WIDTH | MediaFacts::VIEWPORT_HEIGHT
    );
    assert_eq!(
        condition("(min-width: 600px) and (pointer: fine)").facts(),
        MediaFacts::VIEWPORT_WIDTH | MediaFacts::POINTER
    );
    assert_eq!(
        condition("(prefers-reduced-motion: reduce)").facts(),
        MediaFacts::REDUCED_MOTION
    );
    assert_eq!(condition("(min-resolution: 2dppx)").facts(), MediaFacts::RESOLUTION);
}

#[test]
fn a_surface_reports_only_the_facts_that_moved() {
    let before = MediaEnvironment {
        viewport: Viewport {
            width: 800.0,
            height: 600.0,
        },
        ..Default::default()
    };
    let wider = MediaEnvironment {
        viewport: Viewport {
            width: 1200.0,
            height: 600.0,
        },
        ..before
    };

    assert_eq!(before.changed(before), MediaFacts::empty());
    assert_eq!(before.changed(wider), MediaFacts::VIEWPORT_WIDTH);
    assert_eq!(
        before.changed(MediaEnvironment {
            reduced_motion: true,
            ..before
        }),
        MediaFacts::REDUCED_MOTION
    );
}

#[test]
fn a_nested_block_asks_both_conditions() {
    let outer = condition("(min-width: 600px)");
    let inner = condition("(pointer: coarse)");
    let both = outer.and(&inner);

    let touch = MediaEnvironment {
        pointer: PointerPrecision::Coarse,
        viewport: Viewport {
            width: 800.0,
            height: 600.0,
        },
        ..Default::default()
    };
    assert!(both.matches(touch));
    assert!(!both.matches(MediaEnvironment {
        pointer: PointerPrecision::Fine,
        ..touch
    }));
    assert_eq!(
        both.facts(),
        MediaFacts::VIEWPORT_WIDTH | MediaFacts::POINTER,
        "a nested condition reads what both of its halves read"
    );
}

#[test]
fn a_condition_writes_itself_back_as_the_questions_it_asks() {
    // What a condition is written back as is what this parser reads, so a
    // condition stored outside the crate comes back asking the same thing.
    for written in [
        "(min-width: 600px)",
        "(max-height: 480px)",
        "(width: 600px)",
        "(orientation: landscape)",
        "(min-aspect-ratio: 1.5)",
        "(min-resolution: 2dppx)",
        "(pointer: coarse)",
        "(hover: none)",
        "(prefers-reduced-motion: reduce)",
        "(prefers-reduced-motion: no-preference)",
        "(width)",
        "(hover)",
        "all",
        "not all",
        "(min-width: 600px) and (pointer: fine)",
        "(max-width: 600px) or (min-width: 900px)",
        "not (min-width: 600px)",
        "((max-width: 600px) or (min-width: 900px)) and (hover: hover)",
    ] {
        let read = condition(written);
        assert_eq!(read.to_string(), written, "`{written}` is canonical");
        assert_eq!(condition(&read.to_string()), read);
    }

    assert_eq!(
        condition("screen and (min-width: 40em)").to_string(),
        "(min-width: 640px)",
        "what a condition asks is written back, not the spelling it arrived in"
    );
    assert_eq!(condition("print").to_string(), "not all");
}

#[test]
fn a_condition_the_grammar_cannot_read_is_refused() {
    for written in [
        "(min-width: 600)",
        "(min-width: 50%)",
        "(min-width: -1px)",
        "(min-width: 1e38em)",
        "(resolution: -2dppx)",
        "(min-width)",
        "(min-pointer: fine)",
        "(pointer: mouse)",
        "(colour: 8)",
        "(min-width: 600px) and (hover: hover) or (pointer: fine)",
        "screen and (min-width: 600px) or (pointer: fine)",
        "(min-width: 600px) (max-width: 900px)",
        "(width < = 600px)",
        "(min-width >= 600px)",
        "(400px < width > 800px)",
        "(400px = width = 800px)",
        "(orientation >= landscape)",
        "(prefers-color-scheme: sepia)",
        "(prefers-color-scheme = dark)",
        "not",
        "",
    ] {
        assert!(
            parse_media_condition(written).is_err(),
            "`{written}` states no condition this runtime can answer"
        );
    }
}

#[test]
fn prefers_color_scheme_matches_surface_scheme_and_tracks_facts() {
    let dark_query = condition("(prefers-color-scheme: dark)");
    let light_query = condition("(prefers-color-scheme: light)");
    let any_query = condition("(prefers-color-scheme)");
    assert_eq!(dark_query.facts(), MediaFacts::COLOR_SCHEME);
    assert_eq!(any_query.facts(), MediaFacts::COLOR_SCHEME);

    let light = MediaEnvironment::default();
    let dark = MediaEnvironment {
        color_scheme: ColorScheme::Dark,
        ..Default::default()
    };
    assert!(light_query.matches(light));
    assert!(!dark_query.matches(light));
    assert!(dark_query.matches(dark));
    assert!(!light_query.matches(dark));
    assert!(any_query.matches(light) && any_query.matches(dark));
    assert_eq!(light.changed(dark), MediaFacts::COLOR_SCHEME);
    assert_eq!(dark_query.to_string(), "(prefers-color-scheme: dark)");
    assert_eq!(condition(&dark_query.to_string()), dark_query);
}

#[test]
fn level_4_range_syntax_evaluates_bounds_and_chained_ranges() {
    let ge = condition("(width >= 600px)");
    assert!(!ge.matches(sized(599.0, 600.0)));
    assert!(ge.matches(sized(600.0, 600.0)));

    let gt = condition("(width > 600px)");
    assert!(!gt.matches(sized(600.0, 600.0)));
    assert!(gt.matches(sized(601.0, 600.0)));
    assert_eq!(gt.to_string(), "(width > 600px)");
    assert_eq!(condition(&gt.to_string()), gt);

    let lt = condition("(height < 400px)");
    assert!(lt.matches(sized(600.0, 399.0)));
    assert!(!lt.matches(sized(600.0, 400.0)));
    assert_eq!(lt.to_string(), "(height < 400px)");

    let eq = condition("(600px = width)");
    assert!(eq.matches(sized(600.0, 600.0)));
    assert!(!eq.matches(sized(601.0, 600.0)));

    let between = condition("(400px < width < 800px)");
    assert!(!between.matches(sized(400.0, 600.0)));
    assert!(between.matches(sized(401.0, 600.0)));
    assert!(between.matches(sized(799.0, 600.0)));
    assert!(!between.matches(sized(800.0, 600.0)));
    assert_eq!(condition(&between.to_string()), between);

    let descending = condition("(800px >= width > 400px)");
    assert!(!descending.matches(sized(400.0, 600.0)));
    assert!(descending.matches(sized(401.0, 600.0)));
    assert!(descending.matches(sized(800.0, 600.0)));
    assert!(!descending.matches(sized(801.0, 600.0)));

    let aspect = condition("(16/9 <= aspect-ratio <= 2/1)");
    assert!(!aspect.matches(sized(1280.0, 1024.0)));
    assert!(aspect.matches(sized(1920.0, 1080.0)));
    assert!(aspect.matches(sized(1600.0, 800.0)));
    assert!(!aspect.matches(sized(2000.0, 800.0)));

    let res = condition("(resolution > 1.5dppx)");
    assert!(!res.matches(MediaEnvironment::default()));
    assert!(res.matches(MediaEnvironment {
        resolution: 2.0,
        ..Default::default()
    }));
}

#[test]
fn forgiving_comma_lists_preserve_valid_media_queries() {
    assert_eq!(
        condition("(unknown: 1), (width >= 600px)").to_string(),
        "(min-width: 600px)"
    );
    assert_eq!(
        condition("(min-width: 600px), (bad syntax)").to_string(),
        "(min-width: 600px)"
    );
    assert_eq!(condition("(bad1), (bad2)").to_string(), "not all");
}

include!("container.rs");
include!("safe_area.rs");
