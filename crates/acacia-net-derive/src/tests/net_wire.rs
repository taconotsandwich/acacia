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
        (
            "struct Grid { cells: Vec<Vec<u32>> }",
            "Vec directly inside a Vec",
        ),
        (
            "struct Named { #[net_wire(rename = \"X\")] x: u32 }",
            "expected `name",
        ),
        (
            "#[net_wire(flags)] struct Bits { value: u32 }",
            "only a fieldless enum",
        ),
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
            children: Vec<Node>,
            parent: Option<Box<Self>>,
        }
    };
    let expanded = expand(tree)
        .unwrap()
        .to_string()
        .replace(":: acacia_net :: rpc :: wire :: ", "");
    // One impl per level, each holding the fields one level down, with
    // `Self` named as the struct, since the static that holds the shape
    // cannot name it.
    assert_eq!(expanded.matches("impl NetWire < Up <").count(), 33);
    for field in [
        "(\"Value\" , & WireShape :: Text (\"i32\"))",
        "(\"Kids\" , & WireShape :: Seq (< Node as NetWire < Floor >> :: SHAPE))",
        "(\"Parent\" , & WireShape :: Option (< Node as NetWire < Floor >> :: SHAPE))",
    ] {
        assert!(expanded.contains(field), "{field}: {expanded}");
    }
    assert!(expanded.contains("static SHAPE"), "{expanded}");
    assert!(
        expanded.contains("const _ : bool = reaches_itself (< Node as NetWire > :: SHAPE)"),
        "{expanded}"
    );
    assert!(
        expanded.contains("RecursionGuard :: enter_struct :: < Self >"),
        "{expanded}"
    );
    let mode = syn::parse_quote! {
        enum Mode { Fast = 4, Slow = 1, #[net_wire(name = "Idle")] Resting, Off = 9 }
    };
    let expanded = expand(mode).unwrap().to_string();
    assert!(
        expanded.contains("\"enum<Slow=1,Idle=2,Fast=4,Off=9>\""),
        "{expanded}"
    );
}

#[test]
fn field_names_become_pascal_case() {
    for (rust, c_sharp) in [
        ("hp", "Hp"),
        ("max_hp", "MaxHp"),
        ("r#type", "Type"),
        ("a_b_c", "ABC"),
    ] {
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
