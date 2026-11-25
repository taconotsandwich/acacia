use acacia_ecs::World;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiBool, FfiEntity, StatusCode};
use acacia_scripting_ffi::ffi::component_probe::{
    acacia_component_exists, acacia_component_first, acacia_component_get_enabled,
    acacia_component_set_enabled,
};

const COMPONENT_CATEGORY: u32 = 0;

/// Read the enable bit through the export; `output` keeps its value when the
/// export fails.
fn get_enabled(entity: FfiEntity, kind: u32, output: &mut FfiBool) -> StatusCode {
    acacia_component_get_enabled(entity, kind, Out::from(output))
}

/// Read the first kind in `category`; `output` keeps its value on failure.
fn component_first(entity: FfiEntity, category: u32, output: &mut u32) -> StatusCode {
    acacia_component_first(entity, category, Out::from(output))
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test checks the enable bit the FFI sets"
)]
fn terrain_enable_bit_round_trips_through_the_managed_kind() {
    use acacia_terrain::{StreamingConfig, Terrain3D, TerrainData};
    const TERRAIN_3D_KIND: u32 = 76;
    crate::register();
    let mut world = World::new();
    world.register_component::<Terrain3D>("Terrain3D");
    let entity = world.spawn();
    world.add_component(
        entity,
        Terrain3D {
            terrain_data: acacia_loader::Handle::<TerrainData>::new(acacia_core::AssetId::new()),
            grid_size: glam::UVec2::ONE,
            tile_world_size: 4.0,
            world_origin_xz: glam::Vec2::ZERO,
            clipmap_levels: 6,
            clipmap_base_resolution: 64,
            collision_resolution: 0,
            streaming_config: StreamingConfig::default(),
        },
    );
    enter_world(&mut world, |scope| {
        assert_eq!(
            acacia_component_exists(entity.into(), TERRAIN_3D_KIND),
            StatusCode::Ok
        );
        for enabled in [false, true] {
            assert_eq!(
                acacia_component_set_enabled(entity.into(), TERRAIN_3D_KIND, enabled.into()),
                StatusCode::Ok
            );
            let mut output = FfiBool::from(!enabled);
            assert_eq!(
                get_enabled(entity.into(), TERRAIN_3D_KIND, &mut output),
                StatusCode::Ok
            );
            assert_eq!(bool::from(output), enabled);
            scope.with_mut(|world| {
                assert_eq!(world.is_component_enabled::<Terrain3D>(entity), enabled);
            });
        }
    })
    .expect("no world is bound");
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test checks the enable bit the FFI sets"
)]
fn terrain_streaming_source_is_a_listed_enableable_managed_kind() {
    use acacia_terrain::TerrainStreamingSource;
    const STREAMING_SOURCE_KIND: u32 = 77;
    crate::register();
    let mut world = World::new();
    world.register_component::<TerrainStreamingSource>("TerrainStreamingSource");
    let entity = world.spawn();
    world.add_component(entity, TerrainStreamingSource {});
    enter_world(&mut world, |scope| {
        assert_eq!(
            acacia_component_exists(entity.into(), STREAMING_SOURCE_KIND),
            StatusCode::Ok
        );
        let mut first = u32::MAX;
        assert_eq!(
            component_first(entity.into(), COMPONENT_CATEGORY, &mut first),
            StatusCode::Ok
        );
        assert_eq!(
            first, STREAMING_SOURCE_KIND,
            "GetComponents<Component>() must list the source"
        );
        for enabled in [false, true] {
            assert_eq!(
                acacia_component_set_enabled(entity.into(), STREAMING_SOURCE_KIND, enabled.into()),
                StatusCode::Ok
            );
            let mut output = FfiBool::from(!enabled);
            assert_eq!(
                get_enabled(entity.into(), STREAMING_SOURCE_KIND, &mut output),
                StatusCode::Ok
            );
            assert_eq!(bool::from(output), enabled);
            scope.with_mut(|world| {
                assert_eq!(
                    world.is_component_enabled::<TerrainStreamingSource>(entity),
                    enabled
                );
            });
        }
    })
    .expect("no world is bound");
}
