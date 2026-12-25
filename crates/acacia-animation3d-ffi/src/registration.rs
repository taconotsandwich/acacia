use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::World;
use acacia_scripting_ffi::component_exists;
use acacia_scripting_ffi::ffi::component_probe::register_component_probe;

pub fn register() {
    struct Package;
    crate::commands::register();
    acacia_scripting_core::requested_assets::register::<Package>(&[
        <acacia_animation3d::AnimationClip3D as acacia_core::Asset>::TYPE_NAME,
        <acacia_animation3d::montage::Montage3D as acacia_core::Asset>::TYPE_NAME,
        <acacia_animation3d::MorphTargetData as acacia_core::Asset>::TYPE_NAME,
        "acacia.animation3d.animationgraph",
        "acacia.animation3d.skeleton",
        "acacia.animation3d.bonemask",
        "acacia.animation3d.mirrormapping",
        "acacia.animation3d.motiondatabase",
        "acacia.animation3d.parameterlayout",
        "acacia.animation3d.skin",
        "acacia.animation3d.retargetmap",
    ]);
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
    match kind {
        0 => component_exists!(0, world, entity, acacia_animation3d::Animator3D),
        _ => None,
    }
}

fn animation_clip(handle: u64) -> Option<acacia_scripting_ffi::ffi::asset::loaded::info::AnimationClip3DInfo> {
    let asset = acacia_scripting_core::assets::loaded_asset::<acacia_animation3d::AnimationClip3D>(handle)?;
    Some(acacia_scripting_ffi::ffi::asset::loaded::info::AnimationClip3DInfo {
        duration: asset.duration(),
        sample_rate: asset.sample_rate(),
        track_count: asset.track_count(),
    })
}

#[cfg(test)]
#[path = "tests/registration.rs"]
mod tests;
