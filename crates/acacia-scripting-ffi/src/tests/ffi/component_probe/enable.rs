use super::*;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{self, DeferredCommandScope};
use acacia_scripting_core::{FfiBool, FfiEntity, StatusCode};
use std::mem::MaybeUninit;

/// Read the enable bit through the export; `output` keeps its value when the
/// export fails.
fn get_enabled(entity: FfiEntity, kind: u32, output: &mut FfiBool) -> StatusCode {
    let mut slot = MaybeUninit::new(*output);
    let status = acacia_component_get_enabled(entity, kind, Some(&mut slot));
    // SAFETY: `slot` starts initialized and the export only writes a whole FfiBool.
    *output = unsafe { slot.assume_init() };
    status
}

/// Read the first kind in `category`; `output` keeps its value on failure.
#[cfg(any(feature = "acacia-terrain3d", feature = "acacia-tilemap3d"))]
fn component_first(entity: FfiEntity, category: u32, output: &mut u32) -> StatusCode {
    let mut slot = MaybeUninit::new(*output);
    let status = acacia_component_first(entity, category, Some(&mut slot));
    // SAFETY: `slot` starts initialized and the export only writes a whole u32.
    *output = unsafe { slot.assume_init() };
    status
}

#[test]
fn transform_enablement_is_rejected_immediately_and_when_deferred() {
    let mut world = World::new();
    let id = world.register_component::<LocalTransform3D>("LocalTransform3D");
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());
    enter_world(&mut world, |scope| {
        let ffi = FfiEntity::from(entity);
        for deferred in [false, true] {
            let commands = deferred.then(|| {
                scope.with_mut(|world| DeferredCommandScope::enter_without_write_access(world))
            });
            script_commands::begin_script_overlay();
            for enabled in [FfiBool::FALSE, FfiBool::TRUE] {
                let mut output = FfiBool::TRUE;
                assert_eq!(
                    get_enabled(ffi, TRANSFORM_3D_KIND, &mut output),
                    StatusCode::InvalidArgument
                );
                assert!(bool::from(output));
                assert_eq!(
                    acacia_component_set_enabled(ffi, TRANSFORM_3D_KIND, enabled),
                    StatusCode::InvalidArgument
                );
                assert_eq!(
                    script_commands::overlay_get_component_enabled(entity, id),
                    None
                );
            }
            if let Some(commands) = commands {
                commands.commit();
            }
            scope.with_mut(script_commands::flush_core_commands);
            script_commands::end_script_overlay();
            scope.with_mut(|world| {
                assert!(world.get_component::<LocalTransform3D>(entity).is_some());
                assert!(world.is_active_in_hierarchy(entity));
            });
        }
        assert_eq!(
            acacia_component_set_enabled(ffi, 999, FfiBool::TRUE),
            StatusCode::InvalidArgument
        );
        let bare = scope.with_mut(|world| world.spawn());
        assert_eq!(
            acacia_component_set_enabled(bare.into(), TRANSFORM_3D_KIND, FfiBool::TRUE),
            StatusCode::ComponentNotFound
        );
        scope.with_mut(|world| world.despawn(entity));
        assert_eq!(
            acacia_component_set_enabled(ffi, TRANSFORM_3D_KIND, FfiBool::TRUE),
            StatusCode::EntityDead
        );
    })
    .expect("no world is bound");
}

#[cfg(feature = "acacia-rendering3d")]
#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test checks the enable bit the FFI sets"
)]
fn deferred_camera_enablement_preserves_data_and_node_activity() {
    use acacia_render3d::Camera3D;
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    let entity = world.spawn();
    world.add_component(entity, Camera3D::default());
    world.set_active(entity, false);
    enter_world(&mut world, |scope| {
        let commands =
            scope.with_mut(|world| DeferredCommandScope::enter_without_write_access(world));
        script_commands::begin_script_overlay();
        for enabled in [false, true, false] {
            assert_eq!(
                acacia_component_set_enabled(entity.into(), 12, enabled.into()),
                StatusCode::Ok
            );
            let mut output = FfiBool::FALSE;
            assert_eq!(get_enabled(entity.into(), 12, &mut output), StatusCode::Ok);
            assert_eq!(bool::from(output), enabled);
            scope.with_mut(|world| assert!(world.is_component_enabled::<Camera3D>(entity)));
        }
        commands.commit();
        scope.with_mut(script_commands::flush_core_commands);
        script_commands::end_script_overlay();
        scope.with_mut(|world| assert!(!world.is_component_enabled::<Camera3D>(entity)));
        scope.with_mut(|world| assert!(world.get_component::<Camera3D>(entity).is_some()));
        scope.with_mut(|world| assert!(!world.is_active_in_hierarchy(entity)));
    })
    .expect("no world is bound");
}

#[cfg(feature = "acacia-rendering3d")]
#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test checks the enable bit the FFI sets"
)]
fn line_and_trail_enable_use_the_common_component_api() {
    let mut world = World::new();
    world.register_component::<acacia_line::LineRendererData>("LineRendererData");
    world.register_component::<acacia_line::TrailRendererData>("TrailRendererData");
    let entity = world.spawn();
    world.add_component(entity, acacia_line::LineRendererData::default());
    world.add_component(entity, acacia_line::TrailRendererData::default());
    enter_world(&mut world, |scope| {
        for kind in [16, 17] {
            let mut enabled = FfiBool::FALSE;
            assert_eq!(
                get_enabled(entity.into(), kind, &mut enabled),
                StatusCode::Ok
            );
            assert!(bool::from(enabled));
            assert_eq!(
                acacia_component_set_enabled(entity.into(), kind, FfiBool::FALSE),
                StatusCode::Ok
            );
            assert_eq!(
                get_enabled(entity.into(), kind, &mut enabled),
                StatusCode::Ok
            );
            assert!(!bool::from(enabled));
            assert_eq!(acacia_component_exists(entity.into(), kind), StatusCode::Ok);
        }
        scope.with_mut(|world| {
            assert!(!world.is_component_enabled::<acacia_line::LineRendererData>(entity))
        });
        scope.with_mut(|world| {
            assert!(!world.is_component_enabled::<acacia_line::TrailRendererData>(entity))
        });
    })
    .expect("no world is bound");
}

#[expect(
    clippy::disallowed_methods,
    reason = "the test checks the enable bit the FFI sets"
)]
fn zone_enablement_uses_the_common_component_api<Z>(name: &'static str, kind: u32)
where
    Z: acacia_ecs::EnableableComponent + Default,
{
    let mut world = World::new();
    world.register_component::<Z>(name);
    let entity = world.spawn();
    world.add_component(entity, Z::default());
    enter_world(&mut world, |scope| {
        let mut enabled = FfiBool::FALSE;
        assert_eq!(
            get_enabled(entity.into(), kind, &mut enabled),
            StatusCode::Ok
        );
        assert!(bool::from(enabled));
        assert_eq!(
            acacia_component_set_enabled(entity.into(), kind, FfiBool::FALSE),
            StatusCode::Ok
        );
        assert_eq!(
            get_enabled(entity.into(), kind, &mut enabled),
            StatusCode::Ok
        );
        assert!(!bool::from(enabled));
        scope.with_mut(|world| assert!(!world.is_component_enabled::<Z>(entity)));
        scope.with_mut(|world| assert!(world.get_component::<Z>(entity).is_some()));
    })
    .expect("no world is bound");
}

#[test]
fn zone3d_enablement_uses_the_common_component_api() {
    zone_enablement_uses_the_common_component_api::<acacia_zone::Zone3D>("Zone3D", ZONE_3D_KIND);
}

#[cfg(feature = "dimension-2d")]
#[test]
fn zone2d_enablement_uses_the_common_component_api() {
    zone_enablement_uses_the_common_component_api::<acacia_zone::Zone2D>("Zone2D", ZONE_2D_KIND);
}

#[cfg(feature = "acacia-terrain3d")]
#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test checks the enable bit the FFI sets"
)]
fn terrain_enable_bit_round_trips_through_the_managed_kind() {
    use acacia_terrain::{StreamingConfig, Terrain3D, TerrainData};
    const TERRAIN_3D_KIND: u32 = 76;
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

#[cfg(feature = "acacia-terrain3d")]
#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test checks the enable bit the FFI sets"
)]
fn terrain_streaming_source_is_a_listed_enableable_managed_kind() {
    use acacia_terrain::TerrainStreamingSource;
    const STREAMING_SOURCE_KIND: u32 = 77;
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

#[cfg(feature = "acacia-tilemap3d")]
#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test checks the enable bit the FFI sets"
)]
fn tilemap3d_is_a_listed_enableable_managed_kind() {
    use acacia_tilemap::tilemap3d::Tilemap3D;
    const TILEMAP_3D_KIND: u32 = 82;
    let mut world = World::new();
    world.register_component::<Tilemap3D>("Tilemap3D");
    let entity = world.spawn();
    world.add_component(entity, Tilemap3D::new());
    enter_world(&mut world, |scope| {
        assert_eq!(
            acacia_component_exists(entity.into(), TILEMAP_3D_KIND),
            StatusCode::Ok
        );
        let mut first = u32::MAX;
        assert_eq!(
            component_first(entity.into(), COMPONENT_CATEGORY, &mut first),
            StatusCode::Ok
        );
        assert_eq!(
            first, TILEMAP_3D_KIND,
            "GetComponents<Component>() must list the tilemap"
        );
        for enabled in [false, true] {
            assert_eq!(
                acacia_component_set_enabled(entity.into(), TILEMAP_3D_KIND, enabled.into()),
                StatusCode::Ok
            );
            let mut output = FfiBool::from(!enabled);
            assert_eq!(
                get_enabled(entity.into(), TILEMAP_3D_KIND, &mut output),
                StatusCode::Ok
            );
            assert_eq!(bool::from(output), enabled);
            scope.with_mut(|world| {
                assert_eq!(world.is_component_enabled::<Tilemap3D>(entity), enabled);
            });
        }
    })
    .expect("no world is bound");
}

#[test]
fn null_outputs_name_the_argument() {
    use acacia_scripting_core::error_buffer::peek_last_error;
    let entity = FfiEntity::from(World::new().spawn());
    assert_eq!(
        acacia_component_get_enabled(entity, 12, None),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "out_enabled: null pointer");
    assert_eq!(
        acacia_component_first(entity, COMPONENT_CATEGORY, None),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "out_kind: null pointer");
    assert_eq!(
        acacia_component_count(entity, COMPONENT_CATEGORY, None),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "out_count: null pointer");
    assert_eq!(
        acacia_component_at(entity, COMPONENT_CATEGORY, 0, None),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "out_kind: null pointer");
}
