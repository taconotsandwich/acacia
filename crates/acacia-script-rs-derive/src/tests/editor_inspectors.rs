use super::*;
use quote::quote;

#[test]
fn component_editor_and_field_drawer_expand_declarations() {
    let component = expand(
        quote!("acme::Health", supports_multi_edit = true),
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
    assert!(component.contains("supports_multi_edit : true"), "{component}");
    assert!(!component.contains("default"), "{component}");

    let drawer = field_drawer(
        quote!(RangeAttr, supports_multi_edit = true),
        quote!(
            impl FieldDrawer for RangeDrawer {}
        ),
    )
    .to_string();
    assert!(!drawer.contains("compile_error"), "{drawer}");
    assert!(drawer.contains("FieldDrawer"), "{drawer}");
    assert!(drawer.contains("OneFieldDrawerPerAttributeAtThisLevel"), "{drawer}");
    assert!(drawer.contains("supports_multi_edit : true"), "{drawer}");
    assert!(!drawer.contains("default"), "{drawer}");

    let plain_drawer = field_drawer(
        quote!(RangeAttr),
        quote!(
            impl FieldDrawer for RangeDrawer {}
        ),
    )
    .to_string();
    assert!(plain_drawer.contains("supports_multi_edit : false"), "{plain_drawer}");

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
