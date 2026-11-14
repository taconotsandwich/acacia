use super::*;

#[test]
fn types_csharp_cannot_hand_write_are_rejected() {
    for (source, reason) in [
        ("struct Packed<T> { a: T }", "cannot be generic"),
        (
            "struct Packed where u8: Copy { a: u8 }",
            "cannot be generic",
        ),
        ("enum Packed { A }", "are structs"),
        ("union Packed { a: u8 }", "are structs"),
        (
            "#[net_serializable(rename = \"X\")] struct Packed;",
            "expected `name",
        ),
        (
            "#[net_serializable(name = \"\")] struct Packed;",
            "cannot be empty",
        ),
        ("#[net_serializable(name = 1)] struct Packed;", "expected"),
    ] {
        let input = syn::parse_str::<DeriveInput>(source).unwrap();
        let error = expand(input).unwrap_err().to_string();
        assert!(error.contains(reason), "{source}: {error}");
    }
}

#[test]
fn the_signature_names_the_csharp_type() {
    let named = syn::parse_quote! {
        #[net_serializable(name = "Game.Packed")]
        struct Packed { level: u8 }
    };
    let expanded = expand(named).unwrap().to_string();
    assert!(
        expanded.contains("WireShape :: Text (\"netserializable<Game.Packed>\")"),
        "{expanded}"
    );
    for element in ["VecElement for Packed", "OptionElement for Packed"] {
        assert!(expanded.contains(element), "{element}: {expanded}");
    }

    let unnamed = syn::parse_quote!(
        struct Packed(u8);
    );
    let expanded = expand(unnamed).unwrap().to_string();
    assert!(
        expanded.contains(
            "concat ! (\"netserializable<\" , module_path ! () , \"::\" , stringify ! (Packed) , \">\")"
        ),
        "{expanded}"
    );
}

#[test]
fn serde_hands_the_value_to_its_own_codec() {
    let packed = syn::parse_quote!(
        struct Packed;
    );
    let expanded = expand(packed).unwrap().to_string();
    for call in [
        ":: acacia_net :: rpc :: net_serializable :: serialize (self , serializer)",
        ":: acacia_net :: rpc :: net_serializable :: deserialize (deserializer)",
    ] {
        assert!(expanded.contains(call), "{call}: {expanded}");
    }
}
