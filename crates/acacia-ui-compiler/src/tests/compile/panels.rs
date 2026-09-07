use super::*;

#[test]
fn tab_keys_and_disclosure_headers_are_unambiguous() {
    for markup in [
        "<tabs><tab>A</tab></tabs>",
        "<tabs><tab value='a'>A</tab><tab value='a'>B</tab></tabs>",
        "<tabs><tab value='a'>A</tab><panel value='b'>B</panel></tabs>",
        "<tabs value='missing'><tab value='a'>A</tab></tabs>",
        "<foldout><panel>Body</panel></foldout>",
        "<foldout><header>A</header><header>B</header></foldout>",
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
fn intrinsic_tab_selection_and_foldout_boolean_values_compile() {
    let document = compile("<tabs data-bind-selected-index='selected'><tab value='a'>A</tab><panel value='a'>Body</panel></tabs><foldout data-bind-value='expanded'><header>Details</header><panel>Body</panel></foldout>").unwrap();
    let bytes = document.to_bytes();
    acacia_ui_core::CompiledUiDocument::from_bytes(&bytes).unwrap();
}
