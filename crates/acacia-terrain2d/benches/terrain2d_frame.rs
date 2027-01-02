//! Counts what a frame of 2D spline terrain costs the CPU without a graphics
//! device: keeping the meshes of 2D shapes through `TerrainPlugin2D`.

use acacia_core::engine::ToScript;
use acacia_terrain2d::engine::Terrain2DProfileHandle;
use std::time::Duration;

use acacia_app::{App, DefaultPlugins, Time};
use acacia_benchmark_support::{Instructions, criterion_case};
use acacia_core::{Asset, AssetId, Entity, Rect, Vector2};
use acacia_ecs::DEFAULT_FIXED_DELTA_SECS;
use acacia_loader::{AssetLoaderPlugin, Handle};
use acacia_node::NodePlugin;
use acacia_render2d::engine::{TextureAtlasData, texture_atlas_from_data};
use acacia_spline::{Spline2D, SplineData, SplinePoint2D, SplineTangentMode};
use acacia_terrain2d::engine::new_shape_profile;
use acacia_terrain2d::{ShapeAngleRange, ShapeFill, ShapeMeshCache, ShapePointStyle, Terrain2D, TerrainPlugin2D};
use criterion::measurement::Measurement;
use criterion::{Bencher, Criterion, criterion_main};
use glam::Vec2;

const SHAPES: usize = 100;
const SHAPE_POINTS: usize = 32;

fn fill<T: Asset>(handle: &Handle<T>, value: T) {
    assert!(acacia_loader::engine::handle_set_loaded(handle, value));
}

fn ready<T: Asset>(value: T) -> Handle<T> {
    let handle = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    fill(&handle, value);
    handle
}

fn game() -> App {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(NodePlugin);
    app
}

fn frame(app: &mut App) {
    acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>())
        .advance_seconds_before_schedule(DEFAULT_FIXED_DELTA_SECS);
    app.update();
}

fn counted_frame(app: &mut App) {
    Instructions.start();
    frame(app);
    Instructions.end(());
}

/// Point `index` of a smooth closed shape about 8 units across.
fn shape_point(index: usize, bump: f32) -> SplinePoint2D {
    let angle = index as f32 / SHAPE_POINTS as f32 * std::f32::consts::TAU;
    SplinePoint2D {
        position: (Vec2::from_angle(angle) * (4.0 + 0.5 * (angle * 5.0).sin() + bump)).to_script(),
        mode: SplineTangentMode::Auto,
        ..SplinePoint2D::default()
    }
}

/// [`SHAPES`] filled 2D shapes with an edge sprite along their tops.
fn shapes() -> (App, Vec<Entity>) {
    let mut app = game();
    app.add_plugin(TerrainPlugin2D);
    let atlas = ready(texture_atlas_from_data(TextureAtlasData {
        width: 64,
        height: 64,
        ..Default::default()
    }));
    let edge = acacia_render2d::engine::sprite_from_atlas(
        atlas,
        Rect::from_min_max(Vector2::ZERO, Vector2::new(64.0, 16.0)),
        Vec2::splat(0.5),
        32.0,
    );
    let profile = ready(new_shape_profile(
        ShapeFill {
            texture: Some(AssetId::new()),
            ..ShapeFill::default()
        },
        vec![ShapeAngleRange {
            start: -60.0,
            end: 60.0,
            order: 0,
            sprites: vec![ready(edge)],
        }],
        Vec::new(),
    ));
    let points = (0..SHAPE_POINTS).map(|index| shape_point(index, 0.0)).collect();
    let spline = Spline2D::default().with_points(points).expect("valid points");
    let mut terrain = Terrain2D::default().with_profile_handle(profile);
    terrain
        .set_spline(
            spline.with_closed(true),
            SplineData::new(vec![ShapePointStyle::default(); SHAPE_POINTS]),
        )
        .expect("a valid shape");
    let entities = (0..SHAPES)
        .map(|_| {
            let entity = app.world.spawn();
            app.world.insert(entity, terrain.clone());
            entity
        })
        .collect();
    frame(&mut app);
    (app, entities)
}

/// Count a frame of shapes whose meshes are built, `edited` of which have a
/// point moved before it.
fn count_shapes(b: &mut Bencher<'_, Instructions>, edited: usize) {
    let (mut app, entities) = shapes();
    let revisions = |app: &App| -> Vec<u64> {
        let meshes = entities
            .iter()
            .map(|&entity| app.world.get_component::<ShapeMeshCache>(entity));
        meshes
            .map(|mesh| {
                let mesh = mesh.expect("every shape has a mesh");
                assert!(mesh.mesh.bounds.max().x > 3.0, "a shape has an extent");
                mesh.revision
            })
            .collect()
    };
    b.iter_custom(|iterations| {
        for _ in 0..iterations {
            let before = revisions(&app);
            for &entity in &entities[..edited] {
                let mut terrain = app.world.get_component_mut::<Terrain2D>(entity).expect("a shape");
                terrain
                    .set_point(3, shape_point(3, 0.25), ShapePointStyle::default())
                    .expect("a valid point");
            }
            counted_frame(&mut app);
            let rebuilt = before
                .iter()
                .zip(revisions(&app))
                .filter(|(before, now)| *before != now);
            assert_eq!(
                rebuilt.count(),
                edited,
                "a frame builds the meshes of the edited shapes"
            );
        }
        Duration::ZERO
    });
}

fn benchmark_suite(c: &mut Criterion<Instructions>) {
    criterion_case!(c, "terrain-frame.shapes-still.100", |b| count_shapes(b, 0));
    criterion_case!(c, "terrain-frame.shapes-edited.1-of-100", |b| count_shapes(b, 1));
}

acacia_benchmark_support::instruction_group!(benches, benchmark_suite);
criterion_main!(benches);
