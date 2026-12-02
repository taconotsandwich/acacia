use super::*;
#[test]
fn tab_keys_and_disclosure_headers_are_unambiguous() {
    for markup in [
        "<tabs><tab>A</tab></tabs>",
        "<tabs><tab value='a'>A</tab><tab value='a'>B</tab></tabs>",
        "<tabs><tab value='a'>A</tab><panel value='b'>B</panel></tabs>",
        "<tabs value='missing'><tab value='a'>A</tab></tabs>",
        "<details><p>Body</p></details>",
        "<details><summary>A</summary><summary>B</summary></details>",
        "<split-view><panel></panel></split-view>",
        "<split-view><panel></panel><panel></panel><panel></panel></split-view>",
        "<split-view>stray text<panel></panel><panel></panel></split-view>",
    ] {
        let errors = compile(markup).unwrap_err();
        assert!(
            errors
                .errors()
                .iter()
                .any(|error| matches!(error.kind, UiCompileErrorKind::InvalidPanel { .. })),
            "{markup}: {errors}"
        );
    }
}

#[test]
fn intrinsic_tab_selection_and_details_boolean_values_compile() {
    let document = compile("<tabs data-bind-selected-index='selected'><tab value='a'>A</tab><panel value='a'>Body</panel></tabs><details data-bind-expanded='expanded'><summary>Details</summary><panel>Body</panel></details>").unwrap();
    let bytes = document.to_bytes();
    acacia_ui_core::CompiledUiDocument::from_bytes(&bytes).unwrap();
}

#[test]
fn split_fraction_and_expansion_are_distinct_typed_bindings() {
    let compiled = compile(
        "<split-view data-bind-value='ratio' data-bind-expanded='expanded'><panel></panel><panel></panel></split-view>",
    )
    .unwrap();
    acacia_ui_core::CompiledUiDocument::from_bytes(&compiled.to_bytes()).unwrap();
    assert!(compile("<details data-bind-value='ratio'><summary>Details</summary></details>").is_err());
    assert!(compile("<div data-bind-expanded='expanded'></div>").is_err());
    assert!(
        compile(
            "<split-view data-bind-value='same' data-bind-expanded='same'><panel></panel><panel></panel></split-view>"
        )
        .is_err()
    );
}
