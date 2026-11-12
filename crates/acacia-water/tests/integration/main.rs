//! Behavioral FFI tests for validation, deferred writes and query buffers.

use std::mem::MaybeUninit;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands,
};
use acacia_scripting_core::{FfiEntity, FfiVec2, FfiVec3, StatusCode};
use acacia_water::ffi::{
    FfiWaterSample, FfiWaterSurface, acacia_water_sample, acacia_water_surface_get,
    acacia_water_surface_set,
};
use acacia_water::{WaterKind, WaterSurface, WaterSurfaces};
use glam::Vec3;

mod buoyancy;

fn world_with_surface() -> (World, Entity) {
    let mut world = World::new();
    world.register_component::<WaterSurface>("WaterSurface");
    let entity = world.spawn();
    world.add_component(entity, WaterSurface::default());
    (world, entity)
}

fn get(entity: Entity) -> Result<FfiWaterSurface, StatusCode> {
    let mut data = FfiWaterSurface {
        wind_speed: -1.0,
        ..FfiWaterSurface::from(&WaterSurface::default())
    };
    match acacia_water_surface_get(FfiEntity::from(entity), Out::from(&mut data)) {
        StatusCode::Ok => Ok(data),
        status => Err(status),
    }
}

fn set(entity: Entity, data: FfiWaterSurface) -> StatusCode {
    acacia_water_surface_set(FfiEntity::from(entity), Some(&data))
}

fn small_lake() -> FfiWaterSurface {
    FfiWaterSurface {
        kind: WaterKind::Lake.index(),
        seed: 11,
        footprint: FfiVec2 { x: 30.0, y: 12.0 },
        ..FfiWaterSurface::from(&WaterSurface::default())
    }
}

fn ffi_vec3(v: Vec3) -> FfiVec3 {
    FfiVec3 {
        x: v.x,
        y: v.y,
        z: v.z,
    }
}

#[test]
fn surface_ffi_rejects_invalid_values_before_world_access() {
    let entity = FfiEntity(1);
    let calm = FfiWaterSurface::from(&WaterSurface::default());
    for invalid in [
        FfiWaterSurface { fetch: 0.0, ..calm },
        FfiWaterSurface { kind: 2, ..calm },
        FfiWaterSurface {
            footprint: FfiVec2 { x: -1.0, y: 5.0 },
            ..calm
        },
    ] {
        assert_eq!(
            acacia_water_surface_set(entity, Some(&invalid)),
            StatusCode::InvalidArgument
        );
    }
    assert_eq!(
        acacia_water_surface_set(entity, None),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "data: null pointer");
    assert_eq!(
        acacia_water_surface_get(entity, Out::null()),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "out_data: null pointer");
}

#[test]
fn surface_round_trips_through_the_ffi() {
    let (mut world, entity) = world_with_surface();
    enter_world(&mut world, |_| {
        assert_eq!(
            get(entity),
            Ok(FfiWaterSurface::from(&WaterSurface::default()))
        );
        assert_eq!(set(entity, small_lake()), StatusCode::Ok);
        assert_eq!(get(entity), Ok(small_lake()));
    })
    .expect("no world is bound");
    assert_eq!(
        world
            .get_component::<WaterSurface>(entity)
            .map(|surface| surface.clone()),
        Some(WaterSurface::try_from(small_lake()).unwrap())
    );
}

#[test]
fn a_rejected_surface_leaves_the_component_unchanged() {
    let (mut world, entity) = world_with_surface();
    enter_world(&mut world, |_| {
        let negative_absorption = FfiWaterSurface {
            absorption: FfiVec3 {
                x: -1.0,
                y: 0.0,
                z: 0.0,
            },
            ..small_lake()
        };
        assert_eq!(
            set(entity, negative_absorption),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
    assert_eq!(
        world
            .get_component::<WaterSurface>(entity)
            .map(|surface| surface.clone()),
        Some(WaterSurface::default())
    );
}

#[test]
fn an_entity_without_a_surface_is_reported() {
    let mut world = World::new();
    world.register_component::<WaterSurface>("WaterSurface");
    let entity = world.spawn();
    let dead = world.spawn();
    world.despawn(dead);
    enter_world(&mut world, |_| {
        assert_eq!(get(entity), Err(StatusCode::ComponentNotFound));
        assert_eq!(set(entity, small_lake()), StatusCode::ComponentNotFound);
        assert_eq!(get(dead), Err(StatusCode::EntityDead));
        assert_eq!(set(dead, small_lake()), StatusCode::EntityDead);
    })
    .expect("no world is bound");
    assert!(world.get_component::<WaterSurface>(entity).is_none());
}

#[test]
fn a_deferred_surface_write_reads_through_and_flushes() {
    let (mut world, entity) = world_with_surface();
    enter_world(&mut world, |scope| {
        enter_deferred();
        begin_script_overlay();

        assert_eq!(set(entity, small_lake()), StatusCode::Ok);
        assert_eq!(get(entity), Ok(small_lake()));
        scope.with_mut(|world| {
            assert_eq!(
                world
                    .get_component::<WaterSurface>(entity)
                    .map(|surface| surface.clone()),
                Some(WaterSurface::default())
            );
        });

        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);

        scope.with_mut(|world| {
            assert_eq!(
                world
                    .get_component::<WaterSurface>(entity)
                    .map(|surface| surface.clone()),
                Some(WaterSurface::try_from(small_lake()).unwrap())
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn sampling_reports_the_water_over_each_position_and_where_there_is_none() {
    let lake = WaterSurface::try_from(small_lake()).unwrap();
    let origin = Vec3::new(10.0, 4.0, 0.0);
    let mut surfaces = WaterSurfaces::default();
    surfaces.place([(Entity::new(1, 0), &lake, origin)], 0.5);
    let positions = [
        Vec3::new(12.0, 4.0, 1.0),
        Vec3::new(40.0, 4.0, 0.0),
        Vec3::new(4.0, 0.0, -5.0),
    ];
    let expected = positions.map(|position| surfaces.sample(position));

    let mut world = World::new();
    world.insert_resource(surfaces);
    let (found, samples, status, untouched) = enter_world(&mut world, |_| {
        let ffi_positions = positions.map(ffi_vec3);
        let untouched = FfiWaterSample {
            height: -1.0,
            normal: ffi_vec3(Vec3::ZERO),
            error_bound: -1.0,
        };
        let mut samples = [untouched; 3];
        let mut found = [0xffu8; 3];
        // SAFETY: each buffer holds `positions.len()` elements and none
        // overlaps another.
        let status = unsafe {
            acacia_water_sample(
                ffi_positions.as_ptr(),
                samples.as_mut_ptr(),
                found.as_mut_ptr(),
                positions.len(),
            )
        };
        (found, samples, status, untouched)
    })
    .expect("no world is bound");

    assert_eq!(status, StatusCode::Ok);
    assert_eq!(found, [1, 0, 1]);
    for index in [0, 2] {
        assert_eq!(
            Some(samples[index]),
            expected[index].map(FfiWaterSample::from)
        );
    }
    assert_eq!(samples[1], untouched);
}

#[test]
fn sampling_a_world_without_water_finds_none() {
    let mut world = World::new();
    let (found, status) = enter_world(&mut world, |_| {
        let positions = [ffi_vec3(Vec3::ZERO)];
        let mut samples = [FfiWaterSample {
            height: 0.0,
            normal: ffi_vec3(Vec3::Y),
            error_bound: 0.0,
        }];
        let mut found = [0xffu8];
        // SAFETY: each buffer holds one element and none overlaps another.
        let status = unsafe {
            acacia_water_sample(
                positions.as_ptr(),
                samples.as_mut_ptr(),
                found.as_mut_ptr(),
                1,
            )
        };
        (found, status)
    })
    .expect("no world is bound");

    assert_eq!(status, StatusCode::Ok);
    assert_eq!(found, [0]);
}

#[test]
fn sampling_rejects_missing_buffers_and_accepts_an_empty_batch() {
    let positions = [ffi_vec3(Vec3::ZERO)];
    let mut samples = [MaybeUninit::<FfiWaterSample>::uninit()];
    let mut found = [0u8];
    // SAFETY: `found` holds one byte; the null buffers are never read or
    // written.
    let status = unsafe {
        acacia_water_sample(
            std::ptr::null(),
            std::ptr::null_mut(),
            found.as_mut_ptr(),
            1,
        )
    };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "positions: null pointer with length 1");
    // SAFETY: `positions` and `samples` hold one element each; the null
    // buffer is never written.
    let status = unsafe {
        acacia_water_sample(
            positions.as_ptr(),
            samples.as_mut_ptr().cast::<FfiWaterSample>(),
            std::ptr::null_mut(),
            1,
        )
    };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "out_found: null pointer with length 1");
    // SAFETY: an empty batch reads and writes no buffer.
    let status = unsafe {
        acacia_water_sample(
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            0,
        )
    };
    assert_eq!(status, StatusCode::Ok);
}

#[test]
fn sampling_initializes_caller_output_storage() {
    let surface = WaterSurface {
        wind_speed: 0.0,
        ..WaterSurface::default()
    };
    let mut water = WaterSurfaces::default();
    water.place([(Entity::new(1, 0), &surface, Vec3::Y * 4.0)], 0.0);
    let expected =
        FfiWaterSample::from(water.sample(Vec3::ZERO).expect("water covers the position"));
    let mut world = World::new();
    world.insert_resource(water);
    let (found, sample, status) = enter_world(&mut world, |_| {
        let position = ffi_vec3(Vec3::ZERO);
        let mut sample = MaybeUninit::<FfiWaterSample>::uninit();
        let mut found = MaybeUninit::<u8>::uninit();
        // SAFETY: each buffer holds one element and none overlaps another.
        let status =
            unsafe { acacia_water_sample(&position, sample.as_mut_ptr(), found.as_mut_ptr(), 1) };
        (found, sample, status)
    })
    .expect("no world is bound");
    assert_eq!(status, StatusCode::Ok);
    // SAFETY: a successful sample writes every found byte, and the sample of
    // each position water covers.
    let (found, sample) = unsafe { (found.assume_init(), sample.assume_init()) };
    assert_eq!(found, 1);
    assert_eq!(sample, expected);
}
