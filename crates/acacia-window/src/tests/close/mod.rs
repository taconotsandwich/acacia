use super::*;

#[test]
fn deferred_gestures_are_coalesced_and_remain_scoped_to_their_window() {
    let mut requests = WindowCloseRequests::default();
    let editor = WindowId::PRIMARY;
    let panel = acacia_core::engine::window_id_from_raw(1);
    requests.defer(editor);
    assert!(requests.request(editor));
    assert!(requests.request(editor));
    assert!(!requests.request(panel));
    assert!(requests.take(editor));
    assert!(!requests.take(editor));
    assert!(!requests.take(panel));
    assert!(requests.request(editor), "a cancelled close may be requested again");
    requests.forget(editor);
    assert!(!requests.take(editor));
    assert!(!requests.request(editor));
}
