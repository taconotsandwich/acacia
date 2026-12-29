use super::*;
use acacia_ffi_abi::{Out, out_value};
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::access::read_world;
use acacia_scripting_core::ffi::world_ptr::enter_world;

fn get_probe(entity: FfiEntity) -> FfiReflectionProbe {
    let mut probe = FfiReflectionProbe {
        mode: FfiReflectionProbeMode::BAKED,
        update: FfiReflectionProbeUpdate::ON_LOAD,
        time_sliced: 0,
        influence: FfiReflectionProbeInfluence::BOX,
        center_x: 0.0,
        center_y: 0.0,
        center_z: 0.0,
        size_x: 0.0,
        size_y: 0.0,
        size_z: 0.0,
        radius: 0.0,
        blend_distance: 0.0,
        box_projection: 0,
        importance: 0,
        culling_mask: 0,
    };
    assert_eq!(
        acacia_reflection_probe_get(entity, Out::from(&mut probe)),
        StatusCode::Ok
    );
    probe
}

#[test]
fn reflection_probe_round_trips_settings_discovery_and_deferred_writes() {
    crate::register();
    let mut world = acacia_ecs::World::new();
    world.register_component::<ReflectionProbe>("ReflectionProbe");
    let entity = world.spawn();
    world.add_component(entity, ReflectionProbe::default());
    let authored = ReflectionProbe::default()
        .with_mode(ReflectionProbeMode::Realtime)
        .with_update(ReflectionProbeUpdate::OnDemand)
        .with_time_sliced(false)
        .with_influence(ReflectionProbeInfluence::Sphere)
        .with_center(glam::Vec3::new(1.0, 2.0, 3.0))
        .unwrap()
        .with_size(glam::Vec3::new(8.0, 6.0, 4.0))
        .unwrap()
        .with_radius(4.0)
        .unwrap()
        .with_blend_distance(0.5)
        .unwrap()
        .with_box_projection(false)
        .with_importance(5)
        .with_culling_mask(RenderLayerMask::new(0x1234));
    let mut data = encode(&authored);
    enter_world(&mut world, |scope| {
        assert_eq!(acacia_reflection_probe_set(entity.into(), Some(&data)), StatusCode::Ok);
        data = get_probe(entity.into());
        assert_eq!(decode(&data), Ok(authored.clone()));
        scope.with_mut(|world| {
            assert_eq!(
                acacia_scripting_ffi::ffi::component_probe::managed_component_exists(world, entity, 70),
                Some(true)
            );
        });
        let count = scope.with_mut(|world| {
            acacia_scripting_ffi::ffi::component_probe::managed_component_count(world, entity, 0).unwrap()
        });
        scope.with_mut(|world| {
            assert!((0..count).any(|index| {
                acacia_scripting_ffi::ffi::component_probe::managed_component_at(world, entity, 0, index) == Some(70)
            }));
        });
        for invalid in [
            FfiReflectionProbe {
                radius: f32::NAN,
                ..data
            },
            FfiReflectionProbe { size_x: 0.0, ..data },
            FfiReflectionProbe {
                mode: FfiReflectionProbeMode(255),
                ..data
            },
            FfiReflectionProbe {
                blend_distance: -1.0,
                ..data
            },
        ] {
            assert_eq!(
                acacia_reflection_probe_set(entity.into(), Some(&invalid)),
                StatusCode::InvalidArgument
            );
        }
        script_commands::enter_deferred();
        script_commands::begin_script_overlay();
        data.importance = 9;
        assert_eq!(
            read_world(|_| acacia_reflection_probe_set(entity.into(), Some(&data))).unwrap(),
            StatusCode::Ok
        );
        let read = get_probe(entity.into());
        assert_eq!(read.importance, 9);
        scope.with_mut(|world| {
            assert_eq!(world.get_component::<ReflectionProbe>(entity).unwrap().importance(), 5);
        });
        script_commands::end_script_overlay();
        script_commands::exit_deferred();
        scope.with_mut(|world| {
            assert_eq!(script_commands::flush_core_commands(world), StatusCode::Ok);
        });
        scope.with_mut(|world| {
            assert_eq!(world.get_component::<ReflectionProbe>(entity).unwrap().importance(), 9);
        });
    })
    .expect("no world is bound");
}

#[test]
fn reflection_probe_set_without_the_component_fails_and_adds_nothing() {
    crate::register();
    let mut world = acacia_ecs::World::new();
    world.register_component::<ReflectionProbe>("ReflectionProbe");
    let entity = world.spawn();
    let data = encode(&ReflectionProbe::default());
    enter_world(&mut world, |scope| {
        assert_eq!(
            acacia_reflection_probe_set(entity.into(), Some(&data)),
            StatusCode::ComponentNotFound
        );
        assert_eq!(peek_last_error(), "entity has no ReflectionProbe");
        script_commands::enter_deferred();
        script_commands::begin_script_overlay();
        assert_eq!(
            acacia_reflection_probe_set(entity.into(), Some(&data)),
            StatusCode::ComponentNotFound
        );
        script_commands::end_script_overlay();
        script_commands::exit_deferred();
        scope.with_mut(|world| {
            assert_eq!(script_commands::flush_core_commands(world), StatusCode::Ok);
            assert!(world.get_component::<ReflectionProbe>(entity).is_none());
        });
    })
    .expect("no world is bound");
}

#[test]
fn reflection_asset_values_preserve_dimensions_half_bits_and_buffer_bounds() {
    crate::register();
    use acacia_loader::{Handle, UntypedHandle};
    let data = acacia_light3d::ReflectionProbeData::new(1, 1, vec![0x3c00; 24]).unwrap();
    let expected = data.rgba16_float().to_vec();
    let handle = Handle::new(acacia_core::AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    assert!(acacia_loader::engine::handle_set_loaded(&handle, data));
    let handle = acacia_scripting_core::assets::alloc_asset_handle(UntypedHandle::from_typed(&handle));
    // SAFETY: a null value buffer is a size query; nothing is written there.
    let (count, dimensions) =
        out_value(|out| unsafe { acacia_reflection_probe_data_values(handle, out, std::ptr::null_mut(), 0) });
    assert_eq!(dimensions, [1, 1]);
    assert_eq!(count as usize, expected.len());
    let mut values = vec![0; count as usize];
    // SAFETY: `values` holds `count` writable u16 slots.
    let (written, _) =
        out_value(|out| unsafe { acacia_reflection_probe_data_values(handle, out, values.as_mut_ptr(), count) });
    assert_eq!(written, count);
    assert_eq!(values, expected);
    let mut too_small = [0xbeef];
    // SAFETY: `too_small` holds one writable u16 slot.
    let status = unsafe { acacia_reflection_probe_data_values(handle, Out::null(), too_small.as_mut_ptr(), 1) };
    assert_eq!(status, -1);
    assert_eq!(too_small, [0xbeef]);
    assert_eq!(
        acacia_scripting_ffi::ffi::asset::acacia_asset_handle_release(handle),
        StatusCode::Ok
    );
}

#[test]
fn reflection_capture_requests_follow_immediate_and_deferred_probe_lifecycle() {
    crate::register();
    let mut world = acacia_ecs::World::new();
    world.register_component::<ReflectionProbe>("ReflectionProbe");
    let entity = world.spawn();
    enter_world(&mut world, |scope| {
        assert_eq!(
            acacia_reflection_probe_request_capture(entity.into()),
            StatusCode::ComponentNotFound
        );
        assert_eq!(
            crate::light::acacia_light3d_last_error(),
            acacia_light3d::Light3DError::MissingReflectionProbe as u8
        );
        scope.with_mut(|world| world.add_component(entity, ReflectionProbe::default()));
        assert_eq!(
            acacia_reflection_probe_request_capture(entity.into()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            crate::light::acacia_light3d_last_error(),
            acacia_light3d::Light3DError::NotRealtimeProbe as u8
        );
        let mut data = encode(&ReflectionProbe::default().with_mode(ReflectionProbeMode::Realtime));
        script_commands::enter_deferred();
        script_commands::begin_script_overlay();
        assert_eq!(acacia_reflection_probe_set(entity.into(), Some(&data)), StatusCode::Ok);
        assert_eq!(acacia_reflection_probe_request_capture(entity.into()), StatusCode::Ok);
        scope.with_mut(|world| {
            assert!(
                world
                    .get_resource::<acacia_light3d::ReflectionProbeRequests>()
                    .is_none()
            );
        });
        script_commands::end_script_overlay();
        script_commands::exit_deferred();
        scope.with_mut(|world| {
            assert_eq!(script_commands::flush_core_commands(world), StatusCode::Ok);
        });
        let requests = scope.with_mut(|world| {
            world
                .remove_resource::<acacia_light3d::ReflectionProbeRequests>()
                .unwrap()
        });
        assert!(requests.contains(entity));
        assert_eq!(acacia_reflection_probe_request_capture(entity.into()), StatusCode::Ok);
        scope.with_mut(|world| {
            assert!(
                world
                    .remove_resource::<acacia_light3d::ReflectionProbeRequests>()
                    .unwrap()
                    .contains(entity)
            );
        });
        data.mode = FfiReflectionProbeMode::BAKED;
        assert_eq!(acacia_reflection_probe_set(entity.into(), Some(&data)), StatusCode::Ok);
        assert_eq!(
            acacia_reflection_probe_request_capture(entity.into()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            crate::light::acacia_light3d_last_error(),
            acacia_light3d::Light3DError::NotRealtimeProbe as u8
        );
        scope.with_mut(|world| world.despawn(entity));
        assert_eq!(
            acacia_reflection_probe_request_capture(entity.into()),
            StatusCode::EntityDead
        );
        assert_eq!(crate::light::acacia_light3d_last_error(), 255);
    })
    .expect("no world is bound");
}
