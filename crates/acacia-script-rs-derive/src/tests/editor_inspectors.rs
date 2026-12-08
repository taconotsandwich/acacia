use super::*;
use quote::quote;

#[test]
fn component_editor_and_field_drawer_expand_declarations() {
    let component = expand(
        quote!("acme::Health"),
        quote!(
            impl ComponentEditor for HealthEditor {}
        ),
        false,
    )
    .to_string();
    assert!(!component.contains("compile_error"), "{component}");
    assert!(component.contains("__ACACIA_EDITOR_DECLARATION"), "{component}");
    assert!(component.contains("\"acme::Health\""), "{component}");
    assert!(component.contains("EDITOR_INSPECTOR_FACTORIES"), "{component}");

    let drawer = field_drawer(
        quote!(RangeAttr),
        quote!(
            impl FieldDrawer for RangeDrawer {}
        ),
    )
    .to_string();
    assert!(!drawer.contains("compile_error"), "{drawer}");
    assert!(drawer.contains("FieldDrawer"), "{drawer}");
    assert!(drawer.contains("OneFieldDrawerPerAttributeAtThisLevel"), "{drawer}");

    let invalid = expand(
        quote!("acme::Health"),
        quote!(
            struct NotAnImpl;
        ),
        false,
    )
    .to_string();
    assert!(invalid.contains("compile_error"), "{invalid}");
}
