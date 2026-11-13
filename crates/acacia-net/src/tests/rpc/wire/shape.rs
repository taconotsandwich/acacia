use super::*;

const I32: fn() -> WireShape = || WireShape::Text("i32");

// a { Inner: seq<b> }, b { Inner: option<a> }.
static A: WireStruct = WireStruct::new(
    "a",
    &[("Inner", || WireShape::Seq(|| WireShape::Struct(&B)))],
);
static B: WireStruct = WireStruct::new(
    "b",
    &[("Inner", || WireShape::Option(|| WireShape::Struct(&A)))],
);

// outer { Inner: tree }, tree { Inner: seq<tree> }.
static OUTER: WireStruct = WireStruct::new("outer", &[("Inner", || WireShape::Struct(&TREE))]);
static TREE: WireStruct = WireStruct::new(
    "tree",
    &[("Inner", || WireShape::Seq(|| WireShape::Struct(&TREE)))],
);

// grid { Inner: seq<i32> }.
static GRID: WireStruct = WireStruct::new("grid", &[("Inner", || WireShape::Seq(I32))]);

#[test]
fn a_repeat_counts_the_structs_between_it_and_the_one_it_repeats() {
    assert_eq!(
        rpc_signature_text(&[WireShape::Struct(&A)]),
        "acacia.rpc:struct<Inner:seq<struct<Inner:option<back<1>>>>>"
    );
    assert_eq!(
        rpc_signature_text(&[WireShape::Struct(&B)]),
        "acacia.rpc:struct<Inner:option<struct<Inner:seq<back<1>>>>>"
    );
    assert!(A.reaches_itself());
    assert!(B.reaches_itself());
}

#[test]
fn a_repeat_of_an_inner_struct_does_not_reach_the_outer_one() {
    assert_eq!(
        rpc_signature_text(&[WireShape::Struct(&OUTER)]),
        "acacia.rpc:struct<Inner:struct<Inner:seq<back<0>>>>"
    );
    assert!(!OUTER.reaches_itself());
    assert!(TREE.reaches_itself());
    assert!(!GRID.reaches_itself());
}

#[test]
fn each_argument_starts_outside_every_struct() {
    let text = rpc_signature_text(&[
        WireShape::Struct(&TREE),
        WireShape::Seq(|| WireShape::Option(|| WireShape::Struct(&GRID))),
    ]);
    assert_eq!(
        text,
        "acacia.rpc:struct<Inner:seq<back<0>>>,seq<option<struct<Inner:seq<i32>>>>"
    );
    assert_eq!(
        rpc_signature_id(&[WireShape::Struct(&TREE)]),
        crate::rpc::generated::method_id("acacia.rpc:struct<Inner:seq<back<0>>>")
    );
}
