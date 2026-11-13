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

// chain { Next: option<chain> }, which C# rejects as a struct layout cycle.
static CHAIN: WireStruct = WireStruct::new(
    "chain",
    &[("Next", || WireShape::Option(|| WireShape::Struct(&CHAIN)))],
);

// ping { Next: option<pong> }, pong { Back: option<ping> }.
static PING: WireStruct = WireStruct::new(
    "ping",
    &[("Next", || WireShape::Option(|| WireShape::Struct(&PONG)))],
);
static PONG: WireStruct = WireStruct::new(
    "pong",
    &[("Back", || WireShape::Option(|| WireShape::Struct(&PING)))],
);

// rope { Knots: seq<chain> }: the Vec is outside the cycle, so it does not count.
static ROPE: WireStruct = WireStruct::new(
    "rope",
    &[("Knots", || WireShape::Seq(|| WireShape::Struct(&CHAIN)))],
);

const ONLY_OPTION: &str =
    "holds itself through an Option alone; a struct cycle must pass through a Vec";

#[test]
#[should_panic(expected = "`chain` holds itself through an Option alone")]
fn a_struct_that_holds_itself_through_an_option_alone_has_no_signature() {
    rpc_signature_text(&[WireShape::Struct(&CHAIN)]);
}

#[test]
#[should_panic(expected = "`ping` holds itself through an Option alone")]
fn structs_that_hold_each_other_through_options_alone_have_no_signature() {
    rpc_signature_text(&[WireShape::Struct(&PING)]);
}

#[test]
#[should_panic(expected = "`chain` holds itself through an Option alone")]
fn a_vec_outside_the_cycle_does_not_let_it_through() {
    rpc_signature_text(&[WireShape::Struct(&ROPE)]);
}

#[test]
fn a_cycle_through_options_alone_has_no_codec_either() {
    for shape in [&CHAIN, &PONG] {
        let panic = std::panic::catch_unwind(|| shape.reaches_itself()).unwrap_err();
        let message = panic.downcast_ref::<String>().unwrap();
        assert!(message.contains(ONLY_OPTION), "{message}");
    }
}
