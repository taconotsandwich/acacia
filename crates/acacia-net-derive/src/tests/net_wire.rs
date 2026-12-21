use super::*;

#[test]
fn types_without_a_c_sharp_layout_are_rejected() {
    for (source, reason) in [
        ("struct Pair<T> { a: T }", "cannot be generic"),
        ("struct Pair(u32, u32);", "need named fields"),
        ("struct Unit;", "need named fields"),
        ("enum Shape { Circle(f32) }", "cannot carry fields"),
        ("enum Never {}", "at least one variant"),
        ("enum Signed { Low = -1 }", "integer literals"),
        ("enum Computed { High = 1 << 2 }", "integer literals"),
        ("enum Wide { Max = 4294967295, Past }", "integer literals"),
        ("struct Named { #[net_wire(rename = \"X\")] x: u32 }", "expected `name"),
        ("#[net_wire(flags)] struct Bits { value: u32 }", "only a fieldless enum"),
        ("#[net_wire(payload, flags)] enum Mixed { A }", "choose a single"),
        ("#[net_wire(flag)] enum Bits { On = 1 }", "expected `flags`"),
    ] {
        let input = syn::parse_str::<DeriveInput>(source).unwrap();
        let error = expand(input).unwrap_err().to_string();
        assert!(error.contains(reason), "{source}: {error}");
    }
}

#[test]
fn signatures_use_the_c_sharp_names_and_values() {
    let tree = syn::parse_quote! {
        struct Node {
            value: i32,
            #[net_wire(name = "Kids")]
            children: Vec<Self>,
        }
    };
    let expanded = expand(tree)
        .unwrap()
        .to_string()
        .replace(":: acacia_net :: __private :: ", "");
    // One impl, whose static names each field's shape by its function,
    // with `Self` named as the struct, since the static cannot name it.
    assert_eq!(expanded.matches("impl NetWire for Node").count(), 1);
    for field in [
        "(\"Value\" , < i32 as RpcWire > :: shape)",
        "(\"Kids\" , < Vec < Node > as RpcWire > :: shape)",
    ] {
        assert!(expanded.contains(field), "{field}: {expanded}");
    }
    assert!(
        expanded.contains("static __SHAPE : WireStruct = WireStruct :: new"),
        "{expanded}"
    );
    assert!(
        expanded.contains("writer_with_struct (w , & __SHAPE")
            && expanded.contains("reader_with_struct (r , & __SHAPE"),
        "{expanded}"
    );
    let mode = syn::parse_quote! {
        enum Mode { Fast = 4, Slow = 1, #[net_wire(name = "Idle")] Resting, Off = 9 }
    };
    let expanded = expand(mode).unwrap().to_string();
    assert!(expanded.contains("\"enum<Slow=1,Idle=2,Fast=4,Off=9>\""), "{expanded}");
}

#[test]
fn field_names_become_pascal_case() {
    for (rust, c_sharp) in [("hp", "Hp"), ("max_hp", "MaxHp"), ("r#type", "Type"), ("a_b_c", "ABC")] {
        let ident = syn::parse_str::<Ident>(rust).unwrap();
        assert_eq!(pascal_case(&ident), c_sharp);
    }
}

#[test]
fn a_flags_enum_names_its_members_and_mask_as_c_sharp_does() {
    let access = syn::parse_quote! {
        #[net_wire(flags)]
        enum Access { Write = 2, None = 0, Read = 1, #[net_wire(name = "Both")] All = 3, Shared = 128 }
    };
    let expanded = expand(access).unwrap().to_string();
    assert!(
        expanded.contains("\"flags<None=0,Read=1,Write=2,Both=3,Shared=128>\""),
        "{expanded}"
    );
    assert!(expanded.contains("const MASK : u32 = 131u32"), "{expanded}");
    assert!(expanded.contains("NetFlags for Access"), "{expanded}");
    assert!(!expanded.contains("NetWire for Access"), "{expanded}");
}

#[test]
fn typed_messages_require_a_concrete_identity_and_a_payload() {
    for input in [
        syn::parse_quote!(
            struct Input<T>(T);
        ),
        syn::parse_quote!(
            struct Input
            where
                u8: Copy;
        ),
    ] {
        let error = crate::expand_message(&input, "net_message", None).unwrap_err();
        assert!(error.to_string().contains("provide their own NetMessage type id"));
    }
    let union = syn::parse_quote!(union Value { value: i32 });
    assert!(
        crate::expand_message(&union, "net_message", None)
            .unwrap_err()
            .to_string()
            .contains("unions")
    );
}

#[test]
fn typed_enum_variants_write_the_postcard_tag_before_their_fields() {
    let input = syn::parse_quote! {
        #[server_rpc(compress, namespace = "Game")]
        enum Command { Stop, Move(i32, i32), Target { entity: Entity } }
    };
    let tokens = crate::expand_message(&input, "server_rpc", Some(quote!(ServerRpcMarker))).unwrap();
    let body = tokens.to_string().replace(":: acacia_net :: __private :: ", "");
    for fragment in [
        "impl ServerRpcMarker for Command",
        "from_type_name (\"Game.Command\")",
        "COMPRESS : bool = true",
        "write_u32 (0u32)",
        "write_u32 (1u32) ; NetWire :: encode (__field0 , w) ? ; NetWire :: encode (__field1 , w)",
        "2u32 => Self :: Target { entity : NetWire :: decode (r) ?",
    ] {
        assert!(body.contains(fragment), "{fragment}: {body}");
    }
}

#[test]
fn payload_structs_carry_the_generic_codec_bound_without_a_signature() {
    let input = syn::parse_quote! {
        #[net_wire(payload)]
        struct Envelope<T> { seq: u32, payload: T }
    };
    let tokens = expand(input)
        .unwrap()
        .to_string()
        .replace(":: acacia_net :: __private :: ", "");
    assert!(
        tokens.contains("impl < T : NetWire > NetWire for Envelope < T >"),
        "{tokens}"
    );
    assert!(tokens.contains("NetWire :: encode (& self . payload , w)"), "{tokens}");
    assert!(!tokens.contains("RpcWire"));
}
