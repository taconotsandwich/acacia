use alloc::sync::Arc;
use alloc::vec;

use super::*;
use crate::error::AssetError;
use crate::handle::Handle;
use acacia_core::{Asset, Resource};

struct DummyAsset;
impl Resource for DummyAsset {}
impl Asset for DummyAsset {
    const TYPE_NAME: &'static str = "DummyAsset";
}

fn make_handle(state: AssetState) -> (AssetId, UntypedHandle) {
    let id = AssetId::new();
    let handle = Handle::<DummyAsset>::new(id);
    match state {
        AssetState::NotLoaded => {}
        AssetState::Loading => {
            handle.set_loading();
        }
        AssetState::Loaded => {
            handle.set_loading();
            handle.set_loaded(DummyAsset);
        }
        AssetState::Failed => {
            handle.set_loading();
            handle.set_failed(Arc::new(AssetError::NotFound("test failure".to_string())));
        }
        AssetState::Missing => {
            handle.set_missing();
        }
        _ => panic!("no handle stands in state {state:?}"),
    }
    let untyped = UntypedHandle::from_typed(&handle);
    (id, untyped)
}

#[test]
fn empty_group_is_complete() {
    let group = GroupHandle::new(vec![]);
    assert!(group.is_complete());
    assert_eq!(group.progress(), 1.0);
    assert_eq!(group.total_count(), 0);
    assert_eq!(group.loaded_count(), 0);
    assert_eq!(group.failed_count(), 0);
    assert!(!group.has_failed());
}

#[test]
fn progress_tracking() {
    let h_loaded = make_handle(AssetState::Loaded);
    let h_loading = make_handle(AssetState::Loading);
    let h_failed = make_handle(AssetState::Failed);

    let group = GroupHandle::new(vec![h_loaded, h_loading, h_failed]);
    assert_eq!(group.total_count(), 3);
    assert_eq!(group.loaded_count(), 1);
    assert_eq!(group.failed_count(), 1);
    // 2 done out of 3
    let expected = 2.0 / 3.0;
    assert!((group.progress() - expected).abs() < f32::EPSILON);
}

#[test]
fn has_failed_detection() {
    let h_loaded = make_handle(AssetState::Loaded);
    let h_failed = make_handle(AssetState::Failed);

    let group = GroupHandle::new(vec![h_loaded, h_failed]);
    assert!(group.has_failed());
    assert!(!group.is_complete());
}

#[test]
fn all_loaded_is_complete() {
    let h1 = make_handle(AssetState::Loaded);
    let h2 = make_handle(AssetState::Loaded);
    let h3 = make_handle(AssetState::Loaded);

    let group = GroupHandle::new(vec![h1, h2, h3]);
    assert!(group.is_complete());
    assert!(!group.has_failed());
    assert_eq!(group.progress(), 1.0);
    assert_eq!(group.loaded_count(), 3);
    assert_eq!(group.total_count(), 3);
}

#[test]
fn asset_ids_returns_all_ids() {
    let h1 = make_handle(AssetState::Loaded);
    let h2 = make_handle(AssetState::Loading);
    let id1 = h1.0;
    let id2 = h2.0;

    let group = GroupHandle::new(vec![h1, h2]);
    let ids = group.asset_ids();
    assert_eq!(ids.len(), 2);
    assert!(ids.contains(&id1));
    assert!(ids.contains(&id2));
}

#[test]
fn errors_return_failed_assets_with_messages() {
    let loaded = make_handle(AssetState::Loaded);
    let failed = make_handle(AssetState::Failed);
    let failed_id = failed.0;

    let group = GroupHandle::new(vec![loaded, failed]);
    let errors = group.errors();

    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].0, failed_id);
    assert!(errors[0].1.contains("test failure"));
}
