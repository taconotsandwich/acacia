use acacia_app::App;
use acacia_core::{Asset, AssetId, Entity};
use acacia_ecs::World;
use acacia_loader::Handle;
use acacia_scripting_core::ffi::world_ptr::{enter_world, with_world};
use acacia_scripting_core::script_commands::{
    DeferredCommandScope, begin_script_overlay, end_script_overlay, flush_core_commands,
};
use acacia_scripting_core::{FfiColor, FfiEntity, StatusCode};
use acacia_terrain::terrain2d::ffi::{
    FfiShapePoint, acacia_terrain2d_get_color, acacia_terrain2d_get_point_count,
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
                    unsafe { acacia_terrain2d_set_point(ffi_entity, 2, &edited) },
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
                    unsafe { acacia_terrain2d_set_color(ffi_entity, &color) },
                    StatusCode::Ok
                );
                let mut observed = FfiColor {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.0,
                };
                assert_eq!(
                    unsafe { acacia_terrain2d_get_color(ffi_entity, &mut observed) },
                    StatusCode::Ok
                );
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
