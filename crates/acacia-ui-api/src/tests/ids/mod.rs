//! What an authored name derives, wherever it is written.

use crate::abi::AbiType;
use crate::ids::{UIActionId, UIBindingId, UIListenerId};

#[test]
fn an_authored_name_derives_one_identity_for_every_surface() {
    assert_eq!(UIBindingId::from_name(""), UIBindingId::NONE);
    assert_eq!(UIBindingId::from_name("score").value(), 0xd22f_9095);
    assert_ne!(UIBindingId::from_name("score"), UIBindingId::from_name("health"));
    assert_eq!(
        UIBindingId::from_name("play").value(),
        UIActionId::from_name("play").value(),
        "one statement of how a name becomes a number, whatever it names"
    );
}

#[test]
fn ui_listener_id_exposes_value_and_round_trips_wire_bytes() {
    assert!(UIListenerId::NONE.is_none());
    assert_eq!(UIListenerId::default(), UIListenerId::NONE);
    assert_eq!(UIListenerId::default().value(), 0);

    let id = UIListenerId::new(0x0001_0000_0000_002a);
    assert!(!id.is_none());
    assert_eq!(id.value(), 0x0001_0000_0000_002a);

    let mut bytes = [0u8; 8];
    id.abi_write(&mut bytes);
    assert_eq!(UIListenerId::abi_read(&bytes).unwrap(), id);
}
