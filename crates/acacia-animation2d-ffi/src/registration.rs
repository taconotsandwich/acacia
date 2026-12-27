use acacia_scripting_ffi::component_exists;

pub fn register() {
    struct Package;
    crate::commands::register();
    acacia_scripting_core::requested_assets::register::<Package>(&[
        <acacia_animation2d::SpriteAnimationClip as acacia_core::Asset>::TYPE_NAME,
        <acacia_animation2d::skeleton::Skeleton2D as acacia_core::Asset>::TYPE_NAME,
        <acacia_animation2d::skeleton::Skin2D as acacia_core::Asset>::TYPE_NAME,
        <acacia_animation2d::tracks::AnimationClip2D as acacia_core::Asset>::TYPE_NAME,
        <acacia_animation2d::graph::AnimationGraph2D as acacia_core::Asset>::TYPE_NAME,
        <acacia_animation2d::montage::Montage2D as acacia_core::Asset>::TYPE_NAME,
    ]);
    acacia_scripting_ffi::ffi::component_probe::register_component_probe::<Package>(component_probe);
    crate::retain_domain_ffi_exports();
}

fn component_probe(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    match kind {
        36 => component_exists!(36, world, entity, acacia_animation2d::SpriteAnimator),
        90 => component_exists!(90, world, entity, acacia_animation2d::Animator2D),
        91 => component_exists!(91, world, entity, acacia_animation2d::SkeletonRenderer),
        92 => component_exists!(92, world, entity, acacia_animation2d::SkeletonShadowCaster),
        93 => component_exists!(93, world, entity, acacia_animation2d::SocketAttachment2D),
        94 => component_exists!(94, world, entity, acacia_animation2d::TransformAnimationTarget2D),
        95 => component_exists!(95, world, entity, acacia_animation2d::SkeletonCollider),
        96 => component_exists!(96, world, entity, acacia_animation2d::RagdollMapping2D),
        _ => None,
    }
}
