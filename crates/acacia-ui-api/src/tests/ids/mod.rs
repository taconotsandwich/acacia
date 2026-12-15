//! What an authored name derives, wherever it is written.

use crate::abi::AbiType;
use crate::ids::{UiActionId, UiBindingId, UiListenerId};

#[test]
fn an_authored_name_derives_one_identity_for_every_surface() {
    assert_eq!(UiBindingId::from_name(""), UiBindingId::ZERO);
    assert_eq!(UiBindingId::from_name("score").value(), 0xd22f_9095);
    assert_ne!(UiBindingId::from_name("score"), UiBindingId::from_name("health"));
    assert_eq!(
        UiBindingId::from_name("play").value(),
        UiActionId::from_name("play").value(),
        "one statement of how a name becomes a number, whatever it names"
    );
}

#[test]
fn ui_listener_id_exposes_value_and_round_trips_wire_bytes() {
    assert!(UiListenerId::ZERO.is_zero());
    assert_eq!(UiListenerId::default(), UiListenerId::ZERO);
    assert_eq!(UiListenerId::default().value(), 0);

    let id = UiListenerId::new(0x0001_0000_0000_002a);
    assert!(!id.is_zero());
    assert_eq!(id.value(), 0x0001_0000_0000_002a);

    let mut bytes = [0u8; 8];
    id.abi_write(&mut bytes);
    assert_eq!(UiListenerId::abi_read(&bytes).unwrap(), id);
}
