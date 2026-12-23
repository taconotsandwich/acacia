use super::*;
use quote::quote;

#[test]
fn serializable_object_preserves_key_attribute_without_non_serialized() {
    let tokens = expand(
        quote!(),
        quote!(
            struct Item {
                #[key = "custom"]
                value: i32,
            }
        ),
    )
    .to_string();
    assert!(!tokens.contains("compile_error"), "{tokens}");
    assert!(tokens.contains("TreeObject"), "{tokens}");
    assert!(tokens.contains("\"custom\""), "{tokens}");
}

#[test]
fn serializable_unit_enum_emits_variant_members() {
    let tokens = expand(
        quote!(),
        quote!(
            enum Mode {
                Fast,
                Slow,
            }
        ),
    )
    .to_string();
    assert!(!tokens.contains("compile_error"), "{tokens}");
    assert!(tokens.contains("\"Fast\""), "{tokens}");
    assert!(tokens.contains("\"Slow\""), "{tokens}");
}
