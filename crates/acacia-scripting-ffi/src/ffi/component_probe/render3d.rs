pub(super) fn exists(
    world: &acacia_ecs::world::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    let _ = (world, entity);

    match kind {
        12 => gated_component_exists!(
            12,
            feature = "acacia-rendering3d",
            acacia_render3d::Camera3D,
            world
                .get_component::<acacia_render3d::Camera3D>(entity)
                .is_some()
        ),
        13 => gated_component_exists!(
            13,
            feature = "acacia-rendering3d",
            acacia_light3d::DirectionalLight3D,
            world
                .get_component::<acacia_light3d::DirectionalLight3D>(entity)
                .is_some()
        ),
        14 => gated_component_exists!(
            14,
            feature = "acacia-rendering3d",
            acacia_light3d::PointLight3D,
            world
                .get_component::<acacia_light3d::PointLight3D>(entity)
                .is_some()
        ),
        15 => gated_component_exists!(
            15,
            feature = "acacia-rendering3d",
            acacia_light3d::SpotLight3D,
            world
                .get_component::<acacia_light3d::SpotLight3D>(entity)
                .is_some()
        ),
        16 => gated_component_exists!(
            16,
            feature = "acacia-rendering3d",
            acacia_line::LineRendererData,
            world
                .get_component::<acacia_line::LineRendererData>(entity)
                .is_some()
        ),
        17 => gated_component_exists!(
            17,
            feature = "acacia-rendering3d",
            acacia_line::TrailRendererData,
            world
                .get_component::<acacia_line::TrailRendererData>(entity)
                .is_some()
        ),
        18 => gated_component_exists!(
            18,
            feature = "acacia-rendering3d",
            acacia_render3d::MeshRenderer3D,
            world
                .get_component::<acacia_render3d::MeshRenderer3D>(entity)
                .is_some()
        ),
        27 => gated_component_exists!(
            27,
            feature = "acacia-rendering3d",
            acacia_render3d::MeshFilter3D,
            world
                .get_component::<acacia_render3d::MeshFilter3D>(entity)
                .is_some()
        ),
        28 => gated_component_exists!(
            28,
            feature = "acacia-rendering3d",
            acacia_render3d::Decal,
            world
                .get_component::<acacia_render3d::Decal>(entity)
                .is_some()
        ),
        29 => gated_component_exists!(
            29,
            feature = "acacia-rendering3d",
            acacia_render3d::SkinnedMeshRenderer3D,
            world
                .get_component::<acacia_render3d::SkinnedMeshRenderer3D>(entity)
                .is_some()
        ),
        30 => gated_component_exists!(
            30,
            feature = "acacia-rendering3d",
            acacia_render3d::BillboardRenderer,
            world
                .get_component::<acacia_render3d::BillboardRenderer>(entity)
                .is_some()
        ),
        68 => gated_component_exists!(
            68,
            feature = "acacia-rendering3d",
            acacia_light3d::RectLight,
            world
                .get_component::<acacia_light3d::RectLight>(entity)
                .is_some()
        ),
        69 => gated_component_exists!(
            69,
            feature = "acacia-rendering3d",
            acacia_light3d::DiscLight,
            world
                .get_component::<acacia_light3d::DiscLight>(entity)
                .is_some()
        ),
        70 => gated_component_exists!(
            70,
            feature = "acacia-rendering3d",
            acacia_light3d::ReflectionProbe,
            world
                .get_component::<acacia_light3d::ReflectionProbe>(entity)
                .is_some()
        ),
        76 => gated_component_exists!(
            76,
            feature = "acacia-terrain3d",
            acacia_terrain::Terrain3D,
            world
                .get_component::<acacia_terrain::Terrain3D>(entity)
                .is_some()
        ),
        77 => gated_component_exists!(
            77,
            feature = "acacia-terrain3d",
            acacia_terrain::TerrainStreamingSource,
            world
                .get_component::<acacia_terrain::TerrainStreamingSource>(entity)
                .is_some()
        ),
        81 => gated_component_exists!(
            81,
            feature = "acacia-rendering3d",
            acacia_light3d::ProbeVolume,
            world
                .get_component::<acacia_light3d::ProbeVolume>(entity)
                .is_some()
        ),
        82 => gated_component_exists!(
            82,
            feature = "acacia-tilemap3d",
            acacia_tilemap::tilemap3d::Tilemap3D,
            world
                .get_component::<acacia_tilemap::tilemap3d::Tilemap3D>(entity)
                .is_some()
        ),
        _ => None,
    }
}
