use super::*;
use acacia_core::{Asset, AssetId, Resource};
use acacia_loader::error::AssetError;
use acacia_loader::handle::{Handle, UntypedHandle};

struct DummyAsset;
impl Resource for DummyAsset {}
impl Asset for DummyAsset {
    const TYPE_NAME: &'static str = "DummyAsset";
}

fn make_loaded_handle() -> (AssetId, UntypedHandle) {
    let id = AssetId::new();
    let handle = Handle::<DummyAsset>::new(id);
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, DummyAsset);
    (id, UntypedHandle::from_typed(&handle))
}

fn make_loading_handle() -> (AssetId, UntypedHandle) {
    let id = AssetId::new();
    let handle = Handle::<DummyAsset>::new(id);
    acacia_loader::engine::handle_set_loading(&handle);
    (id, UntypedHandle::from_typed(&handle))
}

fn make_failed_handle() -> (AssetId, UntypedHandle) {
    let id = AssetId::new();
    let handle = Handle::<DummyAsset>::new(id);
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_failed(&handle, alloc::sync::Arc::new(AssetError::NotFound("test".to_string())));
    (id, UntypedHandle::from_typed(&handle))
}

#[test]
fn initial_state_is_loading() {
    let group = GroupHandle::new(vec![make_loading_handle()]);
    let op = NodeLoadOperation::new(group, "test.acacia".to_string());
    assert_eq!(op.state(), NodeLoadOpState::Loading);
    assert!(!op.is_ready());
    assert!(!op.is_complete());
}

#[test]
fn tick_transitions_to_ready_when_assets_loaded() {
    let group = GroupHandle::new(vec![make_loaded_handle(), make_loaded_handle()]);
    let op = NodeLoadOperation::new(group, "test.acacia".to_string());

    op.tick();

    assert_eq!(op.state(), NodeLoadOpState::Ready);
    assert!(op.is_ready());
    assert_eq!(op.progress(), 0.9);
}

#[test]
fn tick_transitions_to_ready_when_an_asset_failure_settles() {
    let group = GroupHandle::new(vec![make_loaded_handle(), make_failed_handle()]);
    let op = NodeLoadOperation::new(group, "test.acacia".to_string());

    op.tick();

    assert_eq!(op.state(), NodeLoadOpState::Ready);
    assert!(!op.has_failed());
}

#[test]
fn allow_activation_from_ready() {
    let group = GroupHandle::new(vec![make_loaded_handle()]);
    let op = NodeLoadOperation::new(group, "test.acacia".to_string());

    op.tick();
    assert!(op.allow_activation());
    assert_eq!(op.state(), NodeLoadOpState::Queued);
    assert_eq!(op.progress(), 0.9);
}

#[test]
fn allow_activation_from_loading_fails() {
    let group = GroupHandle::new(vec![make_loading_handle()]);
    let op = NodeLoadOperation::new(group, "test.acacia".to_string());

    assert!(!op.allow_activation());
    assert_eq!(op.state(), NodeLoadOpState::Loading);
}

#[test]
fn mark_complete_sets_progress_to_one() {
    let group = GroupHandle::new(vec![make_loaded_handle()]);
    let op = NodeLoadOperation::new(group, "test.acacia".to_string());

    op.tick();
    op.allow_activation();
    op.mark_complete();

    assert!(op.is_complete());
    assert_eq!(op.progress(), 1.0);
}

#[test]
fn cancel_from_loading() {
    let group = GroupHandle::new(vec![make_loading_handle()]);
    let op = NodeLoadOperation::new(group, "test.acacia".to_string());

    assert!(op.cancel());
    assert!(op.is_cancelled());
}

#[test]
fn cancel_from_complete_fails() {
    let group = GroupHandle::new(vec![make_loaded_handle()]);
    let op = NodeLoadOperation::new(group, "test.acacia".to_string());

    op.tick();
    op.allow_activation();
    op.mark_complete();

    assert!(!op.cancel());
    assert!(op.is_complete());
}

#[test]
fn progress_during_loading() {
    let group = GroupHandle::new(vec![make_loaded_handle(), make_loading_handle()]);
    let op = NodeLoadOperation::new(group, "test.acacia".to_string());

    let progress = op.progress();
    assert!(progress > 0.0 && progress < 0.9);
}

#[test]
fn empty_group_immediately_ready() {
    let group = GroupHandle::new(vec![]);
    let op = NodeLoadOperation::new(group, "empty.acacia".to_string());

    op.tick();

    assert_eq!(op.state(), NodeLoadOpState::Ready);
}

#[test]
fn clone_shares_state() {
    let group = GroupHandle::new(vec![make_loaded_handle()]);
    let op1 = NodeLoadOperation::new(group, "test.acacia".to_string());
    let op2 = op1.clone();

    op1.tick();
    assert_eq!(op2.state(), NodeLoadOpState::Ready);
}

#[test]
fn node_id_initially_none() {
    let group = GroupHandle::new(vec![]);
    let op = NodeLoadOperation::new(group, "test.acacia".to_string());
    assert!(op.node_id().is_none());
}

#[test]
fn set_node_id_and_read_back() {
    let group = GroupHandle::new(vec![]);
    let op = NodeLoadOperation::new(group, "test.acacia".to_string());
    let id = acacia_core::__private::fresh_uuid();
    op.set_node_id(id);
    assert_eq!(op.node_id(), Some(id));
}

#[test]
fn mark_failed_sets_failed_state() {
    let group = GroupHandle::new(vec![make_loading_handle()]);
    let op = NodeLoadOperation::new(group, "test.acacia".to_string());
    assert_eq!(op.state(), NodeLoadOpState::Loading);
    op.mark_failed();
    assert!(op.has_failed());
    assert_eq!(op.state(), NodeLoadOpState::Failed);
}
