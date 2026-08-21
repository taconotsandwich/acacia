use super::*;

#[test]
fn dispatcher_starts_with_all_none() {
    let d = DataDispatcher::new();
    assert!(d.load.is_none());
    assert!(d.evict.is_none());
    assert!(d.reload.is_none());
}

#[test]
fn dispatcher_default_matches_new() {
    let d: DataDispatcher = Default::default();
    assert!(d.load.is_none());
    assert!(d.evict.is_none());
    assert!(d.reload.is_none());
}

#[test]
fn dispatcher_can_set_callbacks() {
    unsafe extern "C" fn dummy_load(_: *const u8, _: i32, _: u64, _: *const u8, _: i32) -> i32 {
        0
    }
    unsafe extern "C" fn dummy_evict(_: *const u8, _: i32) -> i32 {
        0
    }

    let mut d = DataDispatcher::new();
    d.load = Some(dummy_load);
    d.evict = Some(dummy_evict);

    assert!(d.load.is_some());
    assert!(d.evict.is_some());
}
