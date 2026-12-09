use super::*;
#[test]
fn tab_keys_and_disclosure_headers_are_unambiguous() {
    for markup in [
        "<acacia-tabs><acacia-tab>A</acacia-tab></acacia-tabs>",
        "<acacia-tabs><acacia-tab value='a'>A</acacia-tab><acacia-tab value='a'>B</acacia-tab></acacia-tabs>",
        "<acacia-tabs><acacia-tab value='a'>A</acacia-tab>\
         <acacia-tab-panel value='b'>B</acacia-tab-panel></acacia-tabs>",
        "<acacia-tabs><acacia-tab value='a'>A</acacia-tab>\
         <div value='a'>B</div></acacia-tabs>", // legacy-rejected-in-test
        "<acacia-tabs value='missing'><acacia-tab value='a'>A</acacia-tab></acacia-tabs>",
        "<details><p>Body</p></details>",
        "<details><summary>A</summary><summary>B</summary></details>",
        "<acacia-split-view><div></div></acacia-split-view>",
        "<acacia-split-view><div></div><div></div><div></div></acacia-split-view>",
        "<acacia-split-view>stray text<div></div><div></div></acacia-split-view>",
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
    let document = compile(
        "<acacia-tabs data-bind-selected-index='selected'><acacia-tab value='a'>A</acacia-tab>\
         <acacia-tab-panel value='a'>Body</acacia-tab-panel></acacia-tabs>\
         <details data-bind-expanded='expanded'><summary>Details</summary><div>Body</div></details>",
    )
    .unwrap();
    let bytes = document.to_bytes();
    acacia_ui_core::CompiledUiDocument::from_bytes(&bytes).unwrap();
}

#[test]
fn split_fraction_and_expansion_are_distinct_typed_bindings() {
    let compiled = compile(
        "<acacia-split-view data-bind-value='ratio' data-bind-expanded='expanded'>\
         <div></div><div></div></acacia-split-view>",
    )
    .unwrap();
    acacia_ui_core::CompiledUiDocument::from_bytes(&compiled.to_bytes()).unwrap();
    assert!(compile("<details data-bind-value='ratio'><summary>Details</summary></details>").is_err());
    assert!(compile("<div data-bind-expanded='expanded'></div>").is_err());
    assert!(
        compile(
            "<acacia-split-view data-bind-value='same' data-bind-expanded='same'>\
             <div></div><div></div></acacia-split-view>"
        )
        .is_err()
    );
}

#[test]
fn rejects_unprefixed_engine_element_names() {
    for tag in [
        "tabs",
        "tab",
        "split-view",
        "list-view",
        "tree-view",
        "vector-path",
        "input-prompt",
    ] {
        // legacy-rejected-in-test
        let errors = compile(&format!("<html><body><{tag}></{tag}></body></html>"))
            .expect_err("old unprefixed element must be rejected");
        assert!(
            errors
                .errors()
                .iter()
                .any(|error| error.kind == UiCompileErrorKind::UnknownElement { tag: tag.to_owned() }),
            "{tag}: {errors}"
        );
    }
}
