use super::*;
use acacia_core::{Asset, AssetId};
use acacia_loader::Handle;
use acacia_render2d::{Camera2D, ScreenSize, Sprite, TextureAtlas};

use crate::terrain2d::{
    ShapeAngleRange, ShapeFill, ShapePoint, ShapeProfile, TerrainPlugin2D,
    rebuild_terrain2d_mesh_system,
};

fn ready<T: Asset>(value: T) -> Handle<T> {
    let handle = Handle::new(AssetId::new());
    assert!(handle.set_loading());
    assert!(handle.set_loaded(value));
    handle
}

fn profile() -> Handle<ShapeProfile> {
    let atlas = ready(TextureAtlas {
        width: 64,
        height: 64,
        ..TextureAtlas::default()
    });
    let edge = ready(Sprite::from_atlas(
        atlas,
        Rect2::new(Vec2::ZERO, Vec2::new(64.0, 16.0)),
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
    terrain.sort_layer = sort_layer;
    terrain.sort_order = sort_order;
    terrain
        .set_points(&[
            ShapePoint::linear(Vec2::new(-1.0, -1.0)),
            ShapePoint::linear(Vec2::new(1.0, -1.0)),
            ShapePoint::linear(Vec2::new(1.0, 1.0)),
            ShapePoint::linear(Vec2::new(-1.0, 1.0)),
        ])
        .expect("valid square shape");
    let entity = world.spawn();
    world.add_component(entity, terrain);
    world.add_component(
        entity,
        GlobalTransform2D {
            position,
            ..GlobalTransform2D::default()
        },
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
    app.world.insert_resource(ScreenSize {
        width: 320,
        height: 200,
    });
    app.world.insert_resource(PixelsPerUnit(16.0));

    let profile = profile();
    let front = spawn_terrain(&mut app.world, &profile, Vec2::new(-3.0, 0.0), 2, -7);
    let back = spawn_terrain(&mut app.world, &profile, Vec2::new(3.0, 0.0), 1, 12);
    let offscreen = spawn_terrain(&mut app.world, &profile, Vec2::new(1_000.0, 0.0), 0, 0);
    let hidden_layer = spawn_terrain(&mut app.world, &profile, Vec2::ZERO, 0, 0);
    app.world.add_component(hidden_layer, RenderLayers(1 << 2));
    let disabled = spawn_terrain(&mut app.world, &profile, Vec2::ZERO, 0, 0);

    rebuild_terrain2d_mesh_system(&mut app.world);
    for entity in [front, back, offscreen, hidden_layer, disabled] {
        let cache = app.world.get_component::<ShapeMeshCache>(entity).unwrap();
        assert_eq!(cache.mesh.fill_indices.len(), 6);
        assert_eq!(cache.mesh.edge_batches.len(), 1);
        assert!(!cache.mesh.edge_batches[0].indices.is_empty());
    }
    assert!(
        app.world
            .set_component_enabled::<Terrain2D>(disabled, false)
    );

    let camera = RenderCamera2D {
        entity: app.world.spawn(),
        camera: Camera2D {
            culling_mask: RenderLayers::DEFAULT.0,
            ..Camera2D::default()
        },
        transform: GlobalTransform2D::default(),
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
            assert_eq!(
                matching[0].sort_key,
                sort_key::encode(layer, true, order, 0.0, 0, 0)
            );
        }
    }

    let layer_camera = RenderCamera2D {
        camera: Camera2D {
            culling_mask: 1 << 2,
            ..camera.camera
        },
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
        let mut sprite = Sprite::from_atlas(
            atlas.clone(),
            Rect2::new(Vec2::ZERO, Vec2::splat(100.0)),
            Vec2::splat(0.5),
            100.0,
        );
        sprite.normal_map = Some(Handle::new(normal));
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
    let points = [
        ShapePoint::linear(Vec2::ZERO),
        ShapePoint {
            sprite_variant: 1,
            ..ShapePoint::linear(Vec2::X)
        },
        ShapePoint::linear(Vec2::X * 2.0),
    ];
    let mesh = super::super::ShapeMesh::build(
        &points,
        &super::super::ShapeMeshSettings {
            open_ended: true,
            ..Default::default()
        },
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
