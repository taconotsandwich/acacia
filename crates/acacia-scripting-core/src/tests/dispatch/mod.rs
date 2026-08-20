use super::*;

#[test]
fn dispatcher_starts_with_all_none() {
    let d = ScriptDispatcher::new();
    assert!(d.dispatch_packet.is_none());
}

#[test]
fn dispatcher_default_matches_new() {
    let d: ScriptDispatcher = Default::default();
    assert!(d.dispatch_packet.is_none());
}

#[test]
fn dispatcher_can_set_callbacks() {
    unsafe extern "C" fn dummy_packet(_packet: *mut u8, _packet_len: u32) -> u32 {
        0
    }
    let mut d = ScriptDispatcher::new();
    d.dispatch_packet = Some(dummy_packet);

    assert!(d.dispatch_packet.is_some());
}
