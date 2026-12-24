use super::*;
use acacia_ffi_abi::{Out, out_value};
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::access::read_world;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands;

fn get_volume(entity: FfiEntity) -> FfiProbeVolume {
    let mut volume = FfiProbeVolume {
        mode: FfiProbeVolumeMode::BAKED,
        size_x: 0.0,
        size_y: 0.0,
        size_z: 0.0,
        spacing: 0.0,
        blend_distance: 0.0,
        priority: 0,
    };
    assert_eq!(acacia_probe_volume_get(entity, Out::from(&mut volume)), StatusCode::Ok);
    volume
}

#[test]
fn probe_volume_round_trips_settings_discovery_and_deferred_writes() {
    crate::register();
    let mut world = acacia_ecs::World::new();
    world.register_component::<ProbeVolume>("ProbeVolume");
    let entity = world.spawn();
    world.add_component(entity, ProbeVolume::default());
    let authored = ProbeVolume::default()
        .with_mode(ProbeVolumeMode::Baked)
        .with_size(glam::Vec3::new(8.0, 3.0, 6.0))
        .unwrap()
        .with_spacing(1.5)
        .unwrap()
        .with_blend_distance(0.5)
        .unwrap()
        .with_priority(4);
    let mut data = encode(&authored);
    enter_world(&mut world, |scope| {
        assert_eq!(acacia_probe_volume_set(entity.into(), Some(&data)), StatusCode::Ok);
        data = get_volume(entity.into());
        assert_eq!(decode(&data), Ok(authored.clone()));
        scope.with_mut(|world| {
            assert_eq!(
                acacia_scripting_ffi::ffi::component_probe::managed_component_exists(world, entity, 81),
                Some(true)
            );
        });
        let count = scope.with_mut(|world| {
            acacia_scripting_ffi::ffi::component_probe::managed_component_count(world, entity, 0).unwrap()
        });
        scope.with_mut(|world| {
            assert!((0..count).any(|index| {
                acacia_scripting_ffi::ffi::component_probe::managed_component_at(world, entity, 0, index) == Some(81)
            }));
        });
        for invalid in [
            FfiProbeVolume {
                size_y: f32::NAN,
                ..data
            },
            FfiProbeVolume { size_x: 0.0, ..data },
            FfiProbeVolume { spacing: 0.0, ..data },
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
                acacia_probe_volume_set(entity.into(), Some(&invalid)),
                StatusCode::InvalidArgument
            );
        }
        script_commands::enter_deferred();
        script_commands::begin_script_overlay();
        data.priority = 9;
        assert_eq!(
            read_world(|_| acacia_probe_volume_set(entity.into(), Some(&data))).unwrap(),
            StatusCode::Ok
        );
        let read = get_volume(entity.into());
        assert_eq!(read.priority, 9);
        scope.with_mut(|world| {
            assert_eq!(world.get_component::<ProbeVolume>(entity).unwrap().priority(), 4);
        });
        script_commands::end_script_overlay();
        script_commands::exit_deferred();
        scope.with_mut(|world| {
            assert_eq!(script_commands::flush_core_commands(world), StatusCode::Ok);
        });
        scope.with_mut(|world| {
            assert_eq!(world.get_component::<ProbeVolume>(entity).unwrap().priority(), 9);
        });
    })
    .expect("no world is bound");
}

#[test]
fn probe_volume_set_without_the_component_fails_and_adds_nothing() {
    crate::register();
    let mut world = acacia_ecs::World::new();
    world.register_component::<ProbeVolume>("ProbeVolume");
    let entity = world.spawn();
    let data = encode(&ProbeVolume::default());
    enter_world(&mut world, |scope| {
        assert_eq!(
            acacia_probe_volume_set(entity.into(), Some(&data)),
            StatusCode::ComponentNotFound
        );
        assert_eq!(peek_last_error(), "entity has no ProbeVolume");
        script_commands::enter_deferred();
        script_commands::begin_script_overlay();
        assert_eq!(
            acacia_probe_volume_set(entity.into(), Some(&data)),
            StatusCode::ComponentNotFound
        );
        script_commands::end_script_overlay();
        script_commands::exit_deferred();
        scope.with_mut(|world| {
            assert_eq!(script_commands::flush_core_commands(world), StatusCode::Ok);
            assert!(world.get_component::<ProbeVolume>(entity).is_none());
        });
    })
    .expect("no world is bound");
}

#[test]
fn probe_volume_asset_values_preserve_dimensions_half_bits_and_buffer_bounds() {
    crate::register();
    use acacia_loader::{Handle, UntypedHandle};
    let data = acacia_light3d::ProbeVolumeData::new([2, 2, 2], vec![0x3c00; 160]).unwrap();
    let expected = data.rgba16_float().to_vec();
    let handle = Handle::new(acacia_core::AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    assert!(acacia_loader::engine::handle_set_loaded(&handle, data));
    let handle = acacia_scripting_core::assets::alloc_asset_handle(UntypedHandle::from_typed(&handle));
    // SAFETY: a null value buffer is a size query; nothing is written there.
    let (count, dimensions) =
        out_value(|out| unsafe { acacia_probe_volume_data_values(handle, out, std::ptr::null_mut(), 0) });
    assert_eq!(dimensions, [2, 2, 2]);
    assert_eq!(count as usize, expected.len());
    let mut values = vec![0; count as usize];
    // SAFETY: `values` holds `count` writable u16 slots.
    let (written, _) =
        out_value(|out| unsafe { acacia_probe_volume_data_values(handle, out, values.as_mut_ptr(), count) });
    assert_eq!(written, count);
    assert_eq!(values, expected);
    let mut too_small = [0xbeef];
    // SAFETY: `too_small` holds one writable u16 slot.
    let status = unsafe { acacia_probe_volume_data_values(handle, Out::null(), too_small.as_mut_ptr(), 1) };
    assert_eq!(status, -1);
    assert_eq!(too_small, [0xbeef]);
    assert_eq!(
        acacia_scripting_ffi::ffi::asset::acacia_asset_handle_release(handle),
        StatusCode::Ok
    );
}
