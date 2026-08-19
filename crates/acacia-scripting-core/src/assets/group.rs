use std::sync::OnceLock;

use dashmap::DashMap;

use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_loader::catalog::GroupId;
use acacia_loader::group_handle::GroupHandle;

use super::asset_server;
use super::error::AssetOpError;
use crate::handle_ids::alloc_handle;

static GROUP_HANDLES: OnceLock<DashMap<u64, GroupHandle>> = OnceLock::new();

pub(super) fn group_handles() -> &'static DashMap<u64, GroupHandle> {
    GROUP_HANDLES.get_or_init(DashMap::new)
}

fn track(group: GroupHandle) -> u64 {
    let handle = alloc_handle();
    group_handles().insert(handle, group);
    handle
}

fn group<T>(handle: u64, read: impl FnOnce(&GroupHandle) -> T) -> Result<T, AssetOpError> {
    group_handles()
        .get(&handle)
        .map(|group| read(&group))
        .ok_or(AssetOpError::InvalidGroupHandle)
}

/// Load every asset carrying a label, returning the group handle for them.
pub fn load_label(world: &World, label: &str) -> Result<u64, AssetOpError> {
    Ok(track(asset_server(world)?.load_label(label)))
}

/// Load every asset carrying a label at critical priority.
pub fn preload_label(world: &World, label: &str) -> Result<u64, AssetOpError> {
    Ok(track(asset_server(world)?.preload(label)))
}

/// Load every asset in one content group.
pub fn load_group(world: &World, group_id: GroupId) -> Result<u64, AssetOpError> {
    Ok(track(asset_server(world)?.load_group(group_id)))
}

/// Whether every asset in the group has arrived.
pub fn group_is_complete(handle: u64) -> Result<bool, AssetOpError> {
    group(handle, GroupHandle::is_complete)
}

/// Whether any asset in the group failed to load.
pub fn group_has_failed(handle: u64) -> Result<bool, AssetOpError> {
    group(handle, GroupHandle::has_failed)
}

/// How many assets the group covers.
pub fn group_total_count(handle: u64) -> Result<usize, AssetOpError> {
    group(handle, GroupHandle::total_count)
}

/// How many of the group's assets have loaded.
pub fn group_loaded_count(handle: u64) -> Result<usize, AssetOpError> {
    group(handle, GroupHandle::loaded_count)
}

/// How many of the group's assets have failed.
pub fn group_failed_count(handle: u64) -> Result<usize, AssetOpError> {
    group(handle, GroupHandle::failed_count)
}

/// How many detailed errors the group currently carries.
pub fn group_error_count(handle: u64) -> Result<usize, AssetOpError> {
    group(handle, |group| group.errors().len())
}

/// One of the group's errors: the asset that failed and why.
///
/// An unknown group and an index past the end are the same answer, as they were
/// when this read only ever came from managed code.
pub fn group_error_at(handle: u64, index: usize) -> Result<(AssetId, String), AssetOpError> {
    group_handles()
        .get(&handle)
        .and_then(|group| group.errors().into_iter().nth(index))
        .ok_or(AssetOpError::InvalidGroupErrorIndex)
}

/// Forget a group handle, releasing every asset reference it held.
pub fn dispose_group(handle: u64) -> Result<(), AssetOpError> {
    group_handles()
        .remove(&handle)
        .map(|_| ())
        .ok_or(AssetOpError::InvalidGroupHandle)
}
