use acacia_animation3d::AnimationClip3D;
use acacia_core::AssetId;
use acacia_loader::{Handle, UntypedHandle};
use acacia_scripting_core::assets::{alloc_asset_handle, release_asset_handle};
use acacia_scripting_ffi::ffi::asset::loaded::info::AnimationClipInfo;
use acacia_scripting_ffi::ffi::asset::loaded::loaded_asset_info;

#[test]
fn register_wires_loaded_animation_clip_query() {
    super::register();
    let typed = Handle::<AnimationClip3D>::new(AssetId::new());
    typed.set_loading();
    assert!(typed.set_loaded(AnimationClip3D::new(AssetId::NIL, 2.5, 60.0)));
    let handle = alloc_asset_handle(UntypedHandle::from_typed(&typed));
    let info = loaded_asset_info::<AnimationClipInfo>(handle).expect("clip info registered");
    assert_eq!(info.duration, 2.5);
    assert_eq!(info.sample_rate, 60.0);
    assert_eq!(info.track_count, 0);
    release_asset_handle(handle).expect("release allocated handle");
}
