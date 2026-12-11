use super::*;
/// A surface whose insets are `top`, `right`, `bottom` and `left`.
fn insets(top: f32, right: f32, bottom: f32, left: f32) -> SafeArea {
    SafeArea {
        top,
        right,
        bottom,
        left,
    }
}

/// `css` with its environment values answered by `safe_area`.
fn answered(css: &str, safe_area: SafeArea) -> Result<(String, bool), EnvError> {
    substitute(css, safe_area, 0.0).map(|(css, read)| (css.into_owned(), read.safe_area))
}

#[test]
fn keyboard_inset_bottom_is_answered_and_tracked() {
    let (css, read) = substitute("calc(16px + env(keyboard-inset-bottom))", SafeArea::ZERO, 240.0).unwrap();
    assert_eq!(css, "calc(16px + 240px)");
    assert!(read.keyboard_inset);
    assert!(!read.safe_area);
}

#[test]
fn each_inset_is_answered_by_its_own_edge() {
    let surface = insets(44.0, 8.0, 34.0, 16.0);
    for (written, expected) in [
        ("env(safe-area-inset-top)", "44px"),
        ("env(safe-area-inset-right)", "8px"),
        ("env(safe-area-inset-bottom)", "34px"),
        ("env(safe-area-inset-left)", "16px"),
    ] {
        assert_eq!(answered(written, surface).unwrap().0, expected);
    }
}

#[test]
fn an_answer_is_written_where_the_function_stood() {
    let surface = insets(44.0, 0.0, 0.0, 16.0);
    assert_eq!(
        answered("env(safe-area-inset-top) 12px env(safe-area-inset-left)", surface)
            .unwrap()
            .0,
        "44px 12px 16px",
        "the rest of the stream is left exactly as it was written"
    );
}

#[test]
fn an_inset_is_answered_at_any_depth() {
    let surface = insets(44.0, 0.0, 0.0, 0.0);
    assert_eq!(
        answered("calc(env(safe-area-inset-top) + 8px)", surface).unwrap().0,
        "calc(44px + 8px)"
    );
}

#[test]
fn a_name_this_runtime_does_not_report_takes_its_fallback() {
    let surface = insets(44.0, 0.0, 0.0, 0.0);
    let (css, read) = answered("env(titlebar-area-height, 28px)", surface).unwrap();
    assert_eq!(css, "28px");
    assert!(
        !read,
        "a value that only took a fallback reads nothing the surface can change"
    );
}

#[test]
fn a_fallback_is_answered_in_its_turn() {
    let surface = insets(44.0, 0.0, 0.0, 0.0);
    let (css, read) = answered("env(titlebar-area-height, env(safe-area-inset-top))", surface).unwrap();
    assert_eq!(css, "44px");
    assert!(read, "the inset the fallback named is still an inset read");
}

#[test]
fn a_name_that_is_neither_reported_nor_given_a_fallback_is_refused() {
    assert_eq!(
        answered("env(titlebar-area-height)", SafeArea::ZERO),
        Err(EnvError::Unknown("titlebar-area-height".to_owned())),
        "nothing can be written for it, so the declaration says so instead"
    );
}

#[test]
fn an_env_that_names_nothing_is_refused() {
    for written in ["env()", "env(12px)", "env(safe-area-inset-top 8px)"] {
        assert_eq!(
            answered(written, SafeArea::ZERO),
            Err(EnvError::Malformed),
            "`{written}` is not an environment value"
        );
    }
}

#[test]
fn a_stream_that_asks_the_surface_nothing_is_left_alone() {
    let (css, read) = answered("1px solid red", insets(44.0, 0.0, 0.0, 0.0)).unwrap();
    assert_eq!(css, "1px solid red");
    assert!(!read);
    assert!(!uses("1px solid red").unwrap());
    assert!(uses("padding-top: env(safe-area-inset-top)").unwrap());
}

#[test]
fn a_name_is_read_however_it_is_capitalized() {
    assert_eq!(
        answered("ENV(Safe-Area-Inset-Top)", insets(44.0, 0.0, 0.0, 0.0))
            .unwrap()
            .0,
        "44px"
    );
}

#[test]
fn keyboard_inset_bottom_tracks_computed_dependencies_and_case_insensitivity() {
    let (decls, diagnostics) = crate::parse_inline_style_with_diagnostics("width: ENV(Keyboard-Inset-Bottom)");
    assert!(
        diagnostics.is_empty() && !decls.is_empty(),
        "env(keyboard-inset-bottom) declaration parses"
    );
    assert_eq!(decls.len(), 1);
    let ctx = crate::units::Context {
        keyboard_inset_bottom: 184.0,
        ..crate::units::Context::default()
    };
    let computed = decls[0]
        .value
        .compute(&crate::custom::CustomProperties::default(), &ctx)
        .expect("deferred env computes cleanly");
    assert!(
        computed.dependencies.keyboard_inset(),
        "reading env(keyboard-inset-bottom) must record the keyboard_inset dependency"
    );
    assert!(
        !computed.dependencies.safe_area(),
        "keyboard_inset dependency must stay isolated from safe_area"
    );
    assert_eq!(
        computed.value.as_ref(),
        &crate::CssProperty::Width(crate::LengthPercentageAuto::Px(184.0))
    );
}
