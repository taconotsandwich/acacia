#[cfg(feature = "acacia-audio")]
use acacia_audio::AudioClip;
use acacia_core::AssetId;
use acacia_ecs::World;
#[cfg(feature = "acacia-rendering")]
use acacia_image::Texture;
use acacia_loader::Text;
use acacia_loader::handle::{Handle, UntypedHandle};
use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
use std::sync::{Mutex, MutexGuard};

use acacia_scripting_core::assets::alloc_asset_handle;

static WORLD_PTR_LOCK: Mutex<()> = Mutex::new(());

/// Installs the thread-local world pointer for the length of a test, so the
/// entry points under test see a world the way a managed dispatch window
/// presents one.
pub(super) struct WorldPtrTestGuard {
    _lock: MutexGuard<'static, ()>,
}

impl WorldPtrTestGuard {
    pub(super) fn new(world: &mut World) -> Self {
        let lock = WORLD_PTR_LOCK.lock().unwrap();
        assert!(set_world_ptr(world as *mut World));
        Self { _lock: lock }
    }
}

impl Drop for WorldPtrTestGuard {
    fn drop(&mut self) {
        assert!(clear_world_ptr());
    }
}

pub(super) fn make_loaded_text_handle(text: &str) -> u64 {
    let handle = Handle::<Text>::new(AssetId::new());
    handle.set_loading();
    assert!(handle.set_loaded(Text {
        text: text.to_string()
    }));
    alloc_asset_handle(UntypedHandle::from_typed(&handle))
}

#[cfg(feature = "acacia-audio")]
pub(super) fn make_loaded_audio_clip_handle(clip: AudioClip) -> u64 {
    let handle = Handle::<AudioClip>::new(AssetId::new());
    handle.set_loading();
    assert!(handle.set_loaded(clip));
    alloc_asset_handle(UntypedHandle::from_typed(&handle))
}

#[cfg(feature = "acacia-rendering")]
pub(super) fn make_loaded_image_handle(image: Texture) -> u64 {
    let handle = Handle::<Texture>::new(AssetId::new());
    handle.set_loading();
    assert!(handle.set_loaded(image));
    alloc_asset_handle(UntypedHandle::from_typed(&handle))
}
