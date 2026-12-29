use acacia_scripting_ffi::component_exists;

pub(super) fn exists(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    match kind {
        12 => component_exists!(12, world, entity, acacia_render3d::Camera3D),
        13 => component_exists!(13, world, entity, acacia_light3d::DirectionalLight3D),
        14 => component_exists!(14, world, entity, acacia_light3d::PointLight3D),
        15 => component_exists!(15, world, entity, acacia_light3d::SpotLight3D),
        16 => component_exists!(16, world, entity, acacia_line::LineRenderer),
        17 => component_exists!(17, world, entity, acacia_line::TrailRenderer),
        18 => component_exists!(18, world, entity, acacia_render3d::MeshRenderer),
        27 => component_exists!(27, world, entity, acacia_render3d::MeshFilter),
        28 => component_exists!(28, world, entity, acacia_render3d::Decal),
        29 => component_exists!(29, world, entity, acacia_render3d::SkinnedMeshRenderer),
        30 => component_exists!(30, world, entity, acacia_render3d::BillboardRenderer),
        68 => component_exists!(68, world, entity, acacia_light3d::RectLight),
        69 => component_exists!(69, world, entity, acacia_light3d::DiscLight),
        70 => component_exists!(70, world, entity, acacia_light3d::ReflectionProbe),
        81 => component_exists!(81, world, entity, acacia_light3d::ProbeVolume),
        97 => component_exists!(97, world, entity, acacia_render3d::InstancedMeshRenderer),
        _ => None,
    }
}
