use super::*;
use acacia_core::Resource;

struct TestAsset {
    value: u32,
}
impl Resource for TestAsset {}
impl Asset for TestAsset {
    const TYPE_NAME: &'static str = "TestAsset";
}

struct OtherAsset;
impl Resource for OtherAsset {}
impl Asset for OtherAsset {
    const TYPE_NAME: &'static str = "OtherAsset";
}

#[test]
fn handle_new_is_not_loaded() {
    let h = Handle::<TestAsset>::new(AssetId::new());
    assert_eq!(h.state(), AssetState::NotLoaded);
    assert!(h.get().is_none());
    assert!(h.error().is_none());
}

#[test]
fn loaded_handles_share_a_payload_but_keep_reload_and_lifetime_independent() {
    let id = AssetId::new();
    let asset = Arc::new(TestAsset { value: 42 });
    let weak = Arc::downgrade(&asset);
    let first = Handle::from_loaded(id, Arc::clone(&asset));
    let second = Handle::from_loaded(id, Arc::clone(&asset));
    assert_eq!(first.id(), id);
    assert_eq!(first.state(), AssetState::Loaded);
    assert_eq!(first.ref_count(), 1);
    assert!(first.error().is_none());
    assert!(Arc::ptr_eq(&first.get().unwrap(), &asset));
    assert!(Arc::ptr_eq(&second.get().unwrap(), &asset));
    assert!(!first.set_loading());
    assert!(first.reload_with(TestAsset { value: 7 }));
    assert_eq!(first.get().unwrap().value, 7);
    assert_eq!(second.get().unwrap().value, 42);
    assert!(Arc::ptr_eq(&second.get().unwrap(), &asset));
    drop(asset);
    assert!(weak.upgrade().is_some());
    first.set_missing();
    assert!(first.get().is_none());
    assert_eq!(second.state(), AssetState::Loaded);
    drop(second);
    assert!(weak.upgrade().is_none());
}

#[test]
fn handle_state_not_loaded_to_loading() {
    let h = Handle::<TestAsset>::new(AssetId::new());
    assert!(h.set_loading());
    assert_eq!(h.state(), AssetState::Loading);
}

#[test]
fn handle_state_loading_to_loaded() {
    let h = Handle::<TestAsset>::new(AssetId::new());
    h.set_loading();
    assert!(h.set_loaded(TestAsset { value: 42 }));
    assert_eq!(h.state(), AssetState::Loaded);
    assert_eq!(h.get().unwrap().value, 42);
}

#[test]
fn handle_state_loading_to_failed() {
    let h = Handle::<TestAsset>::new(AssetId::new());
    h.set_loading();
    assert!(h.set_failed(Arc::new(AssetError::NotFound("test".into()))));
    assert_eq!(h.state(), AssetState::Failed);
    assert!(h.error().is_some());
    assert!(h.get().is_none());
}

#[test]
fn successful_reload_clears_previous_error() {
    let h = Handle::<TestAsset>::new(AssetId::new());
    h.set_loading();
    assert!(h.set_failed(Arc::new(AssetError::NotFound("old".into()))));
    assert!(h.error().is_some());

    h.inner.state.store(AssetState::Loading as u8, Ordering::Release);
    assert!(h.set_loaded(TestAsset { value: 7 }));
    assert_eq!(h.state(), AssetState::Loaded);
    assert!(h.error().is_none());
}

#[test]
fn later_failure_replaces_error_detail() {
    let h = Handle::<TestAsset>::new(AssetId::new());
    h.set_loading();
    assert!(h.set_failed(Arc::new(AssetError::NotFound("old".into()))));

    h.inner.state.store(AssetState::Loading as u8, Ordering::Release);
    assert!(h.set_failed(Arc::new(AssetError::NoLoader("new".into()))));
    assert!(matches!(
        h.error().as_deref(),
        Some(AssetError::NoLoader(message)) if message == "new"
    ));
}

#[test]
fn handle_get_returns_none_when_not_loaded() {
    let h = Handle::<TestAsset>::new(AssetId::new());
    assert!(h.get().is_none());
    h.set_loading();
    assert!(h.get().is_none());
}

#[test]
fn handle_clone_increments_ref_count() {
    let h = Handle::<TestAsset>::new(AssetId::new());
    assert_eq!(h.ref_count(), 1);
    let h2 = h.clone();
    assert_eq!(h.ref_count(), 2);
    assert_eq!(h2.ref_count(), 2);
}

#[test]
fn handle_drop_decrements_ref_count() {
    let h = Handle::<TestAsset>::new(AssetId::new());
    let h2 = h.clone();
    assert_eq!(h.ref_count(), 2);
    drop(h2);
    assert_eq!(h.ref_count(), 1);
}

#[test]
fn handle_clones_share_state() {
    let h = Handle::<TestAsset>::new(AssetId::new());
    let h2 = h.clone();
    h.set_loading();
    assert_eq!(h2.state(), AssetState::Loading);
    h.set_loaded(TestAsset { value: 99 });
    assert_eq!(h2.state(), AssetState::Loaded);
    assert_eq!(h2.get().unwrap().value, 99);
}

#[test]
fn handle_id_preserved() {
    let id = AssetId::new();
    let h = Handle::<TestAsset>::new(id);
    assert_eq!(h.id(), id);
}

#[test]
fn handle_double_set_loaded_fails() {
    let h = Handle::<TestAsset>::new(AssetId::new());
    h.set_loading();
    assert!(h.set_loaded(TestAsset { value: 1 }));
    // Second set_loaded should fail (state already Loaded, CAS from Loading fails)
    assert!(!h.set_loaded(TestAsset { value: 2 }));
    assert_eq!(h.get().unwrap().value, 1);
}

#[test]
fn handle_cannot_skip_to_loaded() {
    let h = Handle::<TestAsset>::new(AssetId::new());
    // Try to go directly from NotLoaded to Loaded -- state CAS should fail
    assert!(!h.set_loaded(TestAsset { value: 1 }));
    assert_eq!(h.state(), AssetState::NotLoaded);
}

#[test]
fn untyped_handle_from_typed() {
    let h = Handle::<TestAsset>::new(AssetId::new());
    let id = h.id();
    let untyped = UntypedHandle::from_typed(&h);
    assert_eq!(untyped.id(), id);
    assert_eq!(untyped.state(), AssetState::NotLoaded);
}

#[test]
fn untyped_handle_typed_round_trip() {
    let h = Handle::<TestAsset>::new(AssetId::new());
    h.set_loading();
    h.set_loaded(TestAsset { value: 77 });

    let untyped = UntypedHandle::from_typed(&h);
    let recovered = untyped.typed::<TestAsset>().expect("downcast should work");
    assert_eq!(recovered.id(), h.id());
    assert_eq!(recovered.state(), AssetState::Loaded);
    assert_eq!(recovered.get().unwrap().value, 77);
}

#[test]
fn untyped_handle_wrong_type_returns_none() {
    let h = Handle::<TestAsset>::new(AssetId::new());
    let untyped = UntypedHandle::from_typed(&h);
    assert!(untyped.typed::<OtherAsset>().is_none());
}

/// The slot ends up naming the stored asset with one logical reference of its
/// own, the handle it held gives its reference back, and a slot of another
/// type is left alone.
#[test]
fn untyped_handle_stores_into_a_slot_of_its_type_only() {
    let stored = Handle::<TestAsset>::new(AssetId::new());
    let replaced = Handle::<TestAsset>::new(AssetId::new());
    let mut slot = replaced.clone();
    assert_eq!(replaced.ref_count(), 2);

    assert!(UntypedHandle::from_typed(&stored).store_into(&mut slot));
    assert_eq!(slot.id(), stored.id());
    assert_eq!(stored.ref_count(), 2);
    assert_eq!(replaced.ref_count(), 1);

    let mut other = Handle::<OtherAsset>::new(AssetId::new());
    let other_id = other.id();
    assert!(!UntypedHandle::from_typed(&stored).store_into(&mut other));
    assert_eq!(other.id(), other_id);
    assert!(!UntypedHandle::from_typed(&stored).store_into(&mut 7_u32));
    assert_eq!(stored.ref_count(), 2);
}

#[test]
fn untyped_handle_reports_the_rust_type_of_its_asset() {
    let test = UntypedHandle::from_typed(&Handle::<TestAsset>::new(AssetId::new()));
    let other = UntypedHandle::from_typed(&Handle::<OtherAsset>::new(AssetId::new()));
    assert_eq!(test.asset_type_name(), core::any::type_name::<TestAsset>());
    assert_eq!(test.asset_type_id(), TypeId::of::<TestAsset>());
    assert_eq!(other.asset_type_name(), core::any::type_name::<OtherAsset>());
    assert_eq!(other.asset_type_id(), TypeId::of::<OtherAsset>());
}

#[test]
#[cfg(feature = "std")]
fn concurrent_set_loaded_from_multiple_threads() {
    use std::thread;

    let h = Handle::<TestAsset>::new(AssetId::new());
    h.set_loading();

    let handles: Vec<_> = (0..10)
        .map(|i| {
            let hc = h.clone();
            thread::spawn(move || hc.set_loaded(TestAsset { value: i }))
        })
        .collect();

    let results: Vec<bool> = handles.into_iter().map(|jh| jh.join().unwrap()).collect();
    let success_count = results.iter().filter(|&&r| r).count();
    assert_eq!(success_count, 1, "exactly one thread should succeed");
    assert_eq!(h.state(), AssetState::Loaded);
}

#[test]
#[cfg(feature = "std")]
fn state_leaves_loading_only_after_payload_is_visible() {
    use std::thread;

    for iteration in 0..256u32 {
        let h = Handle::<TestAsset>::new(AssetId::new());
        h.set_loading();
        let reader = h.clone();
        let reader_thread = thread::spawn(move || {
            while reader.state() == AssetState::Loading {
                thread::yield_now();
            }
            assert_eq!(reader.state(), AssetState::Loaded);
            let data = reader
                .get()
                .expect("payload must be visible as soon as state is Loaded");
            assert_eq!(data.value, iteration);
            assert!(reader.error().is_none());
        });
        if iteration % 2 == 0 {
            assert!(h.set_loaded(TestAsset { value: iteration }));
        } else {
            let untyped = UntypedHandle::from_typed(&h);
            assert!(untyped.erased_set_loaded(Box::new(TestAsset { value: iteration })));
        }
        reader_thread.join().unwrap();
    }
}

#[test]
fn handle_add_ref_remove_ref() {
    let h = Handle::<TestAsset>::new(AssetId::new());
    assert_eq!(h.ref_count(), 1);
    h.add_ref();
    assert_eq!(h.ref_count(), 2);
    h.remove_ref();
    assert_eq!(h.ref_count(), 1);
}

#[test]
fn handle_remove_ref_does_not_underflow() {
    let h = Handle::<TestAsset>::new(AssetId::new());
    h.remove_ref();
    assert_eq!(h.ref_count(), 0);
    h.remove_ref();
    assert_eq!(h.ref_count(), 0);
}

#[test]
fn handle_send_sync_compile_check() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<Handle<TestAsset>>();
    assert_send_sync::<UntypedHandle>();
}

#[test]
fn reload_with_swaps_data() {
    let h = Handle::<TestAsset>::new(AssetId::new());
    h.set_loading();
    h.set_loaded(TestAsset { value: 1 });
    assert_eq!(h.state(), AssetState::Loaded);
    assert_eq!(h.get().unwrap().value, 1);

    assert!(h.reload_with(TestAsset { value: 2 }));
    assert_eq!(h.state(), AssetState::Loaded);
    assert_eq!(h.get().unwrap().value, 2);
}

#[test]
fn reload_with_fails_when_not_loaded() {
    let h = Handle::<TestAsset>::new(AssetId::new());
    assert!(!h.reload_with(TestAsset { value: 99 }));
    assert_eq!(h.state(), AssetState::NotLoaded);

    h.set_loading();
    assert!(!h.reload_with(TestAsset { value: 99 }));
    assert_eq!(h.state(), AssetState::Loading);
}

#[test]
fn untyped_erased_set_loaded() {
    let h = Handle::<TestAsset>::new(AssetId::new());
    h.set_loading();
    let untyped = UntypedHandle::from_typed(&h);

    let data: Box<dyn Any + Send + Sync> = Box::new(TestAsset { value: 55 });
    assert!(untyped.erased_set_loaded(data));
    assert_eq!(h.state(), AssetState::Loaded);
    assert_eq!(h.get().unwrap().value, 55);
}

#[test]
fn untyped_erased_set_loaded_wrong_type_fails() {
    let h = Handle::<TestAsset>::new(AssetId::new());
    h.set_loading();
    let untyped = UntypedHandle::from_typed(&h);

    let data: Box<dyn Any + Send + Sync> = Box::new(OtherAsset);
    assert!(!untyped.erased_set_loaded(data));
    assert_eq!(h.state(), AssetState::Loading);
}

#[test]
fn untyped_erased_set_failed() {
    let h = Handle::<TestAsset>::new(AssetId::new());
    h.set_loading();
    let untyped = UntypedHandle::from_typed(&h);

    assert!(untyped.erased_set_failed(Arc::new(AssetError::NotFound("dep failed".into()))));
    assert_eq!(h.state(), AssetState::Failed);
}

#[test]
fn set_missing_from_loaded_clears_data() {
    let h = Handle::<TestAsset>::new(AssetId::new());
    h.set_loading();
    h.set_loaded(TestAsset { value: 42 });
    assert_eq!(h.state(), AssetState::Loaded);
    assert!(h.get().is_some());

    assert!(h.set_missing());
    assert_eq!(h.state(), AssetState::Missing);
    assert!(h.get().is_none(), "data should be cleared after set_missing");
}

#[test]
fn erased_set_missing_from_loaded() {
    let h = Handle::<TestAsset>::new(AssetId::new());
    h.set_loading();
    h.set_loaded(TestAsset { value: 10 });
    let untyped = UntypedHandle::from_typed(&h);

    untyped.erased_set_missing();
    assert_eq!(h.state(), AssetState::Missing);
    assert!(h.get().is_none());
}

#[test]
fn untyped_handle_with_loaded_visits_resident_payload_only_when_loaded() {
    let h = Handle::<TestAsset>::new(AssetId::new());
    let untyped = UntypedHandle::from_typed(&h);
    assert!(!untyped.with_loaded(&mut |_| panic!("unloaded handle must not invoke visitor")));

    assert!(h.set_loading());
    assert!(h.set_loaded(TestAsset { value: 77 }));

    let mut visited_value = None;
    assert!(untyped.with_loaded(&mut |payload| {
        visited_value = payload.downcast_ref::<TestAsset>().map(|asset| asset.value);
    }));
    assert_eq!(visited_value, Some(77));
}
