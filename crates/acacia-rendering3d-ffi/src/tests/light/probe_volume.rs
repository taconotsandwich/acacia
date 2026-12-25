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
        count_x: 0,
        count_y: 0,
        count_z: 0,
    };
    assert_eq!(acacia_probe_volume_get(entity, Out::from(&mut volume)), StatusCode::Ok);
    volume
}

#[test]
fn probe_volume_round_trips_settings_counts_discovery_and_deferred_writes() {
    crate::register();
    let mut world = acacia_ecs::World::new();
    world.register_component::<ProbeVolume>("ProbeVolume");
    let entity = world.spawn();
    let mut authored = ProbeVolume::default()
        .with_blend_distance(0.5)
        .unwrap()
        .with_priority(4);
    engine::set_probe_volume_mode(&mut authored, ProbeVolumeMode::Baked);
    engine::set_probe_volume_size(&mut authored, glam::Vec3::new(8.0, 3.0, 6.0)).unwrap();
    engine::set_probe_volume_spacing(&mut authored, 1.5).unwrap();
    let expected_counts = authored.probe_counts();
    world.add_component(entity, authored.clone());
    enter_world(&mut world, |scope| {
        let initial = get_volume(entity.into());
        assert_eq!([initial.count_x, initial.count_y, initial.count_z], expected_counts);
        assert_eq!(
            (initial.size_x, initial.size_y, initial.size_z, initial.spacing),
            (8.0, 3.0, 6.0, 1.5)
        );
        assert_eq!((initial.blend_distance, initial.priority), (0.5, 4));
        assert_eq!(
            acacia_probe_volume_set_blend_distance(entity.into(), 1.25),
            StatusCode::Ok
        );
        assert_eq!(acacia_probe_volume_set_priority(entity.into(), 7), StatusCode::Ok);
        let updated = get_volume(entity.into());
        assert_eq!((updated.blend_distance, updated.priority), (1.25, 7));
        assert_eq!([updated.count_x, updated.count_y, updated.count_z], expected_counts);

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

        for bad in [-1.0, f32::NAN, f32::INFINITY] {
            assert_eq!(
                acacia_probe_volume_set_blend_distance(entity.into(), bad),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                crate::light::acacia_light3d_last_error(),
                Light3DError::BlendDistanceOutOfRange as u8
            );
        }
        assert_eq!(get_volume(entity.into()).blend_distance, 1.25);

        script_commands::enter_deferred();
        script_commands::begin_script_overlay();
        assert_eq!(
            read_world(|_| acacia_probe_volume_set_priority(entity.into(), 9)).unwrap(),
            StatusCode::Ok
        );
        assert_eq!(
            read_world(|_| acacia_probe_volume_set_blend_distance(entity.into(), 2.0)).unwrap(),
            StatusCode::Ok
        );
        let read = get_volume(entity.into());
        assert_eq!((read.priority, read.blend_distance), (9, 2.0));
        scope.with_mut(|world| {
            let live = world.get_component::<ProbeVolume>(entity).unwrap();
            assert_eq!((live.priority(), live.blend_distance()), (7, 1.25));
        });
        script_commands::end_script_overlay();
        script_commands::exit_deferred();
        scope.with_mut(|world| {
            assert_eq!(script_commands::flush_core_commands(world), StatusCode::Ok);
            let live = world.get_component::<ProbeVolume>(entity).unwrap();
            assert_eq!((live.priority(), live.blend_distance()), (9, 2.0));
        });
    })
    .expect("no world is bound");
}

#[test]
fn probe_volume_get_reports_rust_probe_counts_for_three_volumes() {
    crate::register();
    let mut world = acacia_ecs::World::new();
    world.register_component::<ProbeVolume>("ProbeVolume");
    for (size, spacing) in [
        (glam::Vec3::new(10.0, 2.4, 0.1), 1.0),
        (glam::Vec3::new(1000.0, 1.0, 1.0), 1.0),
        (glam::Vec3::new(8.0, 3.0, 6.0), 1.5),
    ] {
        let mut volume = ProbeVolume::default();
        engine::set_probe_volume_size(&mut volume, size).unwrap();
        engine::set_probe_volume_spacing(&mut volume, spacing).unwrap();
        let expected = volume.probe_counts();
        let entity = world.spawn();
        world.add_component(entity, volume);
        enter_world(&mut world, |_| {
            let ffi = get_volume(entity.into());
            assert_eq!([ffi.count_x, ffi.count_y, ffi.count_z], expected);
        })
        .expect("no world is bound");
    }
}

#[test]
fn probe_volume_set_same_value_does_not_mark_component_changed() {
    crate::register();
    let mut world = acacia_ecs::World::new();
    world.register_component::<ProbeVolume>("ProbeVolume");
    let entity = world.spawn();
    let volume = ProbeVolume::default()
        .with_blend_distance(1.5)
        .unwrap()
        .with_priority(3);
    world.add_component(entity, volume);
    let mut reader = acacia_ecs::change_detection::ChangeReader::from_cursor(world.change_cursor());
    enter_world(&mut world, |scope| {
        assert_eq!(
            acacia_probe_volume_set_blend_distance(entity.into(), 1.5),
            StatusCode::Ok
        );
        assert_eq!(acacia_probe_volume_set_priority(entity.into(), 3), StatusCode::Ok);
        scope.with_mut(|world| {
            use acacia_core::Entity;
            use acacia_ecs::query::filter::Changed;
            use acacia_ecs::query::policy::Active;
            let mut changed = 0;
            world.query_each_tracked::<Entity, Active, Changed<ProbeVolume>>(&mut reader, |_| changed += 1);
            assert_eq!(changed, 0, "setting the same value must not mark changed");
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
    enter_world(&mut world, |scope| {
        assert_eq!(
            acacia_probe_volume_set_blend_distance(entity.into(), 2.0),
            StatusCode::ComponentNotFound
        );
        assert_eq!(peek_last_error(), "entity has no ProbeVolume");
        assert_eq!(
            acacia_probe_volume_set_priority(entity.into(), 5),
            StatusCode::ComponentNotFound
        );
        script_commands::enter_deferred();
        script_commands::begin_script_overlay();
        assert_eq!(
            acacia_probe_volume_set_priority(entity.into(), 5),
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
