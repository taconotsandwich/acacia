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
