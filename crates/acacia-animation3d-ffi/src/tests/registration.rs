use acacia_animation3d::{AnimationClip3D, engine};
use acacia_core::AssetId;
use acacia_loader::{Handle, UntypedHandle};
use acacia_scripting_core::assets::{alloc_asset_handle, release_asset_handle};
use acacia_scripting_ffi::ffi::asset::loaded::info::AnimationClip3DInfo;
use acacia_scripting_ffi::ffi::asset::loaded::loaded_asset_info;

#[test]
fn register_wires_loaded_animation_clip_query() {
    super::register();
    let typed = Handle::<AnimationClip3D>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&typed);
    assert!(acacia_loader::engine::handle_set_loaded(
        &typed,
        engine::clip_new(AssetId::NIL, 2.5, 60.0)
    ));
    let handle = alloc_asset_handle(UntypedHandle::from_typed(&typed));
    let info = loaded_asset_info::<AnimationClip3DInfo>(handle).expect("clip info registered");
    assert_eq!(info.duration, 2.5);
    assert_eq!(info.sample_rate, 60.0);
    assert_eq!(info.track_count, 0);
    release_asset_handle(handle).expect("release allocated handle");
}

#[test]
fn register_wires_animator3d_component_probe() {
    super::register();
    let mut world = acacia_ecs::World::new();
    let entity = world.spawn();
    assert_eq!(
        acacia_scripting_ffi::ffi::component_probe::managed_component_exists(&world, entity, 0),
        Some(false)
    );
    world.insert(
        entity,
        engine::animator_new(AssetId::NIL, 0, &acacia_animation_core::ParameterLayout::default()),
    );
    assert_eq!(
        acacia_scripting_ffi::ffi::component_probe::managed_component_exists(&world, entity, 0),
        Some(true)
    );
}
