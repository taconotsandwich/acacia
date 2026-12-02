use super::*;
use crate::parser::parse_stylesheet;

/// An environment with `values` in scope.
fn scope(values: &[(&str, &str)]) -> Arc<CustomProperties> {
    Arc::new(CustomProperties {
        values: values
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect(),
    })
}

/// The custom properties the first rule of `css` declares, resolved against an
/// environment that has `inherited` in scope.
fn environment_of(inherited: &[(&str, &str)], css: &str) -> Arc<CustomProperties> {
    let sheet = parse_stylesheet(css).expect("test css must parse");
    let declared = declared_by(&sheet.rules[0].declarations);
    environment(&scope(inherited), &declared)
}

fn declared_by(declarations: &[crate::specified::Declaration]) -> BTreeMap<&str, &SpecifiedValue> {
    declarations
        .iter()
        .filter_map(|declaration| {
            declaration
                .value
                .custom_property()
                .map(|name| (name, &declaration.value))
        })
        .collect()
}

/// `css` with every `var()` replaced from `values`.
fn substituted(values: &[(&str, &str)], css: &str) -> Result<String, SubstitutionError> {
    substitute(css, &mut |name| {
        values
            .iter()
            .find(|(candidate, _)| *candidate == name)
            .map(|(_, value)| (*value).to_owned())
    })
}

#[test]
fn a_var_takes_the_token_stream_its_custom_property_stands_for() {
    assert_eq!(
        substituted(&[("--accent", "#ff0000")], "1px solid var(--accent)").unwrap(),
        "1px solid  #ff0000 "
    );
}

#[test]
fn a_var_for_a_name_that_stands_for_nothing_takes_its_fallback() {
    assert_eq!(
        substituted(&[], "var(--gap, 4px)").unwrap(),
        "  4px ",
        "a fallback is used exactly when the name stands for nothing"
    );
    assert_eq!(
        substituted(&[("--gap", "8px")], "var(--gap, 4px)").unwrap(),
        " 8px ",
        "a name that stands for something is not overridden by its fallback"
    );
}

#[test]
fn a_fallback_may_itself_read_a_custom_property() {
    assert_eq!(
        substituted(&[("--fallback", "12px")], "var(--gap, var(--fallback))").unwrap(),
        "   12px  "
    );
}

#[test]
fn a_var_with_no_value_and_no_fallback_is_unresolved() {
    assert_eq!(
        substituted(&[], "var(--gap)"),
        Err(SubstitutionError::Unresolved("--gap".to_owned()))
    );
}

#[test]
fn a_var_nested_in_another_function_is_substituted_where_it_is_written() {
    assert_eq!(
        substituted(&[("--x", "4px")], "rgb(1, 2, 3) inset var(--x)").unwrap(),
        "rgb(1, 2, 3) inset  4px "
    );
}

#[test]
fn a_var_that_names_no_custom_property_is_malformed() {
    for css in ["var()", "var(gap)", "var(--a --b)"] {
        assert_eq!(
            references(css),
            Err(SubstitutionError::Malformed),
            "`{css}` is not a var() reference"
        );
    }
}

#[test]
fn the_names_a_value_reads_include_the_ones_only_a_fallback_names() {
    assert_eq!(
        references("var(--a) var(--b, var(--c)) var(--a)").unwrap(),
        ["--a", "--b", "--c"],
        "each name is read once, in the order it is written"
    );
    assert!(references("1px solid red").unwrap().is_empty());
}

#[test]
fn a_declared_custom_property_shadows_the_one_it_inherited() {
    let environment = environment_of(&[("--accent", "red")], ".x { --accent: blue; }");

    assert_eq!(environment.get("--accent"), Some("blue"));
}

#[test]
fn a_declared_custom_property_may_read_what_it_inherited() {
    let environment = environment_of(&[("--base", "4px")], ".x { --gap: var(--base); }");

    assert_eq!(environment.get("--base"), Some("4px"));
    assert_eq!(environment.get("--gap"), Some(" 4px "));
}

#[test]
fn declared_custom_properties_read_each_other_whatever_order_they_are_written_in() {
    let environment = environment_of(&[], ".x { --gap: var(--base); --base: 4px; }");

    assert_eq!(environment.get("--gap"), Some(" 4px "));
}

#[test]
fn a_custom_property_that_reads_itself_stands_for_nothing() {
    let environment = environment_of(&[("--a", "red")], ".x { --a: var(--a); }");

    assert_eq!(
        environment.get("--a"),
        None,
        "the cycle is refused, and refusing it does not fall back on what was inherited"
    );
}

#[test]
fn every_custom_property_in_a_cycle_stands_for_nothing() {
    let environment = environment_of(&[], ".x { --a: var(--b); --b: var(--a); }");

    assert_eq!(environment.get("--a"), None);
    assert_eq!(environment.get("--b"), None);
}

#[test]
fn a_cycle_reached_only_through_a_fallback_is_still_a_cycle() {
    let environment = environment_of(&[], ".x { --a: var(--b, blue); --b: var(--a); }");

    assert_eq!(
        environment.get("--a"),
        None,
        "a name a fallback reads is read, whether or not the fallback is used"
    );
    assert_eq!(environment.get("--b"), None);
}

#[test]
fn a_custom_property_outside_a_cycle_survives_one() {
    let environment = environment_of(&[], ".x { --a: var(--b); --b: var(--a); --c: 4px; }");

    assert_eq!(environment.get("--c"), Some("4px"));
}

#[test]
fn an_element_that_declares_nothing_keeps_the_environment_it_inherited() {
    let inherited = scope(&[("--a", "red")]);
    let kept = environment(&inherited, &BTreeMap::new());

    assert!(
        Arc::ptr_eq(&inherited, &kept),
        "a subtree that declares nothing shares one environment"
    );
}

#[test]
fn an_element_whose_declarations_say_what_it_inherited_keeps_that_environment() {
    let sheet = parse_stylesheet(".x { --a: red; }").expect("test css must parse");
    let declared = declared_by(&sheet.rules[0].declarations);
    let inherited = scope(&[("--a", "red")]);
    let kept = environment(&inherited, &declared);

    assert!(
        Arc::ptr_eq(&inherited, &kept),
        "a declaration that changes nothing must not look like a change"
    );
}

#[test]
fn the_names_two_environments_disagree_on_are_the_ones_that_changed() {
    let before = scope(&[("--a", "1px"), ("--b", "red")]);
    let after = scope(&[("--b", "blue"), ("--c", "2px")]);

    assert_eq!(before.difference(&after), ["--a", "--b", "--c"]);
    assert!(before.difference(&before).is_empty());
}

#[test]
fn custom_properties_honor_initial_inherit_unset_and_revert() {
    let env = environment_of(
        &[("--a", "10px"), ("--b", "20px"), ("--c", "30px")],
        ".x { --a: initial; --b: inherit; --c: unset; }",
    );
    assert_eq!(env.get("--a"), None, "`initial` resets to guaranteed-invalid");
    assert_eq!(env.get("--b"), Some("20px"), "`inherit` keeps parent value");
    assert_eq!(env.get("--c"), Some("30px"), "`unset` inherits on custom properties");
}
