//! A struct RPC argument crosses between C# and Rust byte for byte: the C#
//! actor's `Order` and the Rust mirror's `NetWire` `Order` name the same
//! signature, and each peer reads exactly what the other sent.
use super::*;
use acacia_core::{Quaternion, Rect, RectInt, Vector2, Vector2Int, Vector3, Vector3Int, Vector4};
use acacia_net::core::wire::{Color, Color32, Flags, Matrix4x4, NetWire};
use acacia_net::rpc::generated::method_id;
use std::sync::Mutex;
use uuid::Uuid;

const COMMAND: u64 = method_id("Acacia.Test.Actor::Command");

#[derive(NetWire, Debug, Clone, Copy, PartialEq)]
pub(super) enum Mood {
    Calm = 1,
    Angry = 4,
    Sleepy = 2,
}

/// The C# `[Flags] Access`.
#[derive(NetWire, Debug, Clone, Copy, PartialEq)]
#[net_wire(flags)]
pub(super) enum Access {
    None = 0,
    Read = 1,
    Write = 2,
    All = 3,
    Shared = 128,
}

/// The C# `Team`, whose members may each lead a team.
#[derive(NetWire, Debug, Clone, PartialEq)]
pub(super) struct Team {
    name: String,
    members: Vec<Member>,
}

/// The C# `Member`.
#[derive(NetWire, Debug, Clone, PartialEq)]
pub(super) struct Member {
    id: i32,
    lead: Option<Team>,
}

#[derive(NetWire, Debug, Clone, PartialEq)]
pub(super) struct Order {
    asset: AssetId,
    tint: Color,
    id: Uuid,
    shade: Color32,
    cell: Vector2Int,
    voxel: Vector3Int,
    area: Rect,
    tiles: RectInt,
    transform: Matrix4x4,
    offset: Vector2,
    position: Vector3,
    plane: Vector4,
    rotation: Quaternion,
    mood: Mood,
    rights: Flags<Access>,
    note: String,
    followups: Vec<Order>,
    crew: Team,
}

/// The C# `Order.Sample()`.
fn sample() -> Order {
    let child = Order {
        asset: AssetId::NIL,
        tint: Color([0.0; 4]),
        id: Uuid::nil(),
        shade: Color32([0; 4]),
        cell: Vector2Int::ZERO,
        voxel: Vector3Int::ZERO,
        area: Rect::ZERO,
        tiles: RectInt::default(),
        transform: Matrix4x4([0.0; 16]),
        offset: Vector2::ZERO,
        position: Vector3::ZERO,
        plane: Vector4::ZERO,
        rotation: Quaternion::new(0.0, 0.0, 0.0, 0.0),
        mood: Mood::Calm,
        rights: Flags::empty(),
        note: "child".into(),
        followups: Vec::new(),
        crew: Team {
            name: String::new(),
            members: Vec::new(),
        },
    };
    let member = |id, lead| Member { id, lead };
    Order {
        asset: AssetId::from_uuid(Uuid::from_u128(0x0102_0304_0506_0708_090a_0b0c_0d0e_0f10)),
        tint: Color([1.0, 0.5, 0.25, 1.0]),
        id: Uuid::from_u128(0xa1a2_a3a4_b1b2_c1c2_d1d2_d3d4_d5d6_d7d8),
        shade: Color32([1, 2, 3, 200]),
        cell: Vector2Int::new(-1, 70000),
        voxel: Vector3Int::new(0, -2, i32::MAX),
        area: Rect::new(0.5, -1.5, 3.0, 4.0),
        tiles: RectInt::new(Vector2Int::new(-5, 6), Vector2Int::new(7, 8)),
        transform: Matrix4x4(std::array::from_fn(|index| (index + 1) as f32)),
        offset: Vector2::new(1.0, -1.0),
        position: Vector3::new(1.0, 2.0, 3.0),
        plane: Vector4::new(0.0, 1.0, 0.0, -2.0),
        rotation: Quaternion::new(0.0, 0.6, 0.0, 0.8),
        mood: Mood::Angry,
        rights: Access::Read | Access::Shared,
        note: "order".into(),
        followups: vec![child],
        crew: Team {
            name: "crew".into(),
            members: vec![
                member(
                    1,
                    Some(Team {
                        name: "watch".into(),
                        members: vec![member(2, None)],
                    }),
                ),
                member(3, None),
            ],
        },
    }
}

static RECEIVED: Mutex<Option<Order>> = Mutex::new(None);

/// What the Rust mirror's `Command` and `Echo` handlers do with the order.
pub(super) fn receive(order: Order) {
    *RECEIVED.lock().unwrap() = Some(order);
}

/// A Rust client sends the C# server a command, and the C# server echoes
/// one to every client; each side receives the sample the other built.
pub(super) fn managed_server(
    server: &mut App,
    client: &mut App,
    registry: &NativeScriptRegistry,
    probe: &Probe,
    replica: Entity,
    handle: u64,
) {
    let mut arguments = Vec::new();
    acacia_net::core::wire::encode_into(&sample(), &mut arguments).unwrap();
    acacia_net::rpc::queue_script_rpc(&mut client.world, replica, COMMAND, None, &arguments).unwrap();
    pump(server, client, registry);
    enter_world(&mut server.world, |_| {
        assert_eq!((probe.verify_order)(handle), 0);
        assert_eq!((probe.send_echo)(handle), 0);
    })
    .expect("no world is bound");
    pump(server, client, registry);
    assert_eq!(RECEIVED.lock().unwrap().take(), Some(sample()));
}
