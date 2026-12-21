use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_loader::Text;
use acacia_loader::handle::{Handle, UntypedHandle};
use acacia_scripting_core::ffi::world_ptr::enter_world;
use std::sync::Mutex;

use acacia_scripting_core::assets::alloc_asset_handle;

static WORLD_PTR_LOCK: Mutex<()> = Mutex::new(());

/// Binds `world` while `test` runs, so the entry points under test see a world
/// the way a managed dispatch window presents one.
pub(super) fn with_bound_world<R>(world: &mut World, test: impl FnOnce() -> R) -> R {
    let _lock = WORLD_PTR_LOCK.lock().unwrap();
    enter_world(world, |_| test()).expect("no world is bound")
}

pub(super) fn make_loaded_text_handle(text: &str) -> u64 {
    let handle = Handle::<Text>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    assert!(acacia_loader::engine::handle_set_loaded(
        &handle,
        Text::new(text.to_string())
    ));
    alloc_asset_handle(UntypedHandle::from_typed(&handle))
}
