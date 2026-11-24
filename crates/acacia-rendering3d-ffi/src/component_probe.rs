macro_rules! component_exists {
    ($kind:literal, $ty:ty, $exists:expr) => {{
        const _: () = assert!(
            <$ty as acacia_ecs::Component>::ENABLEABLE
                == acacia_scripting_ffi::ffi::component_probe::managed_component_enableable($kind),
            concat!(
                "the bindgen enableable flag of managed component kind ",
                stringify!($kind),
                " disagrees with the enablement ",
                stringify!($ty),
                " declares"
            )
        );
        Some((acacia_core::ComponentTypeId::of::<$ty>(), $exists))
    }};
}

pub(super) fn exists(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    match kind {
        12 => component_exists!(
            12,
            acacia_render3d::Camera3D,
            world
                .get_component::<acacia_render3d::Camera3D>(entity)
                .is_some()
        ),
        13 => component_exists!(
            13,
            acacia_light3d::DirectionalLight3D,
            world
                .get_component::<acacia_light3d::DirectionalLight3D>(entity)
                .is_some()
        ),
        14 => component_exists!(
            14,
            acacia_light3d::PointLight3D,
            world
                .get_component::<acacia_light3d::PointLight3D>(entity)
                .is_some()
        ),
        15 => component_exists!(
            15,
            acacia_light3d::SpotLight3D,
            world
                .get_component::<acacia_light3d::SpotLight3D>(entity)
                .is_some()
        ),
        16 => component_exists!(
            16,
            acacia_line::LineRendererData,
            world
                .get_component::<acacia_line::LineRendererData>(entity)
                .is_some()
        ),
        17 => component_exists!(
            17,
            acacia_line::TrailRendererData,
            world
                .get_component::<acacia_line::TrailRendererData>(entity)
                .is_some()
        ),
        18 => component_exists!(
            18,
            acacia_render3d::MeshRenderer3D,
            world
                .get_component::<acacia_render3d::MeshRenderer3D>(entity)
                .is_some()
        ),
        27 => component_exists!(
            27,
            acacia_render3d::MeshFilter3D,
            world
                .get_component::<acacia_render3d::MeshFilter3D>(entity)
                .is_some()
        ),
        28 => component_exists!(
            28,
            acacia_render3d::Decal,
            world
                .get_component::<acacia_render3d::Decal>(entity)
                .is_some()
        ),
        29 => component_exists!(
            29,
            acacia_render3d::SkinnedMeshRenderer3D,
            world
                .get_component::<acacia_render3d::SkinnedMeshRenderer3D>(entity)
                .is_some()
        ),
        30 => component_exists!(
            30,
            acacia_render3d::BillboardRenderer,
            world
                .get_component::<acacia_render3d::BillboardRenderer>(entity)
                .is_some()
        ),
        68 => component_exists!(
            68,
            acacia_light3d::RectLight,
            world
                .get_component::<acacia_light3d::RectLight>(entity)
                .is_some()
        ),
        69 => component_exists!(
            69,
            acacia_light3d::DiscLight,
            world
                .get_component::<acacia_light3d::DiscLight>(entity)
                .is_some()
        ),
        70 => component_exists!(
            70,
            acacia_light3d::ReflectionProbe,
            world
                .get_component::<acacia_light3d::ReflectionProbe>(entity)
                .is_some()
        ),
        81 => component_exists!(
            81,
            acacia_light3d::ProbeVolume,
            world
                .get_component::<acacia_light3d::ProbeVolume>(entity)
                .is_some()
        ),
        _ => None,
    }
}
