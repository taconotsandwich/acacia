use super::*;

/// The context of an element whose font size is `font_size` in a document
/// whose root font size is `root_font_size`.
fn context(font_size: f32, root_font_size: f32) -> Context {
    Context {
        font_size,
        root_font_size,
    }
}

/// `css` with its element-dependent units resolved on such an element.
fn resolved(css: &str, font_size: f32, root_font_size: f32) -> String {
    resolve(css, &context(font_size, root_font_size))
        .expect("the lengths must resolve")
        .0
        .into_owned()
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
    assert_eq!(resolved("2ex 3px 4%", 20.0, 20.0), "2ex 3px 4%");
    assert!(!dependencies("2ex").any());
}

#[test]
fn a_reading_says_which_units_it_used() {
    assert!(dependencies("2em").font());
    assert!(!dependencies("2em").root_font());
    assert!(dependencies("2rem").root_font());
    assert!(!dependencies("2rem").font());

    let both = dependencies("calc(1em + 1rem)");
    assert!(both.font() && both.root_font() && both.any());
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
    let both = font.union(root);
    assert!(both.font() && both.root_font());
    assert_eq!(both, root.union(font), "the union does not depend on order");
    assert!(!Dependencies::default().any());
}

#[test]
fn a_length_that_is_no_finite_pixel_count_is_refused() {
    assert_eq!(
        resolve("1e30em", &context(f32::MAX, 16.0)),
        Err(UnitError::NotFinite)
    );
}

#[test]
fn an_element_whose_font_size_is_the_initial_one_measures_em_at_that_size() {
    let context = Context::default();
    assert_eq!(context.font_size, INITIAL_FONT_SIZE);
    assert_eq!(context.root_font_size, INITIAL_FONT_SIZE);
    assert_eq!(resolve("1em", &context).unwrap().0, "16px");
}
