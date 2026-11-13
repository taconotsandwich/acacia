use super::*;

/// The struct `path` with the one field `Inner`.
fn holding(path: &'static str, inner: &'static WireShape) -> &'static WireShape {
    let fields = Box::leak(Box::new([("Inner", inner)]));
    Box::leak(Box::new(WireShape::Struct(WireStruct { path, fields })))
}

fn seq(element: &'static WireShape) -> &'static WireShape {
    Box::leak(Box::new(WireShape::Seq(element)))
}

fn option(element: &'static WireShape) -> &'static WireShape {
    Box::leak(Box::new(WireShape::Option(element)))
}

const UNIT: &WireShape = &WireShape::Text("i32");

#[test]
fn a_repeat_counts_the_structs_between_it_and_the_one_it_repeats() {
    // a { Inner: seq<b { Inner: option<a> }> }, as C# names it.
    let a = holding("a", seq(holding("b", option(holding("a", UNIT)))));
    assert_eq!(
        rpc_signature_text(&[a]),
        "acacia.rpc:struct<Inner:seq<struct<Inner:option<back<1>>>>>"
    );
    assert!(reaches_itself(a));

    // Twelve structs deep the count takes two digits.
    let mut shape = option(holding("s0", UNIT));
    for index in (0..12).rev() {
        shape = holding(String::leak(format!("s{index}")), shape);
    }
    let text = rpc_signature_text(&[shape]);
    assert!(
        text.ends_with(&format!("option<back<11>>{}", ">".repeat(12))),
        "{text}"
    );
    assert!(reaches_itself(shape));
}

#[test]
fn a_repeat_of_an_inner_struct_does_not_reach_the_outer_one() {
    let outer = holding("outer", holding("tree", seq(holding("tree", UNIT))));
    assert_eq!(
        rpc_signature_text(&[outer]),
        "acacia.rpc:struct<Inner:struct<Inner:seq<back<0>>>>"
    );
    assert!(!reaches_itself(outer));
    assert!(!reaches_itself(holding("flat", UNIT)));
}

#[test]
#[should_panic(expected = "only through a Vec or Option")]
fn a_struct_that_holds_itself_directly_cannot_be_named() {
    // What `struct Loop { inner: Box<Loop> }` builds.
    reaches_itself(holding("loop", holding("loop", UNIT)));
}

#[test]
#[should_panic(expected = "more than 32 different NetWire structs")]
fn a_struct_past_the_nesting_cap_cannot_be_named() {
    reaches_itself(holding("deep", &WireShape::Floor));
}

#[test]
#[should_panic(expected = "a Vec directly inside a Vec cannot be sent")]
fn a_sequence_directly_inside_a_sequence_cannot_be_named() {
    rpc_signature_text(&[seq(seq(UNIT))]);
}

#[test]
fn a_sequence_inside_an_option_or_struct_inside_a_sequence_can_be_named() {
    let text = rpc_signature_text(&[seq(option(seq(UNIT))), seq(holding("grid", seq(UNIT)))]);
    assert_eq!(
        text,
        "acacia.rpc:seq<option<seq<i32>>>,seq<struct<Inner:seq<i32>>>"
    );
}
