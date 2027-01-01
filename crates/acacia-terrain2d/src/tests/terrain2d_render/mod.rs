use super::*;
use acacia_app::{RenderLayerMask, SortLayer, SortOrder};
use acacia_core::engine::ToScript;
use acacia_core::{Asset, AssetId, Vector2};
use acacia_loader::Handle;
use acacia_render2d::{Camera2D, PixelsPerUnit, ScreenSize};

use crate::{
    ShapeAngleRange, ShapeFill, ShapePointStyle, ShapeProfile, TerrainPlugin2D, rebuild_terrain_2d_mesh_system,
};

fn ready<T: Asset>(value: T) -> Handle<T> {
    let handle = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(&handle, value));
    handle
}

fn profile() -> Handle<ShapeProfile> {
    let atlas = ready(acacia_render2d::engine::texture_atlas_from_data(
        acacia_render2d::engine::TextureAtlasData {
            width: 64,
            height: 64,
            ..Default::default()
        },
    ));
    let edge = ready(acacia_render2d::engine::sprite_from_atlas(
        atlas,
        Rect::from_min_max(Vector2::ZERO, Vector2::new(64.0, 16.0)),
        Vec2::splat(0.5),
        32.0,
    ));
    ready(ShapeProfile {
        fill: ShapeFill {
            texture: Some(AssetId::new()),
            ..ShapeFill::default()
        },
        angle_ranges: vec![ShapeAngleRange {
            start: -45.0,
            end: 45.0,
            order: 3,
            sprites: vec![edge],
        }],
        corners: Vec::new(),
    })
}

fn spawn_terrain(
    world: &mut World,
    profile: &Handle<ShapeProfile>,
    position: Vec2,
    sort_layer: u8,
    sort_order: i16,
) -> Entity {
    let mut terrain = Terrain2D::default();
    terrain.profile = profile.clone();
    terrain.sort_layer = SortLayer::new(sort_layer);
    terrain.sort_order = SortOrder::new(sort_order);
    let square = [
        Vec2::new(-1.0, -1.0),
        Vec2::new(1.0, -1.0),
        Vec2::new(1.0, 1.0),
        Vec2::new(-1.0, 1.0),
    ];
    terrain
        .set_spline(
            linear_spline(&square, true),
            acacia_spline::SplineData::new(vec![ShapePointStyle::default(); 4]),
        )
        .expect("valid square shape");
    let entity = world.spawn();
    world.add_component(entity, terrain);
    world.add_component(
        entity,
        acacia_ecs::Transform2D::identity()
            .with_local_position(position.to_script())
            .to_world(),
    );
    entity
}

#[test]
fn one_draw_item_per_terrain2d() {
    let mut app = App::new();
    app.add_plugin(TerrainPlugin2D);
    app.add_plugin(TerrainRenderPlugin2D);
    app.world.register_component::<RenderLayers>("RenderLayers");
    app.world.register_component::<Camera2D>("Camera2D");
    app.world.insert_resource(ScreenSize::new(320, 200));
    app.world.insert_resource(PixelsPerUnit::new(16.0));

    let profile = profile();
    let front = spawn_terrain(&mut app.world, &profile, Vec2::new(-3.0, 0.0), 2, -7);
    let back = spawn_terrain(&mut app.world, &profile, Vec2::new(3.0, 0.0), 1, 12);
    let offscreen = spawn_terrain(&mut app.world, &profile, Vec2::new(1_000.0, 0.0), 0, 0);
    let hidden_layer = spawn_terrain(&mut app.world, &profile, Vec2::ZERO, 0, 0);
    app.world.add_component(hidden_layer, RenderLayers(1 << 2));
    let disabled = spawn_terrain(&mut app.world, &profile, Vec2::ZERO, 0, 0);

    rebuild_terrain_2d_mesh_system(&mut app.world);
    for entity in [front, back, offscreen, hidden_layer, disabled] {
        let cache = app.world.get_component::<ShapeMeshCache>(entity).unwrap();
        assert_eq!(cache.mesh.fill_indices.len(), 6);
        assert_eq!(cache.mesh.edge_batches.len(), 1);
        assert!(!cache.mesh.edge_batches[0].indices.is_empty());
    }
    assert!(app.world.set_component_enabled::<Terrain2D>(disabled, false));

    let camera = RenderCamera2D {
        entity: app.world.spawn(),
        camera: Camera2D::default().with_culling_mask(RenderLayerMask::new(RenderLayers::DEFAULT.0)),
        transform: WorldTransform2D::default(),
    };
    app.world.add_component(camera.entity, camera.camera);
    app.world.add_component(camera.entity, camera.transform);
    app.run_frame(acacia_app::FrameExecution::RenderOnly);
    let mut items = Vec::new();
    collect_terrain_draws(&app.world, &mut items);
    assert_eq!(items.len(), 2);
    {
        let frame = app.world.resource::<ShapeRenderFrame>();
        assert_eq!(frame.draws.len(), 2);
        for (entity, layer, order) in [(front, 2, -7), (back, 1, 12)] {
            let matching: Vec<_> = items
                .iter()
                .filter(|item| frame.draws[item.item_index].0 == entity)
                .collect();
            assert_eq!(matching.len(), 1, "fill and edges must share one item");
            assert_eq!(matching[0].entity, Some(entity), "a sorting group finds the terrain");
            assert_eq!(
                matching[0].sort_key,
                sort_key::encode(SortLayer::new(layer), true, SortOrder::new(order), 0.0, 0, 0)
            );
        }
    }

    let layer_camera = RenderCamera2D {
        camera: camera.camera.with_culling_mask(RenderLayerMask::new(1 << 2)),
        ..camera
    };
    prepare_terrain_camera(&mut app.world, &layer_camera);
    items.clear();
    collect_terrain_draws(&app.world, &mut items);
    assert_eq!(items.len(), 1);
    let frame = app.world.resource::<ShapeRenderFrame>();
    assert_eq!(frame.draws[items[0].item_index].0, hidden_layer);
}

#[test]
fn edge_variants_with_one_atlas_keep_distinct_normal_maps() {
    let atlas = Handle::new(AssetId::new());
    let normal_ids = [AssetId::new(), AssetId::new()];
    let sprites = normal_ids.map(|normal| {
        let mut sprite = acacia_render2d::engine::sprite_from_atlas(
            atlas.clone(),
            Rect::from_min_max(Vector2::ZERO, Vector2::splat(100.0)),
            Vec2::splat(0.5),
            100.0,
        );
        acacia_render2d::engine::set_sprite_normal_map(&mut sprite, Some(Handle::new(normal)));
        ready(sprite)
    });
    let profile = ShapeProfile {
        angle_ranges: vec![ShapeAngleRange {
            start: -45.0,
            end: 45.0,
            order: 0,
            sprites: sprites.to_vec(),
        }],
        ..ShapeProfile::default()
    };
    let loaded = sprites.each_ref().map(|sprite| sprite.get().unwrap());
    let line = linear_spline(&[Vec2::ZERO, Vec2::X, Vec2::X * 2.0], false);
    let styles = acacia_spline::SplineData::new(vec![
        ShapePointStyle::default(),
        ShapePointStyle {
            sprite_variant: 1,
            ..ShapePointStyle::default()
        },
        ShapePointStyle::default(),
    ]);
    let mesh = super::super::ShapeMesh::build(
        &line,
        &styles,
        &super::super::ShapeMeshSettings::default(),
        &profile,
        |id| {
            sprites
                .iter()
                .position(|sprite| sprite.id() == id)
                .map(|index| loaded[index].as_ref())
        },
    );
    assert_eq!(mesh.edge_batches.len(), 2);
    for (batch, normal) in mesh.edge_batches.iter().zip(normal_ids) {
        assert_eq!(batch.atlas, atlas.id());
        assert_eq!(batch.normal_map, Some(normal));
        assert_eq!(batch.indices.len(), 6);
        assert!(
            batch
                .vertices
                .iter()
                .all(|vertex| { vertex.tangent == Vec2::X && vertex.bitangent == Vec2::Y })
        );
    }
}

fn linear_spline(positions: &[Vec2], closed: bool) -> acacia_spline::Spline2D {
    let points = positions
        .iter()
        .map(|&position| acacia_spline::SplinePoint2D {
            position: position.to_script(),
            ..acacia_spline::SplinePoint2D::default()
        })
        .collect();
    acacia_spline::Spline2D::default()
        .with_points(points)
        .expect("finite points")
        .with_closed(closed)
}
