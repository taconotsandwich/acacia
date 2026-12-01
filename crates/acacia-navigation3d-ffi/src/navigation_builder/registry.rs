use acacia_navigation3d::bake::NavMeshBuilder3D;
use acacia_scripting_core::handle_tables::SyncHandleTable;

static BUILDER_REGISTRY: SyncHandleTable<NavMeshBuilder3D> = SyncHandleTable::new();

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
