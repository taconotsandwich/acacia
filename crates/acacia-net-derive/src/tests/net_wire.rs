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
            "struct Loop { inner: Loop }",
            "only through a Vec or Option",
        ),
        (
            "struct Loop { inner: Box<Self> }",
            "only through a Vec or Option",
        ),
        (
            "struct Grid { cells: Vec<Vec<u32>> }",
            "Vec directly inside a Vec",
        ),
        (
            "struct Named { #[net_wire(rename = \"X\")] x: u32 }",
            "expected `name",
        ),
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
    let expanded = expand(tree).unwrap().to_string();
    assert!(
        expanded.contains("\"struct<Value:i32,Kids:seq<back<0>>,Parent:option<back<0>>>\""),
        "{expanded}"
    );
    assert!(expanded.contains("RecursionGuard"), "{expanded}");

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
