// -----------------------------------------------------------------------
// Conditions about the strips of the surface the platform draws over
// -----------------------------------------------------------------------

/// A surface with a notch `top` pixels deep and a home indicator `bottom`
/// pixels deep, laid out in an ordinary phone-sized box.
fn covered(top: f32, bottom: f32) -> MediaEnvironment {
    MediaEnvironment {
        viewport: Viewport {
            width: 390.0,
            height: 844.0,
        },
        safe_area: SafeArea {
            top,
            bottom,
            ..SafeArea::ZERO
        },
        ..Default::default()
    }
}

#[test]
fn a_safe_area_condition_compares_the_edge_it_names() {
    let notched = condition("(min-safe-area-inset-top: 20px)");
    assert!(notched.matches(covered(44.0, 34.0)));
    assert!(!notched.matches(covered(0.0, 34.0)));
    assert!(
        !notched.matches(MediaEnvironment {
            safe_area: SafeArea {
                left: 44.0,
                ..SafeArea::ZERO
            },
            ..covered(0.0, 0.0)
        }),
        "each edge answers for itself"
    );

    let shallow = condition("(max-safe-area-inset-bottom: 10px)");
    assert!(shallow.matches(covered(0.0, 0.0)));
    assert!(!shallow.matches(covered(0.0, 34.0)));

    let exact = condition("(safe-area-inset-top: 44px)");
    assert!(exact.matches(covered(44.0, 0.0)));
    assert!(!exact.matches(covered(43.0, 0.0)));
}

#[test]
fn a_safe_area_condition_written_without_a_value_asks_whether_anything_covers_it() {
    let any = condition("(safe-area-inset-bottom)");
    assert!(any.matches(covered(0.0, 34.0)));
    assert!(!any.matches(covered(44.0, 0.0)));
}

#[test]
fn a_safe_area_condition_reads_the_safe_area_and_nothing_else() {
    assert_eq!(
        condition("(min-safe-area-inset-left: 1px)").facts(),
        MediaFacts::SAFE_AREA
    );
    assert_eq!(
        condition("(min-width: 600px) and (safe-area-inset-top)").facts(),
        MediaFacts::VIEWPORT_WIDTH | MediaFacts::SAFE_AREA
    );
}

#[test]
fn a_surface_reports_the_safe_area_as_one_fact() {
    // The four insets arrive in one report from the platform, so a change to
    // any of them is the same fact moving.
    let before = covered(0.0, 0.0);
    assert_eq!(before.changed(before), MediaFacts::empty());
    assert_eq!(before.changed(covered(44.0, 0.0)), MediaFacts::SAFE_AREA);
    assert_eq!(before.changed(covered(0.0, 34.0)), MediaFacts::SAFE_AREA);
    assert_eq!(
        covered(44.0, 34.0).changed(covered(44.0, 34.0)),
        MediaFacts::empty()
    );
}

#[test]
fn a_safe_area_condition_writes_itself_back_as_the_question_it_asks() {
    for written in [
        "(min-safe-area-inset-top: 20px)",
        "(max-safe-area-inset-right: 8px)",
        "(safe-area-inset-bottom: 34px)",
        "(safe-area-inset-left)",
    ] {
        let read = condition(written);
        assert_eq!(read.to_string(), written, "`{written}` is canonical");
        assert_eq!(condition(&read.to_string()), read);
    }
}

#[test]
fn a_box_inside_the_document_is_not_asked_what_the_surface_covers() {
    // A container answers about its own size. What the platform draws over is
    // a fact about the surface, which no box inside the document reports.
    for written in [
        "(safe-area-inset-top)",
        "(min-safe-area-inset-top: 20px)",
        "card (min-safe-area-inset-top: 20px)",
    ] {
        assert!(
            crate::parser::parse_container_condition(written).is_err(),
            "`{written}` asks a container something only the surface answers"
        );
    }
}

#[test]
fn an_edge_that_is_not_one_of_the_four_is_refused() {
    for written in [
        "(safe-area-inset-start)",
        "(safe-area-inset)",
        "(min-safe-area-inset-top: 20)",
    ] {
        assert!(
            parse_media_condition(written).is_err(),
            "`{written}` states no condition this runtime can answer"
        );
    }
}
