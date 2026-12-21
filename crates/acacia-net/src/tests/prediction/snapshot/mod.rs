use super::*;
use crate::engine::NetMessageEngine;

#[derive(Debug, Clone, PartialEq, Eq, acacia_net::core::wire::NetWire)]
struct MockState {
    x: i32,
}

impl NetMessageEngine for MockState {
    fn type_id() -> MessageTypeId {
        MessageTypeId::from_path("test", "MockState")
    }
    fn type_name() -> &'static str {
        "MockState"
    }
}

impl NetMessage for MockState {}

#[derive(Debug, Clone, PartialEq, Eq, acacia_net::core::wire::NetWire)]
struct OtherState {
    y: i32,
}

impl NetMessageEngine for OtherState {
    fn type_id() -> MessageTypeId {
        MessageTypeId::from_path("test", "OtherState")
    }
    fn type_name() -> &'static str {
        "OtherState"
    }
}

impl NetMessage for OtherState {}

#[test]
fn different_inner_state_types_produce_different_ids() {
    let a = <ServerSnapshot<MockState> as NetMessageEngine>::type_id();
    let b = <ServerSnapshot<OtherState> as NetMessageEngine>::type_id();
    assert_ne!(a, b);
}

#[test]
fn same_inner_state_type_produces_stable_id() {
    let a = <ServerSnapshot<MockState> as NetMessageEngine>::type_id();
    let b = <ServerSnapshot<MockState> as NetMessageEngine>::type_id();
    assert_eq!(a, b);
}

#[test]
fn snapshot_round_trip_via_postcard() {
    let snap = ServerSnapshot::new(InputSeq(42), MockState { x: 7 });
    let bytes = crate::core::wire::encode(&snap).unwrap();
    let back: ServerSnapshot<MockState> = crate::core::wire::decode(&bytes).unwrap();
    assert_eq!(snap, back);
}
