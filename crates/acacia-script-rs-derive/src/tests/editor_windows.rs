use super::*;
use quote::quote;

#[test]
fn editor_window_accepts_editor_window_impl_and_rejects_others() {
    let valid = expand(
        quote!(id = "acme.win"),
        quote!(
            impl EditorWindow for MyWin {}
        ),
    )
    .to_string();
    assert!(!valid.contains("compile_error"), "{valid}");
    assert!(valid.contains("DeclaredEditorWindow for MyWin"), "{valid}");

    let wrong_trait = expand(
        quote!(),
        quote!(
            impl OtherTrait for MyWin {}
        ),
    )
    .to_string();
    assert!(wrong_trait.contains("compile_error"), "{wrong_trait}");
}
