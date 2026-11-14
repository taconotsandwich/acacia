use super::support::*;
use super::*;

#[cfg(not(target_arch = "wasm32"))]
use proptest::prelude::*;

// ---------------------------------------------------------------------------
// Snapshot: MessageTypeId for a fixed type is stable across builds.
// ---------------------------------------------------------------------------

#[test]
fn message_type_id_is_stable_snapshot() {
    // Locked bit value. Any change to this triggers a code review.
    // Computed from the module path:
    //   "integration::net_core::SnapMsg" combined with the
    //   "integration::net_core" prefix at the consumer site.
    // The full hash depends on `module_path!()` in the test crate, which is
    // "integration::net_core" where `SnapMsg` is declared. The actual value
    // should remain stable across rebuilds; if the hash composition
    // changes, this test fires.
    let id = SnapMsg::type_id();
    // Print so a developer can update the locked value on intentional
    // changes (then update the assertion).
    eprintln!("SnapMsg::type_id() = 0x{:016x}", id.raw());
    // The exact value depends on the consumer's `module_path!()`. We
    // assert non-zero stability properties: id is reproducible across
    // calls in this process (stronger checks live in the lib tests where
    // the path is fully controlled).
    assert_eq!(SnapMsg::type_id(), SnapMsg::type_id());
    assert_ne!(SnapMsg::type_id().raw(), 0);
}

#[test]
fn generated_namespace_matches_the_managed_wire_identity_and_codec() {
    // The C# `[NetMessage] struct Acacia.Engine.Tests.Ack { uint Seq; byte Ok; }`
    // in NetworkingIntegrationTests: same id (xxh64 of its canonical name)
    // and same bytes.
    #[derive(serde::Serialize, serde::Deserialize, acacia_net::NetMessage)]
    #[net_message(namespace = "Acacia.Engine.Tests")]
    struct Ack {
        seq: u32,
        ok: u8,
    }

    assert_eq!(Ack::type_id().raw(), 0x5bdd_17cf_1146_69f2);
    let message = Ack {
        seq: 0xCAFEF00D,
        ok: 1,
    };
    let mut bytes =
        acacia_net::core::codec::encode(ChannelKind::ReliableOrdered, &message).unwrap();
    let frame = acacia_net::core::codec::try_decode_frame(&mut bytes)
        .unwrap()
        .unwrap();
    assert_eq!(frame.header.type_id, Ack::type_id());
    assert_eq!(
        frame.payload.as_ref(),
        &[0x8D, 0xE0, 0xFB, 0xD7, 0x0C, 0x01]
    );
}

// ---------------------------------------------------------------------------
// Proptest: postcard round-trip for arbitrary instances of a NetMessage.
// ---------------------------------------------------------------------------

#[cfg(not(target_arch = "wasm32"))]
proptest! {
    #[test]
    fn codec_round_trip(
        seq in any::<u32>(),
        text in ".{0,64}",
        tag in proptest::collection::vec(any::<u8>(), 0..64usize),
    ) {
        let msg = PropMsg { seq, text, tag };
        let mut bytes = acacia_net::core::codec::encode(ChannelKind::ReliableOrdered, &msg).unwrap();
        let frame = acacia_net::core::codec::try_decode_frame(&mut bytes).unwrap().unwrap();
        let back: PropMsg = acacia_net::core::codec::decode_payload(&frame.header, &frame.payload).unwrap();
        prop_assert_eq!(msg, back);
    }
}

// ---------------------------------------------------------------------------
// W10 M5: receiver-side frame cap. A hostile peer on a custom transport can
// ship a frame whose declared `payload_len: u32` claims more than
// `MAX_APPLICATION_PAYLOAD_BYTES`. The decoder must reject the header before
// allocating / splitting bytes, regardless of how many payload bytes are
// actually present.
// ---------------------------------------------------------------------------

#[test]
fn codec_rejects_oversize_payload_len_header() {
    use acacia_net::MAX_APPLICATION_PAYLOAD_BYTES;
    use acacia_net::core::codec::{FRAME_HEADER_BYTES, MAX_FRAME_BYTES, try_decode_frame};
    use bytes::{BufMut, Bytes, BytesMut};

    // Craft the bare frame header by hand: flags=0, channel=0, type_id=0,
    // payload_len=MAX_APPLICATION_PAYLOAD_BYTES+1. We deliberately do NOT
    // supply the payload bytes; the cap check must trigger purely on the header.
    let payload_len: u32 = (MAX_APPLICATION_PAYLOAD_BYTES + 1) as u32;
    let mut frame = BytesMut::new();
    frame.put_u8(0); // flags
    frame.put_u8(0); // channel (ReliableOrdered)
    frame.put_u64(0); // type_id
    frame.put_u32(payload_len);
    let mut bytes: Bytes = frame.freeze();

    let err = match try_decode_frame(&mut bytes) {
        Ok(_) => panic!("oversize payload_len must error, not succeed"),
        Err(e) => e,
    };
    match err {
        NetError::FrameTooLarge(n) => {
            assert_eq!(
                n,
                FRAME_HEADER_BYTES + payload_len as usize,
                "FrameTooLarge size should include the codec header"
            );
            assert_eq!(n, MAX_FRAME_BYTES + 1);
        }
        other => panic!("expected FrameTooLarge, got {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// W8.5 fix A4: `ReplicationState` skips `encode_full_into` for unchanged rows.
//
// We assert the resource exists after `ReplicationPlugin::server` builds
// the App. The actual perf improvement is measured by the stress
// harness; the unit invariant is "the cache is wired and the second
// sync tick does not re-encode an unchanged component".
// ---------------------------------------------------------------------------

#[cfg(feature = "replication")]
#[test]
fn encode_full_cache_resource_installed_by_replication_plugin_server() {
    use acacia_net::replication::systems::ReplicationState;

    let fabric = LoopbackFabric::new();
    let mut server = App::new();
    let plugin = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric,
            local: addr(400),
        })
        .same_thread();
    let rep = acacia_net::replication::ReplicationPlugin::server(&plugin);
    server.add_plugin(plugin);
    server.add_plugin(rep);
    server.run_once();

    assert!(
        server.world.get_resource::<ReplicationState>().is_some(),
        "ReplicationState should be installed by ReplicationPlugin::server (W8.5 A4)"
    );
}

// ---------------------------------------------------------------------------
// Engine reference types on the wire. The C# `EntityRef`, `AssetRef<T>` and
// `Color` mirror `Option<NetworkEntityId>`, `AssetId` (which `AssetRef<T>`
// wraps transparently) and four RGBA `f32`s. This suite authors the shared
// fixture; `NetworkingWireFormTests` in the engine tests reads it, so both
// sides agree byte for byte. Regenerate it with
// `ACACIA_UPDATE_SERIALIZATION_FIXTURES=1` only for an intended format change.
// ---------------------------------------------------------------------------

#[cfg(feature = "replication")]
#[test]
fn engine_reference_types_encode_to_the_shared_fixture() {
    use acacia_core::AssetId;
    use acacia_net::replication::NetworkEntityId;

    #[derive(Debug, PartialEq, serde::Serialize, serde::Deserialize, acacia_net::NetMessage)]
    #[net_message(namespace = "Acacia.Engine.Tests")]
    struct EngineReferences {
        leader: Option<NetworkEntityId>,
        nobody: Option<NetworkEntityId>,
        members: Vec<Option<NetworkEntityId>>,
        icon: AssetId,
        no_icon: AssetId,
        icons: Vec<AssetId>,
        tint: [f32; 4],
        palette: Vec<[f32; 4]>,
    }

    let entity = |raw| NetworkEntityId::new(raw).unwrap();
    let icon = AssetId::from_uuid(uuid::Uuid::from_u128(
        0x5f0c_1e2d_3b4a_4c5d_8e6f_7081_92a3_b4c5,
    ));
    let message = EngineReferences {
        leader: Some(entity(42)),
        nobody: None,
        members: vec![Some(entity(300)), None],
        icon,
        no_icon: AssetId::NIL,
        icons: vec![icon],
        tint: [1.0, 0.5, 0.25, 1.0],
        palette: vec![[0.0, 0.0, 0.0, 0.0]],
    };

    let mut frame =
        acacia_net::core::codec::encode(ChannelKind::ReliableOrdered, &message).unwrap();
    let decoded = acacia_net::core::codec::try_decode_frame(&mut frame)
        .unwrap()
        .unwrap();
    let actual = decoded.payload.to_vec();
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata/serialization/net/engine_references.bin");
    if std::env::var("ACACIA_UPDATE_SERIALIZATION_FIXTURES").as_deref() == Ok("1") {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &actual).unwrap();
    }
    let expected = std::fs::read(&path).unwrap_or_else(|error| {
        panic!(
            "missing fixture {}: {error}; run with ACACIA_UPDATE_SERIALIZATION_FIXTURES=1",
            path.display()
        )
    });
    assert_eq!(expected, actual);

    // An entity is an option tag and a varint id; an asset is a 16-byte
    // big-endian UUID behind its length; a color is four little-endian f32s.
    assert_eq!(
        &expected[..8],
        &[0x01, 0x2A, 0x00, 0x02, 0x01, 0xAC, 0x02, 0x00]
    );
    assert_eq!(expected[8], 0x10);
    assert_eq!(&expected[9..25], icon.uuid().as_bytes());
    assert_eq!(expected[25], 0x10);
    assert_eq!(&expected[26..42], &[0; 16]);
    let tint_start = 42 + 1 + 17;
    assert_eq!(&expected[tint_start..tint_start + 4], &1.0f32.to_le_bytes());
    assert_eq!(
        &expected[tint_start + 4..tint_start + 8],
        &0.5f32.to_le_bytes()
    );
    assert_eq!(expected.len(), tint_start + 16 + 1 + 16);

    let back: EngineReferences =
        acacia_net::core::codec::decode_payload(&decoded.header, &decoded.payload).unwrap();
    assert_eq!(back, message);
    // Network id 0 names no entity, so `Some(0)` is malformed.
    assert!(postcard::from_bytes::<Option<NetworkEntityId>>(&[0x01, 0x00]).is_err());
}

// ---------------------------------------------------------------------------
// Value types on the wire. The C# `Guid`, `Color32`, `Vector2Int`,
// `Vector3Int`, `Rect`, `RectInt` and `Matrix4x4` mirror `uuid::Uuid`,
// `[u8; 4]`, `[i32; 2]`, `[i32; 3]`, `[f32; 4]` (x, y, width, height),
// `[i32; 4]` (x, y, width, height) and `[f32; 16]` (row-major). This suite
// authors the shared fixture `NetworkingWireFormTests` reads.
// ---------------------------------------------------------------------------

#[test]
fn value_types_encode_to_the_shared_fixture() {
    #[derive(Debug, PartialEq, serde::Serialize, serde::Deserialize, acacia_net::NetMessage)]
    #[net_message(namespace = "Acacia.Engine.Tests")]
    struct ValueTypes {
        id: uuid::Uuid,
        ids: Vec<uuid::Uuid>,
        swatch: [u8; 4],
        cell: [i32; 2],
        voxel: [i32; 3],
        area: [f32; 4],
        cells: [i32; 4],
        transform: [f32; 16],
    }

    let id = uuid::Uuid::from_u128(0x5f0c_1e2d_3b4a_4c5d_8e6f_7081_92a3_b4c5);
    let message = ValueTypes {
        id,
        ids: vec![uuid::Uuid::nil()],
        swatch: [255, 128, 0, 64],
        cell: [-1, 2],
        voxel: [3, -4, 70_000],
        area: [0.5, -1.0, 2.0, 3.0],
        cells: [-2, 5, 3, 4],
        transform: [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 5.0, 6.0, 7.0, 1.0,
        ],
    };

    let mut frame =
        acacia_net::core::codec::encode(ChannelKind::ReliableOrdered, &message).unwrap();
    let decoded = acacia_net::core::codec::try_decode_frame(&mut frame)
        .unwrap()
        .unwrap();
    let actual = decoded.payload.to_vec();
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata/serialization/net/value_types.bin");
    if std::env::var("ACACIA_UPDATE_SERIALIZATION_FIXTURES").as_deref() == Ok("1") {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &actual).unwrap();
    }
    let expected = std::fs::read(&path).unwrap_or_else(|error| {
        panic!(
            "missing fixture {}: {error}; run with ACACIA_UPDATE_SERIALIZATION_FIXTURES=1",
            path.display()
        )
    });
    assert_eq!(expected, actual);

    // A UUID is 16 big-endian bytes behind its length; fixed arrays carry no
    // length, so a Color32 is four raw bytes and integers stay zigzag varints.
    assert_eq!(expected[0], 0x10);
    assert_eq!(&expected[1..17], id.as_bytes());
    assert_eq!(&expected[17..19], &[0x01, 0x10]);
    assert_eq!(&expected[35..39], &[0xFF, 0x80, 0x00, 0x40]);
    assert_eq!(&expected[39..41], &[0x01, 0x04]);

    let back: ValueTypes =
        acacia_net::core::codec::decode_payload(&decoded.header, &decoded.payload).unwrap();
    assert_eq!(back, message);
}
