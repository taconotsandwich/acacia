use acacia_app::App;
use acacia_core::engine::ToScript;
use acacia_core::{Asset, AssetId, Color, Entity, Vector2};
use acacia_ecs::World;
use acacia_ffi_abi::Out;
use acacia_loader::Handle;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::{enter_world, with_world};
use acacia_scripting_core::script_commands::{
    DeferredCommandScope, begin_script_overlay, end_script_overlay, flush_core_commands,
};
use acacia_scripting_core::{FfiEntity, StatusCode};
use acacia_spline::{Spline2D, SplineData, SplinePoint2D, SplineTangentMode};
use acacia_spline_ffi::FfiSplinePoint2D;
use acacia_terrain2d::engine::Terrain2DProfileHandle;
use acacia_terrain2d::{
    ShapeFill, ShapeMeshCache, ShapePointStyle, Terrain2D, TerrainPlugin2D, rebuild_terrain_2d_mesh_system,
};
use acacia_terrain2d_ffi::{
    FfiShapePointStyle, acacia_terrain2d_compute_outline, acacia_terrain2d_get_color, acacia_terrain2d_get_outline,
    acacia_terrain2d_get_point, acacia_terrain2d_get_spline, acacia_terrain2d_last_error, acacia_terrain2d_set_color,
    acacia_terrain2d_set_point, acacia_terrain2d_set_spline, acacia_terrain2d_split_style,
};
use glam::Vec2;

fn ready<T: Asset>(value: T) -> Handle<T> {
    let handle = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(&handle, value));
    handle
}

/// A terrain's spline and the style of each of its points.
type Shape = (Vec<SplinePoint2D>, Vec<ShapePointStyle>);

fn square(size: f32) -> Shape {
    let points = [
        Vec2::ZERO,
        Vec2::new(size, 0.0),
        Vec2::splat(size),
        Vec2::new(0.0, size),
    ]
    .into_iter()
    .map(|position| SplinePoint2D {
        position: position.to_script(),
        ..SplinePoint2D::default()
    })
    .collect();
    let styles = (0..4)
        .map(|variant| ShapePointStyle::default().with_sprite_variant(variant))
        .collect();
    (points, styles)
}

fn shape_of(terrain: &Terrain2D) -> Shape {
    (
        terrain.spline().points().to_vec(),
        terrain.point_styles().values().to_vec(),
    )
}

fn set_shape(terrain: &mut Terrain2D, (points, styles): &Shape) {
    let spline = Spline2D::default()
        .with_points(points.clone())
        .unwrap()
        .with_closed(true);
    terrain.set_spline(spline, SplineData::new(styles.clone())).unwrap();
}

fn setup() -> (App, Entity) {
    let mut app = App::new();
    app.add_plugin(TerrainPlugin2D);
    let mut terrain = Terrain2D::default();
    terrain.set_profile_handle(ready(acacia_terrain2d::engine::new_shape_profile(
        ShapeFill {
            texture: Some(AssetId::new()),
            ..ShapeFill::default()
        },
        Vec::new(),
        Vec::new(),
    )));
    set_shape(&mut terrain, &square(4.0));
    let entity = app.world.spawn();
    app.world.add_component(entity, terrain);
    rebuild_terrain_2d_mesh_system(&mut app.world);
    (app, entity)
}

fn native((points, styles): &Shape) -> (Vec<FfiSplinePoint2D>, Vec<FfiShapePointStyle>) {
    (
        points.iter().map(FfiSplinePoint2D::encode).collect(),
        styles.iter().map(FfiShapePointStyle::encode).collect(),
    )
}

/// Replaces the entity's shape with `shape`, closed, through the C ABI.
fn write_shape(entity: FfiEntity, shape: &Shape) -> StatusCode {
    let (points, styles) = native(shape);
    // SAFETY: `points` and `styles` each hold the count the call names.
    unsafe { acacia_terrain2d_set_spline(entity, points.as_ptr(), styles.as_ptr(), points.len() as u32, 1) }
}

/// The entity's shape and closed flag, read through the C ABI.
fn read_shape(entity: FfiEntity) -> (Shape, bool) {
    let (mut count, mut closed) = (0u32, 0u8);
    assert_eq!(
        // SAFETY: null buffers only ask for the count.
        unsafe {
            acacia_terrain2d_get_spline(
                entity,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                0,
                Out::from(&mut count),
                Out::from(&mut closed),
            )
        },
        StatusCode::Ok
    );
    let mut points = vec![FfiSplinePoint2D::default(); count as usize];
    let mut styles = vec![FfiShapePointStyle::default(); count as usize];
    let mut written = 0u32;
    assert_eq!(
        // SAFETY: `points` and `styles` each hold `count` writable values.
        unsafe {
            acacia_terrain2d_get_spline(
                entity,
                points.as_mut_ptr(),
                styles.as_mut_ptr(),
                count,
                Out::from(&mut written),
                Out::from(&mut closed),
            )
        },
        StatusCode::Ok
    );
    assert_eq!(written, count);
    let shape = (
        points.into_iter().map(|point| point.decode().unwrap()).collect(),
        styles.into_iter().map(|style| style.decode().unwrap()).collect(),
    );
    (shape, closed != 0)
}

fn read_points(entity: FfiEntity) -> Shape {
    let (shape, closed) = read_shape(entity);
    assert!(closed);
    shape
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
fn ffi_set_spline_marks_the_mesh_dirty() {
    let (mut app, entity) = setup();
    let original_revision = app.world.get_component::<ShapeMeshCache>(entity).unwrap().revision;
    let points = square(6.0);
    {
        enter_world(&mut app.world, |_| {
            assert_eq!(write_shape(FfiEntity::from(entity), &points), StatusCode::Ok);
        })
        .expect("no world is bound");
    }
    assert_eq!(shape_of(&app.world.get_component::<Terrain2D>(entity).unwrap()), points);
    assert_eq!(
        app.world.get_component::<ShapeMeshCache>(entity).unwrap().revision,
        original_revision
    );
    rebuild_terrain_2d_mesh_system(&mut app.world);
    {
        let cache = app.world.get_component::<ShapeMeshCache>(entity).unwrap();
        assert_eq!(cache.revision, original_revision + 1);
        assert_eq!(cache.mesh.bounds.max(), Vector2::splat(6.0));
    }
    rebuild_terrain_2d_mesh_system(&mut app.world);
    assert_eq!(
        app.world.get_component::<ShapeMeshCache>(entity).unwrap().revision,
        original_revision + 1
    );
}

#[test]
fn deferred_point_writes_are_visible_inside_the_same_callback() {
    let (mut app, entity) = setup();
    let written = square(6.0);
    let mut points = written.clone();
    points.0[2].position = Vector2::new(8.0, 6.0);
    points.1[2].height = 2.5;
    let edited = FfiSplinePoint2D::encode(&points.0[2]);
    let edited_style = FfiShapePointStyle::encode(&points.1[2]);
    let ffi_entity = FfiEntity::from(entity);
    enter_world(&mut app.world, |scope| {
        with_world(|world| {
            callback(world, || {
                assert_eq!(write_shape(ffi_entity, &written), StatusCode::Ok);
                assert_eq!(
                    acacia_terrain2d_set_point(ffi_entity, 2, Some(&edited), Some(&edited_style)),
                    StatusCode::Ok
                );
                assert_eq!(read_points(ffi_entity), points);
                let (mut point, mut style) = (FfiSplinePoint2D::default(), FfiShapePointStyle::default());
                assert_eq!(
                    acacia_terrain2d_get_point(ffi_entity, 2, Out::from(&mut point), Out::from(&mut style)),
                    StatusCode::Ok
                );
                assert_eq!((point.decode().unwrap(), style), (points.0[2], edited_style));
                assert_eq!(
                    shape_of(&world.get_component::<Terrain2D>(entity).unwrap()),
                    square(4.0)
                );
            });
        })
        .expect("read terrain test world");
        scope.with_mut(|world| {
            assert_eq!(
                shape_of(&world.get_component::<Terrain2D>(entity).unwrap()),
                square(4.0)
            );
        });
        scope.with_mut(|world| assert_eq!(flush_core_commands(world), StatusCode::Ok));
        scope.with_mut(|world| {
            assert_eq!(shape_of(&world.get_component::<Terrain2D>(entity).unwrap()), points);
        });
    })
    .expect("no world is bound");
}

#[test]
fn consecutive_callbacks_preserve_point_and_color_writes_when_flushed() {
    let (mut app, entity) = setup();
    let points = square(7.0);
    let color = Color::new(0.25, 0.5, 0.75, 0.625);
    let expected_color = [color.r(), color.g(), color.b(), color.a()];
    let ffi_entity = FfiEntity::from(entity);
    enter_world(&mut app.world, |scope| {
        with_world(|world| {
            callback(world, || {
                assert_eq!(write_shape(ffi_entity, &points), StatusCode::Ok);
                assert_eq!(read_points(ffi_entity), points);
            });
            callback(world, || {
                assert_eq!(read_points(ffi_entity), square(4.0));
                assert_eq!(acacia_terrain2d_set_color(ffi_entity, Some(&color)), StatusCode::Ok);
                let mut observed = Color::CLEAR;
                assert_eq!(
                    acacia_terrain2d_get_color(ffi_entity, Out::from(&mut observed)),
                    StatusCode::Ok
                );
                assert_eq!([observed.r(), observed.g(), observed.b(), observed.a()], expected_color);
            });
            let terrain = world.get_component::<Terrain2D>(entity).unwrap();
            assert_eq!(shape_of(&terrain), square(4.0));
            assert_eq!(terrain.color(), acacia_core::Color::WHITE);
        })
        .expect("read terrain test world");
        scope.with_mut(|world| assert_eq!(flush_core_commands(world), StatusCode::Ok));
        scope.with_mut(|world| {
            let terrain = world.get_component::<Terrain2D>(entity).unwrap();
            assert_eq!(shape_of(&terrain), points);
            assert_eq!(
                terrain.color(),
                acacia_core::Color::new(
                    expected_color[0],
                    expected_color[1],
                    expected_color[2],
                    expected_color[3],
                )
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn point_buffers_report_null_storage_short_capacity_and_bad_flags() {
    let (mut app, entity) = setup();
    let entity = FfiEntity::from(entity);
    let (points, styles) = native(&square(4.0));
    enter_world(&mut app.world, |_| {
        // SAFETY: each bad buffer is rejected before any read or write, and
        // `points` and `styles` hold the counts the calls name.
        unsafe {
            assert_eq!(
                acacia_terrain2d_set_spline(entity, std::ptr::null(), styles.as_ptr(), 3, 1),
                StatusCode::InvalidArgument
            );
            assert_eq!(peek_last_error(), "points: null pointer with length 3");
            assert_eq!(
                acacia_terrain2d_set_spline(entity, points.as_ptr(), std::ptr::null(), 4, 1),
                StatusCode::InvalidArgument
            );
            assert_eq!(peek_last_error(), "styles: null pointer with length 4");
            assert_eq!(
                acacia_terrain2d_set_spline(entity, points.as_ptr(), styles.as_ptr(), 4, 2),
                StatusCode::InvalidArgument
            );
            assert_eq!(peek_last_error(), "closed must be zero or one");
            let mut bad = styles.clone();
            bad[1].corner = 2;
            assert_eq!(
                acacia_terrain2d_set_spline(entity, points.as_ptr(), bad.as_ptr(), 4, 1),
                StatusCode::InvalidArgument
            );
            assert_eq!(peek_last_error(), "shape corner must be zero or one");
            bad[1] = FfiShapePointStyle {
                height: -1.0,
                ..styles[1]
            };
            assert_eq!(
                acacia_terrain2d_set_spline(entity, points.as_ptr(), bad.as_ptr(), 4, 1),
                StatusCode::InvalidArgument
            );
            assert_eq!(peek_last_error(), "shape point height must be finite and non-negative");
            assert_eq!(acacia_terrain2d_last_error(), 1);
            let mut short = [FfiSplinePoint2D::default(); 3];
            let (mut count, mut closed) = (0u32, 0u8);
            assert_eq!(
                acacia_terrain2d_get_spline(
                    entity,
                    short.as_mut_ptr(),
                    std::ptr::null_mut(),
                    3,
                    Out::from(&mut count),
                    Out::from(&mut closed),
                ),
                StatusCode::InvalidArgument
            );
            assert_eq!(count, 4);
            assert_eq!(
                peek_last_error(),
                "InsufficientCapacity: insufficient shape point buffer capacity"
            );
            assert_eq!(acacia_terrain2d_get_outline(entity, std::ptr::null_mut(), -1), -1);
            assert_eq!(peek_last_error(), "out_xy: negative length -1");
        }
        assert_eq!(read_shape(entity), (square(4.0), true));
    })
    .expect("no world is bound");
}

#[test]
fn a_terrain_reads_open_and_splits_by_its_point_styles() {
    let (mut app, entity) = setup();
    let entity = FfiEntity::from(entity);
    let (points, styles) = native(&square(4.0));
    enter_world(&mut app.world, |_| {
        // SAFETY: `points` and `styles` hold the count the call names.
        let opened = unsafe { acacia_terrain2d_set_spline(entity, points.as_ptr(), styles.as_ptr(), 4, 0) };
        assert_eq!(opened, StatusCode::Ok);
        assert_eq!(read_shape(entity), (square(4.0), false));
    })
    .expect("no world is bound");
    let (mut found, mut index, mut style) = (0u8, -1i32, FfiShapePointStyle::default());
    // SAFETY: `points` and `styles` hold the count the call names.
    let status = unsafe {
        acacia_terrain2d_split_style(
            points.as_ptr(),
            styles.as_ptr(),
            4,
            1,
            0.375,
            Out::from(&mut found),
            Out::from(&mut index),
            Out::from(&mut style),
        )
    };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!((found, index), (1, 2));
    assert_eq!(
        style.decode().unwrap(),
        ShapePointStyle::default().with_sprite_variant(1)
    );
    // SAFETY: a spline without points reads nothing.
    let status = unsafe {
        acacia_terrain2d_split_style(
            std::ptr::null(),
            std::ptr::null(),
            0,
            1,
            0.5,
            Out::from(&mut found),
            Out::from(&mut index),
            Out::from(&mut style),
        )
    };
    assert_eq!((status, found), (StatusCode::Ok, 0));
    assert_eq!(acacia_terrain2d_last_error(), 255);
    // SAFETY: `points` and `styles` hold the count the call names.
    let status = unsafe {
        acacia_terrain2d_split_style(
            points.as_ptr(),
            styles.as_ptr(),
            4,
            1,
            f32::NAN,
            Out::from(&mut found),
            Out::from(&mut index),
            Out::from(&mut style),
        )
    };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "collider offset and split fraction must be finite");
    assert_eq!(acacia_terrain2d_last_error(), 7);
}

#[test]
fn outline_compute_follows_the_spline_and_reports_bad_arguments() {
    let (points, _) = native(&square(4.0));
    let mut xy = [0.0f32; 8];
    // SAFETY: `points` holds the points each call names and `xy` holds four
    // (x, y) pairs; the null input and the negative capacity are rejected
    // before any read or write.
    unsafe {
        assert_eq!(
            acacia_terrain2d_compute_outline(points.as_ptr(), 4, 1, 8, xy.as_mut_ptr(), 4),
            4
        );
        assert_eq!(xy, [0.0, 0.0, 4.0, 0.0, 4.0, 4.0, 0.0, 4.0]);
        assert_eq!(
            acacia_terrain2d_compute_outline(std::ptr::null(), 4, 0, 8, std::ptr::null_mut(), 0),
            -1
        );
        assert_eq!(peek_last_error(), "points: null pointer with length 4");
        assert_eq!(
            acacia_terrain2d_compute_outline(points.as_ptr(), 4, 2, 8, std::ptr::null_mut(), 0),
            -1
        );
        assert_eq!(peek_last_error(), "closed must be zero or one");
        assert_eq!(
            acacia_terrain2d_compute_outline(points.as_ptr(), 4, 0, 8, std::ptr::null_mut(), -1),
            -1
        );
        assert_eq!(peek_last_error(), "out_xy: negative length -1");
    }
    let mut curved = points.clone();
    curved[0].mode = SplineTangentMode::Auto as u8;
    // SAFETY: `curved` holds the points the call names.
    let count = unsafe { acacia_terrain2d_compute_outline(curved.as_ptr(), 4, 1, 8, std::ptr::null_mut(), 0) };
    assert!(count > 4, "{count}");
}

#[test]
fn terrain2d_domain_table_registers_every_export() {
    let source_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let table = &acacia_terrain2d_ffi::DOMAIN_FFI_EXPORTS;
    let unregistered = acacia_scripting_core::unregistered_domain_ffi_exports(&source_root, table)
        .expect("the Terrain2D FFI sources are readable");
    assert!(
        unregistered.is_empty(),
        "unregistered Terrain2D exports: {unregistered:?}"
    );
    assert_eq!(table.domain(), "terrain2d");
}
