use super::*;

// Define a minimal NetMessage manually for tests (we can't pull in the
// derive crate inside this file's #[cfg(test)] without test plumbing).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct MockState {
    x: i32,
}

impl NetMessage for MockState {
    fn type_id() -> MessageTypeId {
        MessageTypeId::from_path("test", "MockState")
    }
    fn type_name() -> &'static str {
        "MockState"
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct OtherState {
    y: i32,
}

impl NetMessage for OtherState {
    fn type_id() -> MessageTypeId {
        MessageTypeId::from_path("test", "OtherState")
    }
    fn type_name() -> &'static str {
        "OtherState"
    }
}

#[test]
fn different_inner_state_types_produce_different_ids() {
    let a = <ServerSnapshot<MockState> as NetMessage>::type_id();
    let b = <ServerSnapshot<OtherState> as NetMessage>::type_id();
    assert_ne!(a, b);
}

#[test]
fn same_inner_state_type_produces_stable_id() {
    let a = <ServerSnapshot<MockState> as NetMessage>::type_id();
    let b = <ServerSnapshot<MockState> as NetMessage>::type_id();
    assert_eq!(a, b);
}

#[test]
fn snapshot_round_trip_via_postcard() {
    let snap = ServerSnapshot::new(InputSeq(42), MockState { x: 7 });
    let bytes = crate::core::codec::encode_bounded_value(&snap).unwrap();
    let back: ServerSnapshot<MockState> = crate::core::codec::decode_bounded_value(&bytes).unwrap();
    assert_eq!(snap, back);
}
