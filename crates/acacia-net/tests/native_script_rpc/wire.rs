//! `NetWire` types name the layout the C# generator names for the matching
//! C# types and encode to the bytes the C# codec writes.
use acacia_core::AssetId;
use acacia_net::core::codec::{encode_bounded_into_str, take_bounded_str};
use acacia_net::replication::NetworkEntityId;
use acacia_net::rpc::generated::method_id;
use acacia_net::rpc::wire::{
    Color, Color32, EntityRef, Flags, MAX_RECURSION_DEPTH, Matrix4x4, NetWire, Rect, RectInt,
    RecursionGuard, WireShape, decode_with_entities, encode_with_entities, rpc_signature_id,
    rpc_signature_text,
};
use glam::{IVec2, IVec3, Quat, Vec2, Vec3, Vec4};
use uuid::Uuid;

#[derive(NetWire, Debug, Clone, PartialEq)]
struct Node {
    value: i32,
    children: Vec<Node>,
}

/// C# `struct Branch { string Name; Leaf[] Leaves; }`, which holds itself
/// through [`Leaf`].
#[derive(NetWire, Debug, Clone, PartialEq)]
struct Branch {
    name: String,
    leaves: Vec<Leaf>,
}

/// C# `struct Leaf { Branch? Sub; }`.
#[derive(NetWire, Debug, Clone, PartialEq)]
struct Leaf {
    sub: Option<Branch>,
}

#[derive(NetWire, Debug, Clone, Copy, PartialEq)]
enum Mood {
    Calm = 1,
    Angry = 4,
    Sleepy = 2,
}

#[derive(NetWire, Debug, Clone, PartialEq)]
struct Order {
    target: EntityRef,
    asset: AssetId,
    tint: Color,
    id: Uuid,
    shade: Color32,
    cell: IVec2,
    voxel: IVec3,
    area: Rect,
    tiles: RectInt,
    transform: Matrix4x4,
    offset: Vec2,
    position: Vec3,
    plane: Vec4,
    rotation: Quat,
    mood: Mood,
    /// C# `string`, which a `string?` signs as too: a C# string carries no
    /// null on the wire.
    #[net_wire(name = "Label")]
    note: String,
    path: Vec<Node>,
}

/// C# `[Flags] enum Access : ushort { None = 0, Read = 1, Write = 2, All = Read | Write, Shared = 128 }`.
#[derive(NetWire, Debug, Clone, Copy, PartialEq)]
#[net_wire(flags)]
enum Access {
    None = 0,
    Read = 1,
    Write = 2,
    All = 3,
    Shared = 128,
}

fn shape<T: NetWire>() -> WireShape {
    T::shape()
}

fn rpc(arguments: &[WireShape]) -> (String, u64) {
    (rpc_signature_text(arguments), rpc_signature_id(arguments))
}

#[test]
fn derived_signatures_name_the_c_sharp_layout() {
    const NODE: &str = "acacia.rpc:struct<Value:i32,Children:seq<back<0>>>";
    assert_eq!(rpc(&[shape::<Node>()]), (NODE.to_owned(), method_id(NODE)));

    const ORDER: &str = concat!(
        "acacia.rpc:struct<Target:entityref,Asset:assetref,Tint:color,Id:guid,Shade:color32,",
        "Cell:vector2int,Voxel:vector3int,Area:rect,Tiles:rectint,Transform:matrix4x4,",
        "Offset:vector2,Position:vector3,Plane:vector4,Rotation:quaternion,",
        "Mood:enum<Calm=1,Sleepy=2,Angry=4>,Label:string,",
        "Path:seq<struct<Value:i32,Children:seq<back<0>>>>>",
    );
    assert_eq!(
        rpc(&[shape::<Order>()]),
        (ORDER.to_owned(), method_id(ORDER))
    );
}

#[test]
fn derived_types_encode_as_the_c_sharp_codec_does() {
    let entity = acacia_core::Entity::new(4, 1);
    let order = Order {
        target: EntityRef(Some(entity)),
        asset: AssetId::from_uuid(Uuid::from_u128(0x0102_0304_0506_0708_090a_0b0c_0d0e_0f10)),
        tint: Color([1.0, 0.5, 0.0, 1.0]),
        id: Uuid::nil(),
        shade: Color32([1, 2, 3, 255]),
        cell: IVec2::new(-1, 1),
        voxel: IVec3::new(0, -2, 2),
        area: Rect([0.0; 4]),
        tiles: RectInt([1, -1, 64, 0]),
        transform: Matrix4x4([0.0; 16]),
        offset: Vec2::ZERO,
        position: Vec3::ZERO,
        plane: Vec4::ZERO,
        rotation: Quat::from_xyzw(0.0, 0.0, 0.0, 1.0),
        mood: Mood::Angry,
        note: "hi".into(),
        path: vec![Node {
            value: -3,
            children: vec![],
        }],
    };
    let mut bytes = Vec::new();
    encode_with_entities(&order, &mut bytes, |named| {
        assert_eq!(named, entity);
        Ok(NetworkEntityId::new(300))
    })
    .unwrap();
    // An entity is sent as the network id the sender's mappings give it, so
    // it has no encoding without them.
    assert!(encode_bounded_into_str(&order, &mut Vec::new()).is_err());

    let mut expected = vec![1, 0xac, 0x02, 16];
    expected.extend(1_u8..=16);
    for value in [1.0_f32, 0.5, 0.0, 1.0] {
        expected.extend(value.to_le_bytes());
    }
    expected.extend([16]);
    expected.extend([0; 16]);
    // Color32 bytes, then zigzag varints for the integer vectors.
    expected.extend([1, 2, 3, 255, 1, 2, 0, 3, 4]);
    expected.extend([0; 4 * 4]);
    expected.extend([2, 1, 128, 1, 0]);
    // The matrix, the three float vectors and the quaternion's X, Y and Z.
    expected.extend([0; 16 * 4 + 2 * 4 + 3 * 4 + 4 * 4 + 3 * 4]);
    expected.extend(1.0_f32.to_le_bytes());
    expected.extend([4, 2, b'h', b'i', 1, 5, 0]);
    assert_eq!(bytes, expected);

    let received = decode_with_entities::<Order>(&bytes, |id| {
        assert_eq!(Some(id), NetworkEntityId::new(300));
        Ok(Some(entity))
    });
    assert_eq!(received.unwrap(), order);
    assert!(take_bounded_str::<Order>(&mut bytes.as_slice()).is_err());
}

#[test]
fn enum_values_outside_the_c_sharp_enum_are_rejected() {
    for (value, mood) in [(1_u8, Some(Mood::Calm)), (2, Some(Mood::Sleepy)), (3, None)] {
        let mut cursor: &[u8] = &[value];
        assert_eq!(take_bounded_str::<Mood>(&mut cursor).ok(), mood);
    }
}

fn chain(depth: usize) -> Node {
    let mut node = Node {
        value: depth as i32,
        children: vec![],
    };
    for value in (1..depth).rev() {
        node = Node {
            value: value as i32,
            children: vec![node],
        };
    }
    node
}

/// A chain of `depth` nodes as C# writes it: each value as a zigzag varint,
/// then one child or none.
fn chain_bytes(depth: usize) -> Vec<u8> {
    let mut bytes = Vec::new();
    for value in 1..=depth {
        let mut zigzag = value * 2;
        while zigzag >= 0x80 {
            bytes.push((zigzag as u8) | 0x80);
            zigzag >>= 7;
        }
        bytes.extend([zigzag as u8, u8::from(value != depth)]);
    }
    bytes
}

#[test]
fn a_tree_nested_past_the_cap_fails_to_encode_and_decode() {
    let mut bytes = Vec::new();
    encode_bounded_into_str(&chain(MAX_RECURSION_DEPTH), &mut bytes).unwrap();
    assert_eq!(bytes, chain_bytes(MAX_RECURSION_DEPTH));
    let mut cursor = bytes.as_slice();
    assert_eq!(
        take_bounded_str::<Node>(&mut cursor).unwrap(),
        chain(MAX_RECURSION_DEPTH)
    );

    assert!(encode_bounded_into_str(&chain(MAX_RECURSION_DEPTH + 1), &mut Vec::new()).is_err());
    let deep = chain_bytes(MAX_RECURSION_DEPTH + 1);
    assert!(take_bounded_str::<Node>(&mut deep.as_slice()).is_err());

    // A failed payload leaves no level behind: the cap holds again at once.
    encode_bounded_into_str(&chain(MAX_RECURSION_DEPTH), &mut Vec::new()).unwrap();
}

#[test]
fn the_recursion_error_names_the_type() {
    let guards: Vec<_> = (0..MAX_RECURSION_DEPTH)
        .map(|_| RecursionGuard::enter("game::Node").unwrap())
        .collect();
    let error = RecursionGuard::enter("game::Node").err().unwrap();
    assert_eq!(
        error.to_string(),
        "'game::Node' nests deeper than 64 levels"
    );
    drop(guards);
    assert!(RecursionGuard::enter("game::Node").is_ok());
}

#[test]
fn flags_name_and_encode_the_c_sharp_flags_enum() {
    const ACCESS: &str = "acacia.rpc:flags<None=0,Read=1,Write=2,All=3,Shared=128>";
    assert_eq!(
        rpc(&[shape::<Flags<Access>>()]),
        (ACCESS.to_owned(), method_id(ACCESS))
    );

    let rights = Access::Read | Access::Shared;
    assert!(rights.contains(Access::Read) && rights.contains(Access::Shared));
    assert!(!rights.contains(Access::Write) && !rights.contains(Access::All));
    assert_eq!(rights.bits(), 129);
    let mut bytes = Vec::new();
    encode_bounded_into_str(&rights, &mut bytes).unwrap();
    assert_eq!(bytes, [0x81, 0x01]);
    assert_eq!(
        take_bounded_str::<Flags<Access>>(&mut bytes.as_slice()).unwrap(),
        rights
    );
    bytes.clear();
    encode_bounded_into_str(&Flags::<Access>::empty(), &mut bytes).unwrap();
    assert_eq!(bytes, [0]);
}

#[test]
fn flags_with_bits_no_member_has_are_rejected() {
    // C# reads a [Flags] value when every set bit belongs to some member.
    for (bytes, bits) in [
        (&[0][..], Some(0)),
        (&[3], Some(3)),
        (&[0x83, 0x01], Some(131)),
        (&[4], None),
        (&[0x80, 0x02], None),
    ] {
        let read = take_bounded_str::<Flags<Access>>(&mut &bytes[..]).ok();
        assert_eq!(read.map(Flags::bits), bits, "{bytes:?}");
    }
    assert_eq!(Flags::<Access>::from_bits(131).map(Flags::bits), Some(131));
    assert!(Flags::<Access>::from_bits(4).is_none());
}

#[test]
fn structs_that_hold_each_other_name_the_repeat_as_c_sharp_does() {
    // Each argument starts outside every struct, so a repeat counts the
    // structs between it and the one it repeats; C# asserts the same text
    // in SourceGeneratorTests.RecursiveStructsRoundTripThroughAListArrayOrNullable.
    const PLANT: &str = concat!(
        "acacia.rpc:struct<Value:i32,Children:seq<back<0>>>,",
        "struct<Name:string,Leaves:seq<struct<Sub:option<back<1>>>>>",
    );
    assert_eq!(
        rpc(&[shape::<Node>(), shape::<Branch>()]),
        (PLANT.to_owned(), method_id(PLANT))
    );
    const LEAF: &str = "acacia.rpc:struct<Sub:option<struct<Name:string,Leaves:seq<back<1>>>>>";
    assert_eq!(rpc(&[shape::<Leaf>()]), (LEAF.to_owned(), method_id(LEAF)));
}

#[test]
fn structs_that_hold_each_other_encode_as_the_c_sharp_codec_does() {
    // C#'s TreeCodec.Trunk().
    let trunk = Branch {
        name: "trunk".into(),
        leaves: vec![
            Leaf {
                sub: Some(Branch {
                    name: "twig".into(),
                    leaves: vec![Leaf { sub: None }],
                }),
            },
            Leaf { sub: None },
        ],
    };
    let mut bytes = Vec::new();
    encode_bounded_into_str(&trunk, &mut bytes).unwrap();
    let mut expected = vec![5];
    expected.extend(b"trunk");
    expected.extend([2, 1, 4]);
    expected.extend(b"twig");
    expected.extend([1, 0, 0]);
    assert_eq!(bytes, expected);
    assert_eq!(
        take_bounded_str::<Branch>(&mut bytes.as_slice()).unwrap(),
        trunk
    );
}

/// `count` branches, each but the last with one leaf that holds the next.
fn branches(count: usize) -> Branch {
    let mut branch = Branch {
        name: "b".into(),
        leaves: vec![],
    };
    for _ in 1..count {
        branch = Branch {
            name: "b".into(),
            leaves: vec![Leaf { sub: Some(branch) }],
        };
    }
    branch
}

/// `branches(count)` as C# writes it.
fn branch_bytes(count: usize) -> Vec<u8> {
    let mut bytes = Vec::new();
    for _ in 1..count {
        bytes.extend([1, b'b', 1, 1]);
    }
    bytes.extend([1, b'b', 0]);
    bytes
}

#[test]
fn structs_that_hold_each_other_both_count_toward_the_cap() {
    // Branch and Leaf each reach themselves, so each enters a level, as C#
    // counts them: 32 branches and the 31 leaves between them fit in 64
    // levels, and a 33rd branch passes the cap.
    let deepest = MAX_RECURSION_DEPTH.div_ceil(2);
    let mut bytes = Vec::new();
    encode_bounded_into_str(&branches(deepest), &mut bytes).unwrap();
    assert_eq!(bytes, branch_bytes(deepest));
    assert_eq!(
        take_bounded_str::<Branch>(&mut bytes.as_slice()).unwrap(),
        branches(deepest)
    );

    assert!(encode_bounded_into_str(&branches(deepest + 1), &mut Vec::new()).is_err());
    let deep = branch_bytes(deepest + 1);
    assert!(take_bounded_str::<Branch>(&mut deep.as_slice()).is_err());
}

/// Each struct holds a mood and the next; the last holds a mood and the
/// first again, through a `Vec`.
macro_rules! nested {
    ($first:ident; $last:ident) => {
        #[derive(NetWire)]
        struct $last {
            mood: Mood,
            first: Vec<$first>,
        }
    };
    ($first:ident; $outer:ident $inner:ident $($rest:ident)*) => {
        #[derive(NetWire)]
        struct $outer {
            mood: Mood,
            inner: $inner,
        }
        nested!($first; $inner $($rest)*);
    };
}

nested!(
    N01;
    N01 N02 N03 N04 N05 N06 N07 N08 N09 N10 N11 N12 N13 N14 N15 N16
    N17 N18 N19 N20 N21 N22 N23 N24 N25 N26 N27 N28 N29 N30 N31 N32
    N33 N34 N35 N36 N37 N38 N39 N40
);

#[test]
fn structs_nest_without_a_cap_and_a_repeat_counts_every_struct_between() {
    let mood = "Mood:enum<Calm=1,Sleepy=2,Angry=4>";
    let expected = format!(
        "acacia.rpc:{}struct<{mood},First:seq<back<39>>>{}",
        format!("struct<{mood},Inner:").repeat(39),
        ">".repeat(39)
    );
    assert_eq!(rpc(&[shape::<N01>()]).0, expected);
}

/// A tree with two lists of itself, so the struct holds itself twice.
#[derive(NetWire, Debug, Clone, PartialEq)]
struct Fork {
    left: Vec<Fork>,
    right: Vec<Self>,
}

#[test]
fn a_struct_that_holds_itself_twice_names_both_repeats() {
    const FORK: &str = "acacia.rpc:struct<Left:seq<back<0>>,Right:seq<back<0>>>";
    assert_eq!(rpc(&[shape::<Fork>()]), (FORK.to_owned(), method_id(FORK)));
    let fork = Fork {
        left: vec![Fork {
            left: vec![],
            right: vec![],
        }],
        right: vec![],
    };
    let mut bytes = Vec::new();
    encode_bounded_into_str(&fork, &mut bytes).unwrap();
    assert_eq!(bytes, [1, 0, 0, 0]);
    assert_eq!(
        take_bounded_str::<Fork>(&mut bytes.as_slice()).unwrap(),
        fork
    );
}

/// Holds itself through an `Option` alone, which compiles in Rust but not in
/// C#, where a struct holds a `Nullable` inline. Its signature id is what
/// a script's `rpc_methods` builds for an RPC that sends it, so registering
/// that script panics too.
#[derive(NetWire, Debug, Clone, PartialEq)]
struct Chain {
    next: Option<Box<Chain>>,
}

#[test]
fn a_cycle_through_options_alone_has_no_signature_and_no_encoding() {
    let signature = std::panic::catch_unwind(|| rpc_signature_id(&[shape::<Chain>()]));
    let encoding = std::panic::catch_unwind(|| {
        encode_bounded_into_str(&Chain { next: None }, &mut Vec::new())
    });
    for panic in [signature.unwrap_err(), encoding.unwrap_err()] {
        let message = panic.downcast_ref::<String>().unwrap();
        assert!(
            message.contains(
                "wire::Chain` holds itself through an Option alone; a struct cycle must pass through a Vec"
            ),
            "{message}"
        );
    }
}

/// A user type that shares glam's name.
mod user {
    use acacia_net::rpc::wire::NetWire;

    #[derive(NetWire, Debug, Clone, PartialEq)]
    pub struct Vec2 {
        pub x: i32,
    }

    #[derive(NetWire, Debug, Clone, PartialEq)]
    pub struct Plot {
        pub at: Vec2,
    }
}

#[acacia_script_rs::script(network_contract = "Game.Plotter")]
#[derive(Clone, Default)]
struct Plotter {
    plotted: Option<user::Vec2>,
}

#[acacia_net::network_methods]
impl Plotter {
    #[server_rpc(name = "Plot")]
    fn plot(&mut self, _ctx: &mut acacia_script_rs::ScriptCtx<'_>, at: user::Vec2, offset: Vec2) {
        self.plotted = Some(at);
        let _ = offset;
    }
}

#[test]
fn a_user_type_named_like_an_engine_type_names_its_own_layout() {
    use acacia_script_rs::rpc::ScriptRpcMethods;
    assert_eq!(
        rpc_signature_text(&[shape::<user::Plot>()]),
        "acacia.rpc:struct<At:struct<X:i32>>"
    );
    let plot = Plotter::rpc_methods()
        .iter()
        .find(|method| method.id == method_id("Game.Plotter::Plot"))
        .unwrap();
    assert_eq!(
        plot.signature,
        method_id("acacia.rpc:struct<X:i32>,vector2")
    );
    let mut bytes = Vec::new();
    encode_bounded_into_str(
        &user::Plot {
            at: user::Vec2 { x: -1 },
        },
        &mut bytes,
    )
    .unwrap();
    assert_eq!(bytes, [1]);
}
