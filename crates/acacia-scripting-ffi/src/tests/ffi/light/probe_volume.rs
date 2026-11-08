use super::*;
use acacia_scripting_core::ffi::world_ptr::enter_world;

#[test]
fn probe_volume_round_trips_settings_discovery_and_deferred_writes() {
    let mut world = acacia_ecs::World::new();
    world.register_component::<ProbeVolume>("ProbeVolume");
    let entity = world.spawn();
    let authored = ProbeVolume {
        mode: ProbeVolumeMode::Baked,
        size: glam::Vec3::new(8.0, 3.0, 6.0),
        spacing: 1.5,
        blend_distance: 0.5,
        priority: 4,
    };
    let mut data = encode(&authored);
    enter_world(&mut world, |scope| {
        assert_eq!(
            unsafe { acacia_probe_volume_set(entity.into(), &data) },
            StatusCode::Ok
        );
        assert_eq!(
            unsafe { acacia_probe_volume_get(entity.into(), &mut data) },
            StatusCode::Ok
        );
        assert_eq!(decode(data), Some(authored.clone()));
        scope.with_mut(|world| {
            assert_eq!(
                crate::ffi::component_probe::managed_component_exists(world, entity, 81),
                Some(true)
            );
        });
        let count = scope.with_mut(|world| {
            crate::ffi::component_probe::managed_component_count(world, entity, 0).unwrap()
        });
        scope.with_mut(|world| {
            assert!(
                (0..count).any(|index| crate::ffi::component_probe::managed_component_at(
                    world, entity, 0, index
                ) == Some(81))
            );
        });
        for invalid in [
            FfiProbeVolume {
                size_y: f32::NAN,
                ..data
            },
            FfiProbeVolume {
                size_x: 0.0,
                ..data
            },
            FfiProbeVolume {
                spacing: 0.0,
                ..data
            },
            FfiProbeVolume {
                mode: FfiProbeVolumeMode(255),
                ..data
            },
            FfiProbeVolume {
                blend_distance: -1.0,
                ..data
            },
        ] {
            assert_eq!(
                unsafe { acacia_probe_volume_set(entity.into(), &invalid) },
                StatusCode::InvalidArgument
            );
        }
        script_commands::enter_deferred();
        script_commands::begin_script_overlay();
        data.priority = 9;
        assert_eq!(
            read_world(|_| unsafe { acacia_probe_volume_set(entity.into(), &data) }).unwrap(),
            StatusCode::Ok
        );
        let mut read = data;
        assert_eq!(
            unsafe { acacia_probe_volume_get(entity.into(), &mut read) },
            StatusCode::Ok
        );
        assert_eq!(read.priority, 9);
        scope.with_mut(|world| {
            assert_eq!(
                world.get_component::<ProbeVolume>(entity).unwrap().priority,
                4
            );
        });
        script_commands::end_script_overlay();
        script_commands::exit_deferred();
        scope.with_mut(|world| {
            assert_eq!(script_commands::flush_core_commands(world), StatusCode::Ok);
        });
        scope.with_mut(|world| {
            assert_eq!(
                world.get_component::<ProbeVolume>(entity).unwrap().priority,
                9
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn probe_volume_asset_values_preserve_dimensions_half_bits_and_buffer_bounds() {
    use acacia_loader::{Handle, UntypedHandle};
    let data = acacia_light3d::ProbeVolumeData::new([2, 2, 2], vec![0x3c00; 160]).unwrap();
    let expected = data.rgba16_float().to_vec();
    let handle = Handle::new(acacia_core::AssetId::new());
    handle.set_loading();
    assert!(handle.set_loaded(data));
    let handle =
        acacia_scripting_core::assets::alloc_asset_handle(UntypedHandle::from_typed(&handle));
    let mut dimensions = [0; 3];
    let count = unsafe {
        acacia_probe_volume_data_values(handle, dimensions.as_mut_ptr(), std::ptr::null_mut(), 0)
    };
    assert_eq!(dimensions, [2, 2, 2]);
    assert_eq!(count as usize, expected.len());
    let mut values = vec![0; count as usize];
    assert_eq!(
        unsafe {
            acacia_probe_volume_data_values(
                handle,
                dimensions.as_mut_ptr(),
                values.as_mut_ptr(),
                count,
            )
        },
        count
    );
    assert_eq!(values, expected);
    let mut too_small = [0xbeef];
    assert_eq!(
        unsafe {
            acacia_probe_volume_data_values(handle, std::ptr::null_mut(), too_small.as_mut_ptr(), 1)
        },
        -1
    );
    assert_eq!(too_small, [0xbeef]);
    assert_eq!(
        crate::ffi::asset::acacia_handle_release(handle),
        StatusCode::Ok
    );
}
