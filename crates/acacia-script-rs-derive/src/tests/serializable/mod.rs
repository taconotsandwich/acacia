use super::*;
use quote::quote;

#[test]
fn a_struct_stores_its_fields_under_their_own_names() {
    let tokens = expand(
        quote!(),
        quote!(
            #[formerly_named("Game.Thing")]
            struct Item {
                #[formerly_named("amount")]
                value: i32,
            }
        ),
    )
    .to_string();
    assert!(!tokens.contains("compile_error"), "{tokens}");
    assert!(tokens.contains("TreeObject"), "{tokens}");
    for name in ["\"value\"", "\"amount\"", "\"Game.Thing\""] {
        assert!(tokens.contains(name), "{name}: {tokens}");
    }
}

#[test]
fn a_type_argument_or_a_marker_that_is_not_one_is_refused() {
    let item = quote!(
        struct Item {
            value: i32,
        }
    );
    for argument in [quote!(rename_all = "camelCase"), quote!(formerly_named("Game.Thing"))] {
        let tokens = expand(argument, item.clone()).to_string();
        assert!(tokens.contains("takes `name ="), "{tokens}");
    }
    let tokens = expand(
        quote!(),
        quote!(
            #[formerly_named("Game.Mode")]
            enum Mode {
                Fast,
            }
        ),
    )
    .to_string();
    assert!(tokens.contains("an enum takes only `name`"), "{tokens}");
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
