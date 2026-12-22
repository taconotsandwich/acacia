use acacia_ffi_abi::SyncHandleTable;
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation3d::bake::{BakeHandle, NavMeshBuilder3D};

pub(super) struct AsyncBakeEntry {
    pub(super) agent_type_id: NavAgentTypeId,
    pub(super) handle: BakeHandle,
}

static BUILDER_REGISTRY: SyncHandleTable<NavMeshBuilder3D> = SyncHandleTable::new();
static ASYNC_BAKE_REGISTRY: SyncHandleTable<AsyncBakeEntry> = SyncHandleTable::new();

pub(super) fn insert_new_builder() -> u64 {
    BUILDER_REGISTRY.insert(NavMeshBuilder3D::new()).unwrap_or(0)
}

pub(super) fn remove_builder(handle: u64) -> bool {
    BUILDER_REGISTRY.remove(handle).is_some()
}

pub(super) fn with_builder_mut<R>(handle: u64, f: impl FnOnce(&mut NavMeshBuilder3D) -> R) -> Option<R> {
    BUILDER_REGISTRY.with_mut(handle, f)
}

pub(super) fn clone_builder(handle: u64) -> Option<NavMeshBuilder3D> {
    BUILDER_REGISTRY.with_mut(handle, |entry| entry.clone())
}

pub(super) fn insert_async_bake(agent_type_id: NavAgentTypeId, handle: BakeHandle) -> u64 {
    ASYNC_BAKE_REGISTRY
        .insert(AsyncBakeEntry { agent_type_id, handle })
        .unwrap_or(0)
}

pub(super) fn with_async_bake_mut<R>(handle: u64, f: impl FnOnce(&mut AsyncBakeEntry) -> R) -> Option<R> {
    ASYNC_BAKE_REGISTRY.with_mut(handle, f)
}

pub(super) fn remove_async_bake(handle: u64) -> Option<AsyncBakeEntry> {
    ASYNC_BAKE_REGISTRY.remove(handle)
}
