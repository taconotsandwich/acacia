use crate::engine::tilemap2d::Tilemap2DHandles;
use acacia_core::engine::{ToGlam, ToScript};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use acacia_app::{App, FrameExecution};
use acacia_core::{AssetId, Entity, Rect, RectInt, Vector2, Vector2Int};
use acacia_ecs::World;
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_ecs::transform2d::{Transform2D, WorldTransform2D};
use acacia_light2d::{LightPlugin2D, PointLight2D, ShadowCaster, ShadowPreparedFrame};
use acacia_loader::Handle;
use acacia_node::NodePlugin;
use acacia_render2d::{PixelsPerUnit, TextureAtlas};
use acacia_tilemap_core::{TilemapStaggerAxis, TilemapStaggerIndex};
use glam::{IVec2, UVec2, Vec2};
use tracing::Subscriber;
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};

use super::{TilemapOccluderChild, TilemapOccluderState, generate_tilemap_2d_occluders_system};
use crate::{
    TileCell2D, TileCollision2D, TileData2D, TileDef2D, TileOccluder2D, Tilemap2D, TilemapCollisionChunk,
    TilemapPlugin2D, TilemapProjection, Tileset2D,
};

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<Tilemap2D>("Tilemap2D");
    world.register_component::<ShadowCaster>("ShadowCaster");
    world.register_component::<Transform2D>("Transform2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world.register_component::<TilemapOccluderState>("TilemapOccluderState");
    world.register_component::<TilemapOccluderChild>("TilemapOccluderChild");
    world
}

fn loaded_tileset(tile_size: UVec2, defs: Vec<TileDef2D>) -> Handle<Tileset2D> {
    let atlas = Handle::<TextureAtlas>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&atlas);
    acacia_loader::engine::handle_set_loaded(
        &atlas,
        acacia_render2d::engine::texture_atlas_from_data(acacia_render2d::engine::TextureAtlasData {
            width: 64,
            height: 64,
            ..Default::default()
        }),
    );
    let handle = Handle::<Tileset2D>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(
        &handle,
        crate::engine::tilemap2d::new_tileset_2d(atlas, tile_size, defs),
    );
    handle
}

fn def_solid_wall() -> TileDef2D {
    let mut def = TileDef2D::from_rect(Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)));
    def.collision = Some(TileCollision2D::Full);
    def.occluder = Some(TileOccluder2D::SameAsCollision);
    def
}

fn def_collision_shape_occluder(points: Vec<Vec2>) -> TileDef2D {
    let mut def = TileDef2D::from_rect(Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)));
    def.collision = Some(TileCollision2D::Shape(points));
    def.occluder = Some(TileOccluder2D::SameAsCollision);
    def
}

fn def_custom_occluder(polygons: Vec<Vec<Vec2>>) -> TileDef2D {
    let mut def = TileDef2D::from_rect(Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)));
    def.occluder = Some(TileOccluder2D::Polygons(polygons));
    def
}

fn def_plain() -> TileDef2D {
    TileDef2D::from_rect(Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)))
}

fn spawn_tilemap_in(world: &mut World, tilemap: Tilemap2D) -> Entity {
    let entity = world.spawn();
    world.add_component(entity, tilemap);
    entity
}

fn spawn_tilemap(world: &mut World, tiles: Vec<TileCell2D>, size: UVec2, tileset: Handle<Tileset2D>) -> Entity {
    let tilemap = Tilemap2D::default()
        .with_tileset_handle(tileset)
        .with_tile_data_handle(Handle::new(AssetId::new()))
        .with_cells(
            TileData2D::new(RectInt::new(Vector2Int::ZERO, size.as_ivec2().to_script()), tiles)
                .expect("one cell per bounds cell"),
        );
    spawn_tilemap_in(world, tilemap)
}

fn occluder_children(world: &World, parent: Entity) -> Vec<Entity> {
    world
        .collect_descendants(parent)
        .into_iter()
        .filter(|child| {
            world
                .get_component::<TilemapOccluderChild>(*child)
                .is_some_and(|marker| marker.tilemap == parent)
        })
        .collect()
}

fn children_by_chunk(world: &World, tilemap: Entity) -> BTreeMap<TilemapCollisionChunk, BTreeSet<Entity>> {
    let mut by_chunk = BTreeMap::new();
    for child in world.collect_descendants(tilemap) {
        let Some(marker) = world.get_component::<TilemapOccluderChild>(child) else {
            continue;
        };
        if marker.tilemap == tilemap {
            by_chunk.entry(marker.chunk).or_insert_with(BTreeSet::new).insert(child);
        }
    }
    by_chunk
}

fn world_polygon(world: &World, child: Entity) -> Vec<Vec2> {
    let pos = world.get_component::<Transform2D>(child).unwrap().local_position();
    world
        .get_component::<ShadowCaster>(child)
        .unwrap()
        .shape()
        .iter()
        .map(|&v| v.to_glam() + pos.to_glam())
        .collect()
}

fn assert_vec2_eq(actual: Vec2, expected: Vec2, context: &str) {
    assert!(
        (actual - expected).abs().max_element() < 1e-5,
        "{context}: got {actual:?}, expected {expected:?}"
    );
}

#[derive(Default)]
struct MessageVisitor(String);

impl Visit for MessageVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.0 = format!("{value:?}");
        }
    }
}

struct WarnCapture(Arc<Mutex<Vec<String>>>);

impl Subscriber for WarnCapture {
    fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
        *metadata.level() <= tracing::Level::WARN
    }

    fn new_span(&self, _span: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }

    fn record(&self, _span: &Id, _values: &Record<'_>) {}

    fn record_follows_from(&self, _span: &Id, _follows: &Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        if *event.metadata().level() == tracing::Level::WARN {
            let mut visitor = MessageVisitor::default();
            event.record(&mut visitor);
            self.0.lock().unwrap().push(visitor.0);
        }
    }

    fn enter(&self, _span: &Id) {}

    fn exit(&self, _span: &Id) {}
}

fn capture_warnings<R>(run: impl FnOnce() -> R) -> (R, Vec<String>) {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let out = acacia_tracing_test_support::with_subscriber(WarnCapture(captured.clone()), run);
    let warnings = captured.lock().unwrap().clone();
    (out, warnings)
}

#[test]
fn solid_walls_merge_inside_a_chunk_and_same_as_collision_without_collision_emits_nothing() {
    let mut world = setup_world();
    let mut same_without_collision = def_plain();
    same_without_collision.occluder = Some(TileOccluder2D::SameAsCollision);
    let tileset = loaded_tileset(UVec2::splat(16), vec![def_solid_wall(), same_without_collision]);

    let solid = spawn_tilemap(
        &mut world,
        vec![TileCell2D::new(0); 100],
        UVec2::splat(10),
        tileset.clone(),
    );
    let empty_same = spawn_tilemap(&mut world, vec![TileCell2D::new(1); 4], UVec2::splat(2), tileset);

    generate_tilemap_2d_occluders_system(&mut world);

    let kids = occluder_children(&world, solid);
    assert_eq!(kids.len(), 1, "10x10 solid wall must merge into one ShadowCaster");
    let poly = world_polygon(&world, kids[0]);
    assert_eq!(poly.len(), 4);
    assert_vec2_eq(poly[0], Vec2::ZERO, "min corner");
    assert_vec2_eq(poly[2], Vec2::splat(1.6), "max corner at 16px/100ppu * 10");

    assert!(
        occluder_children(&world, empty_same).is_empty(),
        "SameAsCollision with collision: None must emit no ShadowCaster children"
    );
}

#[test]
fn custom_polygons_and_same_as_collision_shapes_apply_flips() {
    let mut world = setup_world();
    let triangle = vec![Vec2::ZERO, Vec2::new(16.0, 0.0), Vec2::new(0.0, 8.0)];
    let multi = vec![
        vec![Vec2::ZERO, Vec2::new(8.0, 0.0), Vec2::new(0.0, 8.0)],
        vec![Vec2::new(8.0, 8.0), Vec2::new(16.0, 8.0), Vec2::new(16.0, 16.0)],
    ];
    let tileset = loaded_tileset(
        UVec2::splat(16),
        vec![def_collision_shape_occluder(triangle), def_custom_occluder(multi)],
    );

    // Tile 0 with H+D flip at (0,0), tile 1 with V flip at (1,0).
    let entity = spawn_tilemap(
        &mut world,
        vec![
            TileCell2D::transformed(0, true, false, true),
            TileCell2D::transformed(1, false, true, false),
        ],
        UVec2::new(2, 1),
        tileset,
    );

    generate_tilemap_2d_occluders_system(&mut world);

    let kids = occluder_children(&world, entity);
    assert_eq!(kids.len(), 3, "1 shape polygon + 2 custom polygons");
    let first = world_polygon(&world, kids[0]);
    let expected_first = [Vec2::new(0.16, 0.0), Vec2::new(0.16, 0.16), Vec2::new(0.08, 0.0)];
    for (actual, expected) in first.iter().zip(expected_first) {
        assert_vec2_eq(*actual, expected, "H+D flipped SameAsCollision shape");
    }
    let second = world_polygon(&world, kids[1]);
    let expected_second = [Vec2::new(0.16, 0.16), Vec2::new(0.24, 0.16), Vec2::new(0.16, 0.08)];
    for (actual, expected) in second.iter().zip(expected_second) {
        assert_vec2_eq(*actual, expected, "V-flipped first custom polygon");
    }
}

#[test]
fn isometric_staggered_and_hexagonal_projections_emit_exact_outlines() {
    let mut world = setup_world();
    let tileset = loaded_tileset(UVec2::new(16, 8), vec![def_solid_wall()]);
    let iso = spawn_tilemap_in(
        &mut world,
        Tilemap2D::default()
            .with_tileset_handle(tileset.clone())
            .with_tile_data_handle(Handle::new(AssetId::new()))
            .with_cells(
                TileData2D::new(
                    RectInt::new(Vector2Int::ZERO, IVec2::splat(2).to_script()),
                    vec![TileCell2D::new(0); 4],
                )
                .unwrap(),
            )
            .with_projection(TilemapProjection::Isometric),
    );
    let staggered = spawn_tilemap_in(
        &mut world,
        Tilemap2D::default()
            .with_tileset_handle(tileset)
            .with_tile_data_handle(Handle::new(AssetId::new()))
            .with_cells(
                TileData2D::new(
                    RectInt::new(Vector2Int::ZERO, Vector2Int::new(3, 1)),
                    vec![TileCell2D::new(0); 3],
                )
                .unwrap(),
            )
            .with_projection(TilemapProjection::Staggered)
            .with_stagger_axis(TilemapStaggerAxis::X),
    );
    let hex_tileset = loaded_tileset(UVec2::splat(16), vec![def_solid_wall()]);
    let hex = spawn_tilemap_in(
        &mut world,
        Tilemap2D::default()
            .with_tileset_handle(hex_tileset)
            .with_tile_data_handle(Handle::new(AssetId::new()))
            .with_cells(
                TileData2D::new(
                    RectInt::new(Vector2Int::new(-1, 0), Vector2Int::new(2, 2)),
                    vec![TileCell2D::new(0); 4],
                )
                .unwrap(),
            )
            .with_projection(TilemapProjection::Hexagonal)
            .with_stagger_axis(TilemapStaggerAxis::Y)
            .with_stagger_index(TilemapStaggerIndex::Odd)
            .with_hex_side_length(8),
    );

    generate_tilemap_2d_occluders_system(&mut world);

    let iso_kids = occluder_children(&world, iso);
    assert_eq!(
        iso_kids.len(),
        1,
        "2x2 isometric solid block merges to one parallelogram"
    );
    let iso_pos = world
        .get_component::<Transform2D>(iso_kids[0])
        .unwrap()
        .local_position();
    assert_vec2_eq(iso_pos.to_glam(), Vec2::new(0.0, -0.04), "iso merged centroid");
    assert_eq!(
        world.get_component::<ShadowCaster>(iso_kids[0]).unwrap().shape().len(),
        4
    );

    let stag_kids = occluder_children(&world, staggered);
    assert_eq!(stag_kids.len(), 3, "staggered cells do not merge");
    for kid in stag_kids {
        assert_eq!(world.get_component::<ShadowCaster>(kid).unwrap().shape().len(), 4);
    }

    let hex_kids = occluder_children(&world, hex);
    assert_eq!(hex_kids.len(), 4, "hexagonal cells do not merge");
    for kid in hex_kids {
        assert_eq!(world.get_component::<ShadowCaster>(kid).unwrap().shape().len(), 6);
    }
}

#[test]
fn editing_one_chunk_preserves_untouched_chunk_entity_ids_and_tint_keeps_all_ids() {
    let mut world = setup_world();
    let tileset = loaded_tileset(UVec2::splat(16), vec![def_solid_wall(), def_plain()]);
    let entity = spawn_tilemap(&mut world, vec![TileCell2D::new(0); 128], UVec2::new(128, 1), tileset);

    generate_tilemap_2d_occluders_system(&mut world);
    let before = children_by_chunk(&world, entity);
    assert_eq!(before.len(), 2);
    let c0 = TilemapCollisionChunk { x: 0, y: 0 };
    let c1 = TilemapCollisionChunk { x: 1, y: 0 };
    assert_eq!(before[&c0].len(), 1);
    assert_eq!(before[&c1].len(), 1);

    // Edit cell 63 (chunk 0) -> only chunk 0 regenerates.
    world
        .get_component_mut::<Tilemap2D>(entity)
        .unwrap()
        .set_tile(Vector2Int::new(63, 0), TileCell2D::new(1))
        .unwrap();
    generate_tilemap_2d_occluders_system(&mut world);
    let after_c0 = children_by_chunk(&world, entity);
    assert_eq!(after_c0[&c1], before[&c1], "untouched chunk 1 must keep entity IDs");
    assert!(after_c0[&c0].is_disjoint(&before[&c0]), "dirty chunk 0 must regenerate");

    // Edit cell 64 (chunk 1) -> only chunk 1 regenerates.
    world
        .get_component_mut::<Tilemap2D>(entity)
        .unwrap()
        .set_tile(Vector2Int::new(64, 0), TileCell2D::new(1))
        .unwrap();
    generate_tilemap_2d_occluders_system(&mut world);
    let after_c1 = children_by_chunk(&world, entity);
    assert_eq!(after_c1[&c0], after_c0[&c0], "untouched chunk 0 must keep entity IDs");
    assert!(
        after_c1[&c1].is_disjoint(&after_c0[&c1]),
        "dirty chunk 1 must regenerate"
    );

    // Tinting a cell does not dirty any chunk and keeps every occluder child ID.
    world
        .get_component_mut::<Tilemap2D>(entity)
        .unwrap()
        .set_tint(Vector2Int::new(0, 0), 3);
    generate_tilemap_2d_occluders_system(&mut world);
    let after_tint = children_by_chunk(&world, entity);
    assert_eq!(after_tint, after_c1, "tint edit must keep all occluder children");
}

#[test]
fn removing_disabling_deactivating_or_emptying_tilemap_despawns_occluder_children() {
    let mut world = setup_world();
    let tileset = loaded_tileset(UVec2::splat(16), vec![def_solid_wall()]);
    let entity = spawn_tilemap(&mut world, vec![TileCell2D::new(0); 4], UVec2::splat(2), tileset);

    generate_tilemap_2d_occluders_system(&mut world);
    assert_eq!(occluder_children(&world, entity).len(), 1);

    world.set_component_enabled::<Tilemap2D>(entity, false);
    generate_tilemap_2d_occluders_system(&mut world);
    assert!(occluder_children(&world, entity).is_empty());
    assert!(world.get_component::<TilemapOccluderState>(entity).is_none());

    world.set_component_enabled::<Tilemap2D>(entity, true);
    generate_tilemap_2d_occluders_system(&mut world);
    assert_eq!(occluder_children(&world, entity).len(), 1);

    world.set_active(entity, false);
    generate_tilemap_2d_occluders_system(&mut world);
    assert!(occluder_children(&world, entity).is_empty());

    world.set_active(entity, true);
    generate_tilemap_2d_occluders_system(&mut world);
    assert_eq!(occluder_children(&world, entity).len(), 1);

    world.remove_component::<Tilemap2D>(entity);
    generate_tilemap_2d_occluders_system(&mut world);
    assert!(occluder_children(&world, entity).is_empty());
    assert!(world.get_component::<TilemapOccluderState>(entity).is_none());
}

#[test]
fn cloned_tilemap_skips_occluder_children_and_builds_its_own() {
    let mut world = setup_world();
    let tileset = loaded_tileset(UVec2::splat(16), vec![def_solid_wall()]);
    let entity = spawn_tilemap(&mut world, vec![TileCell2D::new(0); 4], UVec2::splat(2), tileset);
    let decoration = world.spawn();
    world.add_component(decoration, Transform2D::default());
    world.set_parent(decoration, entity);

    generate_tilemap_2d_occluders_system(&mut world);
    let original_kids = occluder_children(&world, entity);
    assert_eq!(original_kids.len(), 1);

    let copy = world.clone_entity_recursive(entity, None).expect("clone tilemap");
    assert!(occluder_children(&world, copy).is_empty());
    assert!(world.get_component::<TilemapOccluderState>(copy).is_none());
    assert_eq!(world.collect_descendants(copy).len(), 1, "authored child stays");

    generate_tilemap_2d_occluders_system(&mut world);
    let copy_kids = occluder_children(&world, copy);
    assert_eq!(copy_kids.len(), 1);
    assert_ne!(copy_kids, original_kids);
    assert_eq!(
        world
            .get_component::<TilemapOccluderChild>(copy_kids[0])
            .unwrap()
            .tilemap,
        copy
    );
    assert_eq!(occluder_children(&world, entity), original_kids);
}

#[test]
fn dense_chunk_exceeding_edge_budget_share_warns_once_while_merged_solid_wall_stays_quiet() {
    let mut world = setup_world();
    let tileset = loaded_tileset(UVec2::splat(16), vec![def_solid_wall(), def_plain()]);

    // Solid 64x64 chunk merges to 1 quad (4 edges) -> zero warnings.
    let solid = spawn_tilemap(
        &mut world,
        vec![TileCell2D::new(0); 64 * 64],
        UVec2::splat(64),
        tileset.clone(),
    );
    let (_, solid_warnings) = capture_warnings(|| generate_tilemap_2d_occluders_system(&mut world));
    assert!(
        solid_warnings.is_empty(),
        "merged 64x64 wall must not warn: {solid_warnings:?}"
    );
    assert_eq!(occluder_children(&world, solid).len(), 1);

    // Checkerboard 16x16 inside one chunk = 128 disjoint 4-edge quads = 512 edges (> 256).
    let mut checker = Vec::with_capacity(16 * 16);
    for y in 0..16 {
        for x in 0..16 {
            checker.push(if (x + y) % 2 == 0 {
                TileCell2D::new(0)
            } else {
                TileCell2D::new(1)
            });
        }
    }
    spawn_tilemap(&mut world, checker, UVec2::splat(16), tileset);

    let (_, checker_warnings) = capture_warnings(|| generate_tilemap_2d_occluders_system(&mut world));
    assert_eq!(
        checker_warnings.len(),
        1,
        "checkerboard chunk exceeding edge share must warn once: {checker_warnings:?}"
    );
    assert!(
        checker_warnings[0].contains("512"),
        "warning must report emitted edge count: {:?}",
        checker_warnings[0]
    );

    // Idle rerun must not warn again.
    let (_, idle_warnings) = capture_warnings(|| generate_tilemap_2d_occluders_system(&mut world));
    assert!(
        idle_warnings.is_empty(),
        "unchanged chunk must not warn again: {idle_warnings:?}"
    );
}

#[test]
fn plugin_pre_render_order_hydrates_generates_propagates_and_prepares_shadows_in_frame_one() {
    for tilemap_first in [true, false] {
        let mut app = App::new();
        app.add_resource(PixelsPerUnit::new(1.0));
        if tilemap_first {
            app.add_plugin(TilemapPlugin2D);
            app.add_plugin(NodePlugin);
            app.add_plugin(LightPlugin2D);
        } else {
            app.add_plugin(LightPlugin2D);
            app.add_plugin(NodePlugin);
            app.add_plugin(TilemapPlugin2D);
        }

        let tileset = loaded_tileset(UVec2::splat(4), vec![def_solid_wall()]);
        let tile_data = Handle::<TileData2D>::new(AssetId::new());
        acacia_loader::engine::handle_set_loading(&tile_data);
        acacia_loader::engine::handle_set_loaded(
            &tile_data,
            TileData2D::new(
                RectInt::new(Vector2Int::ZERO, Vector2Int::new(1, 2)),
                vec![TileCell2D::new(0); 2],
            )
            .unwrap(),
        );

        let tilemap_entity = app.world.spawn();
        app.world.add_component(
            tilemap_entity,
            Tilemap2D::default()
                .with_tileset_handle(tileset)
                .with_tile_data_handle(tile_data),
        );
        app.world.add_component(
            tilemap_entity,
            Transform2D::identity().with_local_position(Vector2::new(10.0, 20.0)),
        );

        let light = app.world.spawn();
        app.world
            .add_component(light, PointLight2D::default().with_range(30.0).unwrap());
        app.world.add_component(
            light,
            Transform2D::identity().with_local_position(Vector2::new(4.0, 24.0)),
        );

        app.run_frame(FrameExecution::UpdateAndRender);

        let prepared = app.world.resource::<ShadowPreparedFrame>();
        assert_eq!(
            prepared.light_entities,
            vec![light],
            "tilemap_first={tilemap_first}: light must receive a shadow slot on frame 1"
        );
        assert_eq!(
            prepared.edges.len(),
            4,
            "tilemap_first={tilemap_first}: 1x2 merged wall must emit 4 world-space shadow edges on frame 1"
        );
        // Tilemap at (10, 20), 1x2 cells of 4x4 at ppu=1 -> world rect [10, 14] x [20, 28].
        let xs: Vec<f32> = prepared.edges.iter().map(|e| e.start().x).collect();
        let ys: Vec<f32> = prepared.edges.iter().map(|e| e.start().y).collect();
        let min_x = xs.iter().copied().fold(f32::INFINITY, f32::min);
        let max_x = xs.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let min_y = ys.iter().copied().fold(f32::INFINITY, f32::min);
        let max_y = ys.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        assert_vec2_eq(Vec2::new(min_x, min_y), Vec2::new(10.0, 20.0), "world min corner");
        assert_vec2_eq(Vec2::new(max_x, max_y), Vec2::new(14.0, 28.0), "world max corner");
    }
}

#[test]
fn shifted_bounds_idempotence_and_dependency_rebuilds_keep_occluders_accurate() {
    let mut world = setup_world();
    let tileset = loaded_tileset(UVec2::splat(16), vec![def_solid_wall()]);
    let entity = spawn_tilemap_in(
        &mut world,
        Tilemap2D::default()
            .with_tileset_handle(tileset.clone())
            .with_tile_data_handle(Handle::new(AssetId::new()))
            .with_cells(
                TileData2D::new(
                    RectInt::new(Vector2Int::new(-3, 2), Vector2Int::ONE),
                    vec![TileCell2D::new(0)],
                )
                .unwrap(),
            ),
    );

    generate_tilemap_2d_occluders_system(&mut world);
    let kids = occluder_children(&world, entity);
    assert_eq!(kids.len(), 1);
    assert_vec2_eq(
        world
            .get_component::<Transform2D>(kids[0])
            .unwrap()
            .local_position()
            .to_glam(),
        Vec2::new(-2.5 * 0.16, 2.5 * 0.16),
        "shifted orthogonal cell center",
    );

    // Idempotent rerun preserves entity IDs.
    generate_tilemap_2d_occluders_system(&mut world);
    assert_eq!(occluder_children(&world, entity), kids);

    // PixelsPerUnit change replaces occluders with rescaled geometry.
    world.insert_resource(PixelsPerUnit::new(16.0));
    generate_tilemap_2d_occluders_system(&mut world);
    let rescaled = occluder_children(&world, entity);
    assert_ne!(rescaled, kids);
    assert_vec2_eq(
        world
            .get_component::<Transform2D>(rescaled[0])
            .unwrap()
            .local_position()
            .to_glam(),
        Vec2::new(-2.5, 2.5),
        "rescaled center at 16 ppu",
    );

    // Emptying bounds clears generated occluders and state.
    world
        .get_component_mut::<Tilemap2D>(entity)
        .unwrap()
        .resize_bounds(RectInt::default())
        .unwrap();
    generate_tilemap_2d_occluders_system(&mut world);
    assert!(occluder_children(&world, entity).is_empty());
    assert!(world.get_component::<TilemapOccluderState>(entity).is_none());

    // Restoring a tile then switching to an unloaded tileset clears occluders.
    world
        .get_component_mut::<Tilemap2D>(entity)
        .unwrap()
        .set_tile(Vector2Int::ZERO, TileCell2D::new(0))
        .unwrap();
    generate_tilemap_2d_occluders_system(&mut world);
    assert_eq!(occluder_children(&world, entity).len(), 1);
    world
        .get_component_mut::<Tilemap2D>(entity)
        .unwrap()
        .set_tileset_handle(Handle::new(AssetId::new()));
    generate_tilemap_2d_occluders_system(&mut world);
    assert!(occluder_children(&world, entity).is_empty());
    assert!(world.get_component::<TilemapOccluderState>(entity).is_none());
}
