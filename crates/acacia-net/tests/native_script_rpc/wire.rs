//! `NetWire` types name the layout the C# generator names for the matching
//! C# types and encode to the bytes the C# codec writes.
use acacia_core::AssetId;
use acacia_net::core::codec::{encode_bounded_into_str, take_bounded_str};
use acacia_net::replication::NetworkEntityId;
use acacia_net::rpc::generated::method_id;
use acacia_net::rpc::wire::{
    Color, Color32, EntityRef, Flags, MAX_RECURSION_DEPTH, Matrix4x4, NetWire, Rect, RectInt,
    RecursionGuard, WireSignature, signature_id, signature_text,
};
use glam::{IVec2, IVec3, Quat, Vec2, Vec3, Vec4};
use uuid::Uuid;

#[derive(NetWire, Debug, Clone, PartialEq)]
struct Node {
    value: i32,
    children: Vec<Node>,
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
    #[net_wire(name = "Label")]
    note: Option<String>,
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

fn rpc(parts: &'static [WireSignature]) -> (String, u64) {
    let all: &[WireSignature] = &[
        WireSignature::Text("acacia.rpc:"),
        WireSignature::Parts(parts),
    ];
    (signature_text(all), signature_id(all))
}

#[test]
fn derived_signatures_name_the_c_sharp_layout() {
    const NODE: &str = "acacia.rpc:struct<Value:i32,Children:seq<back<0>>>";
    assert_eq!(rpc(&[Node::SIGNATURE]), (NODE.to_owned(), method_id(NODE)));

    const ORDER: &str = concat!(
        "acacia.rpc:struct<Target:entityref,Asset:assetref,Tint:color,Id:guid,Shade:color32,",
        "Cell:vector2int,Voxel:vector3int,Area:rect,Tiles:rectint,Transform:matrix4x4,",
        "Offset:vector2,Position:vector3,Plane:vector4,Rotation:quaternion,",
        "Mood:enum<Calm=1,Sleepy=2,Angry=4>,Label:option<string>,",
        "Path:seq<struct<Value:i32,Children:seq<back<0>>>>>",
    );
    assert_eq!(
        rpc(&[Order::SIGNATURE]),
        (ORDER.to_owned(), method_id(ORDER))
    );
}

#[test]
fn derived_types_encode_as_the_c_sharp_codec_does() {
    let order = Order {
        target: EntityRef(NetworkEntityId::new(300)),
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
        note: Some("hi".into()),
        path: vec![Node {
            value: -3,
            children: vec![],
        }],
    };
    let mut bytes = Vec::new();
    encode_bounded_into_str(&order, &mut bytes).unwrap();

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
    expected.extend([4, 1, 2, b'h', b'i', 1, 5, 0]);
    assert_eq!(bytes, expected);

    let mut cursor = bytes.as_slice();
    assert_eq!(take_bounded_str::<Order>(&mut cursor).unwrap(), order);
    assert!(cursor.is_empty());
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
        rpc(&[Flags::<Access>::SIGNATURE]),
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
