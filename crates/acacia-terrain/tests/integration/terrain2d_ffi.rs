use std::mem::MaybeUninit;

use acacia_app::App;
use acacia_core::{Asset, AssetId, Entity};
use acacia_ecs::World;
use acacia_loader::Handle;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::{enter_world, with_world};
use acacia_scripting_core::script_commands::{
    DeferredCommandScope, begin_script_overlay, end_script_overlay, flush_core_commands,
};
use acacia_scripting_core::{FfiColor, FfiEntity, StatusCode};
use acacia_terrain::terrain2d::ffi::{
    FfiShapePoint, acacia_shape_outline_compute, acacia_shape_outline_is_clockwise,
    acacia_terrain2d_get_color, acacia_terrain2d_get_outline, acacia_terrain2d_get_point_count,
    acacia_terrain2d_get_points, acacia_terrain2d_set_color, acacia_terrain2d_set_point,
    acacia_terrain2d_set_points,
};
use acacia_terrain::terrain2d::{
    ShapeFill, ShapeMeshCache, ShapePoint, ShapeProfile, Terrain2D, TerrainPlugin2D,
    rebuild_terrain2d_mesh_system,
};
use glam::Vec2;

fn ready<T: Asset>(value: T) -> Handle<T> {
    let handle = Handle::new(AssetId::new());
    assert!(handle.set_loading());
    assert!(handle.set_loaded(value));
    handle
}

fn square(size: f32) -> Vec<ShapePoint> {
    [
        Vec2::ZERO,
        Vec2::new(size, 0.0),
        Vec2::splat(size),
        Vec2::new(0.0, size),
    ]
    .into_iter()
    .map(ShapePoint::linear)
    .collect()
}

fn setup() -> (App, Entity) {
    let mut app = App::new();
    app.add_plugin(TerrainPlugin2D);
    let mut terrain = Terrain2D::default();
    terrain.profile = ready(ShapeProfile {
        fill: ShapeFill {
            texture: Some(AssetId::new()),
            ..ShapeFill::default()
        },
        ..ShapeProfile::default()
    });
    terrain.set_points(&square(4.0)).unwrap();
    let entity = app.world.spawn();
    app.world.add_component(entity, terrain);
    rebuild_terrain2d_mesh_system(&mut app.world);
    (app, entity)
}

fn native_points(points: &[ShapePoint]) -> Vec<FfiShapePoint> {
    points.iter().copied().map(FfiShapePoint::from).collect()
}

fn read_points(entity: FfiEntity) -> Vec<ShapePoint> {
    let count = acacia_terrain2d_get_point_count(entity);
    assert!(count >= 0, "point count query failed");
    let mut native = vec![FfiShapePoint::default(); count as usize];
    assert_eq!(
        // SAFETY: `native` holds `count` writable points.
        unsafe { acacia_terrain2d_get_points(entity, native.as_mut_ptr(), count) },
        count
    );
    native
        .into_iter()
        .map(|point| ShapePoint::try_from(point).expect("valid returned shape point"))
        .collect()
}

struct CallbackOverlay;

impl Drop for CallbackOverlay {
    fn drop(&mut self) {
        end_script_overlay();
    }
}

fn callback(world: &World, run: impl FnOnce()) {
    let scope = DeferredCommandScope::enter_without_write_access(world);
    begin_script_overlay();
    let _overlay = CallbackOverlay;
    run();
    scope.commit();
}

#[test]
fn ffi_set_points_marks_the_mesh_dirty() {
    let (mut app, entity) = setup();
    let original_revision = app
        .world
        .get_component::<ShapeMeshCache>(entity)
        .unwrap()
        .revision;
    let points = square(6.0);
    let native = native_points(&points);
    {
        enter_world(&mut app.world, |_| {
            assert_eq!(
                // SAFETY: `native` holds the points the call names.
                unsafe {
                    acacia_terrain2d_set_points(
                        FfiEntity::from(entity),
                        native.as_ptr(),
                        native.len() as i32,
                    )
                },
                StatusCode::Ok
            );
        })
        .expect("no world is bound");
    }
    assert_eq!(
        app.world
            .get_component::<Terrain2D>(entity)
            .unwrap()
            .points(),
        points
    );
    assert_eq!(
        app.world
            .get_component::<ShapeMeshCache>(entity)
            .unwrap()
            .revision,
        original_revision
    );
    rebuild_terrain2d_mesh_system(&mut app.world);
    {
        let cache = app.world.get_component::<ShapeMeshCache>(entity).unwrap();
        assert_eq!(cache.revision, original_revision + 1);
        assert_eq!(cache.mesh.bounds.max, Vec2::splat(6.0));
    }
    rebuild_terrain2d_mesh_system(&mut app.world);
    assert_eq!(
        app.world
            .get_component::<ShapeMeshCache>(entity)
            .unwrap()
            .revision,
        original_revision + 1
    );
}

#[test]
fn deferred_point_writes_are_visible_inside_the_same_callback() {
    let (mut app, entity) = setup();
    let mut points = square(6.0);
    let native = native_points(&points);
    points[2].position = Vec2::new(8.0, 6.0);
    let edited = FfiShapePoint::from(points[2]);
    let ffi_entity = FfiEntity::from(entity);
    enter_world(&mut app.world, |scope| {
        with_world(|world| {
            callback(world, || {
                assert_eq!(
                    // SAFETY: `native` holds the points the call names.
                    unsafe {
                        acacia_terrain2d_set_points(
                            ffi_entity,
                            native.as_ptr(),
                            native.len() as i32,
                        )
                    },
                    StatusCode::Ok
                );
                assert_eq!(
                    acacia_terrain2d_set_point(ffi_entity, 2, Some(&edited)),
                    StatusCode::Ok
                );
                assert_eq!(read_points(ffi_entity), points);
                assert_eq!(
                    world.get_component::<Terrain2D>(entity).unwrap().points(),
                    square(4.0)
                );
            });
        })
        .expect("read terrain test world");
        scope.with_mut(|world| {
            assert_eq!(
                world.get_component::<Terrain2D>(entity).unwrap().points(),
                square(4.0)
            );
        });
        scope.with_mut(|world| assert_eq!(flush_core_commands(world), StatusCode::Ok));
        scope.with_mut(|world| {
            assert_eq!(
                world.get_component::<Terrain2D>(entity).unwrap().points(),
                points
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn consecutive_callbacks_preserve_point_and_color_writes_when_flushed() {
    let (mut app, entity) = setup();
    let points = square(7.0);
    let native = native_points(&points);
    let color = FfiColor {
        r: 0.25,
        g: 0.5,
        b: 0.75,
        a: 0.625,
    };
    let expected_color = [color.r, color.g, color.b, color.a];
    let ffi_entity = FfiEntity::from(entity);
    enter_world(&mut app.world, |scope| {
        with_world(|world| {
            callback(world, || {
                assert_eq!(
                    // SAFETY: `native` holds the points the call names.
                    unsafe {
                        acacia_terrain2d_set_points(
                            ffi_entity,
                            native.as_ptr(),
                            native.len() as i32,
                        )
                    },
                    StatusCode::Ok
                );
                assert_eq!(read_points(ffi_entity), points);
            });
            callback(world, || {
                assert_eq!(read_points(ffi_entity), square(4.0));
                assert_eq!(
                    acacia_terrain2d_set_color(ffi_entity, Some(&color)),
                    StatusCode::Ok
                );
                let mut observed = MaybeUninit::uninit();
                assert_eq!(
                    acacia_terrain2d_get_color(ffi_entity, Some(&mut observed)),
                    StatusCode::Ok
                );
                // SAFETY: get_color wrote the color before it returned Ok.
                let observed: FfiColor = unsafe { observed.assume_init() };
                assert_eq!(
                    [observed.r, observed.g, observed.b, observed.a],
                    expected_color
                );
            });
            let terrain = world.get_component::<Terrain2D>(entity).unwrap();
            assert_eq!(terrain.points(), square(4.0));
            assert_eq!(terrain.color, [1.0; 4]);
        })
        .expect("read terrain test world");
        scope.with_mut(|world| assert_eq!(flush_core_commands(world), StatusCode::Ok));
        scope.with_mut(|world| {
            let terrain = world.get_component::<Terrain2D>(entity).unwrap();
            assert_eq!(terrain.points(), points);
            assert_eq!(terrain.color, expected_color);
        });
    })
    .expect("no world is bound");
}

#[test]
fn point_buffers_report_negative_and_null_lengths() {
    let (mut app, entity) = setup();
    let entity = FfiEntity::from(entity);
    enter_world(&mut app.world, |_| {
        // SAFETY: each bad buffer is rejected before any read or write.
        unsafe {
            assert_eq!(
                acacia_terrain2d_set_points(entity, std::ptr::null(), -1),
                StatusCode::InvalidArgument
            );
            assert_eq!(peek_last_error(), "points: negative length -1");
            assert_eq!(
                acacia_terrain2d_set_points(entity, std::ptr::null(), 3),
                StatusCode::InvalidArgument
            );
            assert_eq!(peek_last_error(), "points: null pointer with length 3");
            assert_eq!(
                acacia_terrain2d_get_points(entity, std::ptr::null_mut(), -1),
                -1
            );
            assert_eq!(peek_last_error(), "out_points: negative length -1");
            assert_eq!(
                acacia_terrain2d_get_outline(entity, std::ptr::null_mut(), -1),
                -1
            );
            assert_eq!(peek_last_error(), "out_xy: negative length -1");
        }
        assert_eq!(read_points(entity), square(4.0));
    })
    .expect("no world is bound");
}

#[test]
fn outline_compute_reports_null_points_and_negative_capacity() {
    let points = native_points(&square(4.0));
    // SAFETY: the null input and the negative capacity are rejected before
    // any read or write; `points` holds the points the second call names.
    unsafe {
        assert_eq!(
            acacia_shape_outline_compute(std::ptr::null(), 4, 0, 8, std::ptr::null_mut(), 0),
            -1
        );
        assert_eq!(peek_last_error(), "points: null pointer with length 4");
        assert_eq!(
            acacia_shape_outline_compute(points.as_ptr(), 4, 0, 8, std::ptr::null_mut(), -1),
            -1
        );
        assert_eq!(peek_last_error(), "out_xy: negative length -1");
    }
}

#[test]
fn is_clockwise_reports_bad_storage_and_reads_null_empty_as_empty() {
    let pairs = [0.0f32; 3];
    let misaligned = pairs.as_ptr().cast::<u8>().wrapping_add(1).cast::<f32>();
    // SAFETY: a zero count reads nothing, and each bad buffer is rejected
    // before any read.
    unsafe {
        assert_eq!(acacia_shape_outline_is_clockwise(std::ptr::null(), -1), 0);
        assert_eq!(peek_last_error(), "xy: negative length -1");
        assert_eq!(acacia_shape_outline_is_clockwise(misaligned, 1), 0);
        assert_eq!(peek_last_error(), "xy: misaligned pointer for alignment 4");
        assert_eq!(acacia_shape_outline_is_clockwise(std::ptr::null(), 0), 0);
    }
}

#[test]
fn terrain2d_domain_table_registers_every_export() {
    let source_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/terrain2d/ffi");
    let table = &acacia_terrain::terrain2d::ffi::DOMAIN_FFI_EXPORTS;
    let unregistered = acacia_scripting_core::unregistered_domain_ffi_exports(&source_root, table)
        .expect("the Terrain2D FFI sources are readable");
    assert!(
        unregistered.is_empty(),
        "unregistered Terrain2D exports: {unregistered:?}"
    );
    assert_eq!(table.domain(), "terrain2d");
}
