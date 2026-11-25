use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::{Component, World};
use acacia_scripting_ffi::ffi::component_probe::{
    managed_component_enableable, register_component_probe,
};

pub fn register() {
    struct Package;
    crate::commands::register();
    register_component_probe::<Package>(component_probe);
    acacia_scripting_ffi::package_hooks::register_schedule_hooks::<Package>(
        acacia_scripting_ffi::package_hooks::ScheduleHooks {
            before_dispatch: Some(crate::checkpoints::install),
            ..Default::default()
        },
    );
    acacia_scripting_ffi::ffi::asset::loaded::register_loaded_asset_query(animation_clip);
    crate::retain_domain_ffi_exports();
}

fn component_probe(world: &World, entity: Entity, kind: u32) -> Option<(ComponentTypeId, bool)> {
    const _: () = assert!(
        <acacia_animation3d::Animator3D as Component>::ENABLEABLE
            == managed_component_enableable(0)
    );
    (kind == 0).then(|| {
        (
            ComponentTypeId::of::<acacia_animation3d::Animator3D>(),
            world
                .get_component::<acacia_animation3d::Animator3D>(entity)
                .is_some(),
        )
    })
}

fn animation_clip(
    handle: u64,
) -> Option<acacia_scripting_ffi::ffi::asset::loaded::info::AnimationClipInfo> {
    let asset =
        acacia_scripting_core::assets::loaded_asset::<acacia_animation3d::AnimationClip3D>(handle)?;
    Some(
        acacia_scripting_ffi::ffi::asset::loaded::info::AnimationClipInfo {
            duration: asset.duration,
            sample_rate: asset.sample_rate,
            track_count: asset.tracks.track_count(),
        },
    )
}
