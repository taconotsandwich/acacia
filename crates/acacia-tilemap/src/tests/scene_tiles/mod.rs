use crate::engine::tilemap2d::Tilemap2DHandles;
use acacia_core::engine::{ToGlam, ToScript};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use acacia_app::{App, FrameExecution};
use acacia_core::{
    Asset, AssetId, AssetRef, ComponentTypeId, Entity, PackCompression, Rect, RectInt, Vector2, Vector2Int,
};
use acacia_ecs::ChangeReader;
use acacia_ecs::hierarchy::Parent;
use acacia_ecs::transform2d::{Transform2D, WorldTransform2D};
use acacia_ecs::world::World;
use acacia_loader::{AssetError, AssetProvider, AssetServer, Catalog, CatalogEntry, GroupDescriptor, GroupId, Handle};
use acacia_node::{NodeAsset, NodeComponentRegistry, NodeFile, NodeInstanceSource, NodePlugin};
use acacia_render2d::{PixelsPerUnit, TextureAtlas};
use glam::{IVec2, UVec2, Vec2};

use super::{TilemapSceneTileChild2D, TilemapSceneTileState2D, sync_tilemap_2d_scene_tiles_system};
use crate::{TileCell2D, TileData2D, TileDef2D, Tilemap2D, TilemapPlugin2D, Tileset2D};

#[cfg(feature = "render")]
mod refusals;

const PPU: f32 = 16.0;

fn app() -> App {
    let mut app = App::new();
    app.add_resource(PixelsPerUnit::new(PPU));
    app.add_plugin(NodePlugin);
    app.add_plugin(TilemapPlugin2D);
    app
}

/// A node file of 2D nodes: `roots` roots, the first with one child.
fn scene_file(roots: usize) -> NodeFile {
    let mut text = format!(
        "[node_file]\nid = \"00000000-0000-0000-0000-0000000000a1\"\nname = \"Door\"\nformat_version = {}\n",
        acacia_node::NODE_FILE_FORMAT
    );
    for root in 0..roots {
        text.push_str(&format!(
            "\n[[node]]\nid = \"00000000-0000-0000-0000-0000000001{root:02x}\"\nname = \"Root\"\ndimension = \"2d\"\n\n\
             [node.transform_2d]\nposition = [3.0, 4.0]\nrotation = 0.0\nscale = [1.0, 1.0]\n"
        ));
    }
    text.push_str(
        "\n[[node]]\nid = \"00000000-0000-0000-0000-000000000200\"\nname = \"Knob\"\n\
         parent = \"00000000-0000-0000-0000-000000000100\"\ndimension = \"2d\"\n\n\
         [node.transform_2d]\nposition = [1.0, 0.0]\nrotation = 0.0\nscale = [1.0, 1.0]\n",
    );
    acacia_node::parse_node_file(&text).expect("scene file")
}

/// Put `file` into the asset server as a loaded node asset.
fn stage_scene(app: &mut App, file: &NodeFile) -> AssetId {
    let id = AssetId::new();
    let bytes = acacia_node::binary::write::write_binary(file).expect("packed scene");
    let handle = app
        .world
        .resource::<AssetServer>()
        .load_from_bytes::<NodeAsset>(id, &bytes);
    assert!(handle.get().is_some(), "staged scene must be loaded");
    id
}

fn plain_tile() -> TileDef2D {
    TileDef2D::from_rect(Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)))
}

fn scene_tile(scene: AssetId) -> TileDef2D {
    let mut def = plain_tile();
    def.scene = Some(AssetRef::new(scene));
    def
}

fn loaded_tileset(defs: Vec<TileDef2D>) -> Handle<Tileset2D> {
    let handle = Handle::<Tileset2D>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(
        &handle,
        crate::engine::tilemap2d::new_tileset_2d(Handle::<TextureAtlas>::new(AssetId::new()), UVec2::splat(16), defs),
    );
    handle
}

fn spawn_tilemap(world: &mut World, tileset: Handle<Tileset2D>, size: IVec2, tiles: Vec<TileCell2D>) -> Entity {
    let tilemap = Tilemap2D::default()
        .with_tileset_handle(tileset)
        .with_tile_data_handle(Handle::new(AssetId::new()))
        .with_cells(
            TileData2D::new(RectInt::new(Vector2Int::ZERO, size.to_script()), tiles).expect("one cell per bounds cell"),
        );
    let entity = acacia_node::create_node(world, acacia_node::NodeDimension::D2);
    world.add_component(entity, tilemap);
    entity
}

fn instance_at(world: &World, tilemap: Entity, cell: IVec2) -> Option<Entity> {
    world
        .get_component::<Tilemap2D>(tilemap)
        .expect("tilemap")
        .instance_at(cell.to_script())
}

/// Every scene-tile root in the world that stands for a cell of `tilemap`.
fn instance_roots(world: &World, tilemap: Entity) -> Vec<Entity> {
    let mut roots: Vec<Entity> = world
        .collect_descendants(tilemap)
        .into_iter()
        .filter(|child| {
            world
                .get_component::<TilemapSceneTileChild2D>(*child)
                .is_some_and(|marker| marker.tilemap == tilemap)
        })
        .collect();
    roots.sort_unstable();
    roots
}

fn set_tile(world: &mut World, tilemap: Entity, cell: IVec2, tile: TileCell2D) {
    world
        .get_component_mut::<Tilemap2D>(tilemap)
        .expect("tilemap")
        .set_tile(cell.to_script(), tile)
        .expect("tile set");
}

fn local(world: &World, entity: Entity) -> Transform2D {
    *world.get_component::<Transform2D>(entity).expect("Transform2D")
}

#[test]
fn a_scene_tile_spawns_one_instance_at_its_cell_centre_and_a_second_sync_adds_none() {
    let mut app = app();
    let scene = stage_scene(&mut app, &scene_file(1));
    let tileset = loaded_tileset(vec![scene_tile(scene), plain_tile()]);
    let tilemap = spawn_tilemap(
        &mut app.world,
        tileset.clone(),
        IVec2::new(3, 1),
        vec![TileCell2D::EMPTY, TileCell2D::new(1), TileCell2D::new(0)],
    );
    assert_eq!(instance_at(&app.world, tilemap, IVec2::new(2, 0)), None);

    sync_tilemap_2d_scene_tiles_system(&mut app.world);

    let cell = IVec2::new(2, 0);
    let root = instance_at(&app.world, tilemap, cell).expect("the scene tile's instance");
    assert_eq!(instance_at(&app.world, tilemap, IVec2::new(0, 0)), None);
    assert_eq!(instance_at(&app.world, tilemap, IVec2::new(1, 0)), None);
    assert_eq!(instance_at(&app.world, tilemap, IVec2::new(9, 9)), None);
    assert_eq!(instance_roots(&app.world, tilemap), vec![root]);
    assert_eq!(
        app.world.get_component::<Parent>(root).map(|parent| parent.0),
        Some(tilemap)
    );
    assert_eq!(
        *app.world.get_component::<TilemapSceneTileChild2D>(root).unwrap(),
        TilemapSceneTileChild2D { tilemap, cell }
    );
    assert_eq!(
        app.world.get_component::<NodeInstanceSource>(root).unwrap().asset_id,
        Some(scene)
    );
    let centre = app.world.get_component::<Tilemap2D>(tilemap).unwrap().tile_to_local(
        cell.to_script(),
        &tileset.get().unwrap(),
        PPU,
    );
    assert_eq!(centre, Vector2::new(2.5, 0.5));
    let placed = local(&app.world, root);
    assert_eq!(placed.local_position(), centre);
    assert_eq!(placed.local_rotation(), 0.0);
    assert_eq!(placed.local_scale(), Vector2::ONE);
    assert_eq!(app.world.collect_descendants(tilemap).len(), 2, "root and its child");

    sync_tilemap_2d_scene_tiles_system(&mut app.world);

    assert_eq!(instance_at(&app.world, tilemap, cell), Some(root));
    assert_eq!(app.world.collect_descendants(tilemap).len(), 2);
}

#[test]
fn an_instance_is_turned_and_mirrored_as_its_cell_s_flips_turn_the_tile_s_shapes() {
    let mut app = app();
    let scene = stage_scene(&mut app, &scene_file(1));
    let tileset = loaded_tileset(vec![scene_tile(scene)]);
    let mut cells = Vec::new();
    for bits in 0..8u32 {
        cells.push(TileCell2D::transformed(0, bits & 1 != 0, bits & 2 != 0, bits & 4 != 0));
    }
    let tilemap = spawn_tilemap(&mut app.world, tileset, IVec2::new(8, 1), cells.clone());

    sync_tilemap_2d_scene_tiles_system(&mut app.world);

    for (x, cell) in cells.into_iter().enumerate() {
        let root = instance_at(&app.world, tilemap, IVec2::new(x as i32, 0)).expect("instance");
        let placed = local(&app.world, root);
        for point in [Vec2::new(0.25, 0.0), Vec2::new(0.0, 0.5), Vec2::new(-0.125, 0.375)] {
            let Vector2 { x: tx, y: ty } = cell.transform_point(Vector2::new(point.x + 0.5, point.y + 0.5));
            let expected = Vec2::new(tx - 0.5, ty - 0.5);
            let got = placed.to_matrix().to_glam().transform_vector2(point);
            assert!(
                got.abs_diff_eq(expected, 1e-5),
                "cell {x}: {point} gave {got}, expected {expected}"
            );
        }
    }
}

#[test]
fn a_changed_or_erased_tile_loses_its_instance_in_the_same_sync_and_the_same_tile_keeps_it() {
    let mut app = app();
    let scene = stage_scene(&mut app, &scene_file(1));
    let other_scene = stage_scene(&mut app, &scene_file(1));
    let tileset = loaded_tileset(vec![scene_tile(scene), plain_tile(), scene_tile(other_scene)]);
    let tilemap = spawn_tilemap(&mut app.world, tileset, IVec2::new(3, 1), vec![TileCell2D::new(0); 3]);
    sync_tilemap_2d_scene_tiles_system(&mut app.world);
    let cells = [IVec2::new(0, 0), IVec2::new(1, 0), IVec2::new(2, 0)];
    let first = cells.map(|cell| instance_at(&app.world, tilemap, cell).expect("instance"));

    set_tile(&mut app.world, tilemap, cells[0], TileCell2D::new(0).with_tint(3));
    set_tile(&mut app.world, tilemap, cells[1], TileCell2D::new(1));
    set_tile(&mut app.world, tilemap, cells[2], TileCell2D::EMPTY);
    sync_tilemap_2d_scene_tiles_system(&mut app.world);

    assert_eq!(
        instance_at(&app.world, tilemap, cells[0]),
        Some(first[0]),
        "same tile keeps it"
    );
    assert!(app.world.is_alive(first[0]));
    assert_eq!(instance_at(&app.world, tilemap, cells[1]), None);
    assert_eq!(instance_at(&app.world, tilemap, cells[2]), None);
    assert!(!app.world.is_alive(first[1]), "a changed tile removes its instance");
    assert!(!app.world.is_alive(first[2]), "an erased tile removes its instance");
    assert_eq!(instance_roots(&app.world, tilemap), vec![first[0]]);

    set_tile(&mut app.world, tilemap, cells[0], TileCell2D::new(2));
    set_tile(
        &mut app.world,
        tilemap,
        cells[1],
        TileCell2D::transformed(0, true, false, false),
    );
    sync_tilemap_2d_scene_tiles_system(&mut app.world);

    assert!(!app.world.is_alive(first[0]), "another scene replaces the instance");
    let replaced = instance_at(&app.world, tilemap, cells[0]).expect("the other scene's instance");
    assert_eq!(
        app.world
            .get_component::<NodeInstanceSource>(replaced)
            .unwrap()
            .asset_id,
        Some(other_scene)
    );
    let flipped = instance_at(&app.world, tilemap, cells[1]).expect("instance of the flipped tile");
    set_tile(&mut app.world, tilemap, cells[1], TileCell2D::new(0));
    sync_tilemap_2d_scene_tiles_system(&mut app.world);
    assert!(!app.world.is_alive(flipped), "a changed flip replaces the instance");
    assert!(instance_at(&app.world, tilemap, cells[1]).is_some());
    assert_eq!(instance_roots(&app.world, tilemap).len(), 2);
}

#[test]
fn shrinking_the_bounds_removes_the_instances_outside_and_keeps_the_ones_inside() {
    let mut app = app();
    let scene = stage_scene(&mut app, &scene_file(1));
    let tileset = loaded_tileset(vec![scene_tile(scene)]);
    let tilemap = spawn_tilemap(&mut app.world, tileset, IVec2::new(2, 1), vec![TileCell2D::new(0); 2]);
    sync_tilemap_2d_scene_tiles_system(&mut app.world);
    let kept = instance_at(&app.world, tilemap, IVec2::new(0, 0)).unwrap();
    let dropped = instance_at(&app.world, tilemap, IVec2::new(1, 0)).unwrap();

    app.world
        .get_component_mut::<Tilemap2D>(tilemap)
        .unwrap()
        .resize_bounds(RectInt::new(Vector2Int::ZERO, Vector2Int::ONE))
        .unwrap();
    sync_tilemap_2d_scene_tiles_system(&mut app.world);

    assert_eq!(instance_at(&app.world, tilemap, IVec2::new(0, 0)), Some(kept));
    assert_eq!(instance_at(&app.world, tilemap, IVec2::new(1, 0)), None);
    assert!(!app.world.is_alive(dropped));
    assert_eq!(instance_roots(&app.world, tilemap), vec![kept]);
}

fn tilemap_written(world: &World, entity: Entity, reader: &mut ChangeReader) -> bool {
    let read = world.change_read(reader);
    reader.advance_to(read.through());
    [
        ComponentTypeId::of::<Tilemap2D>(),
        ComponentTypeId::of::<TilemapSceneTileState2D>(),
    ]
    .into_iter()
    .any(|component| {
        world
            .component_change_by_id(entity, component, read)
            .is_some_and(|change| change.added || change.changed)
    })
}

#[test]
fn an_idle_frame_of_a_large_map_spawns_nothing_and_writes_nothing_and_an_edit_touches_one_cell() {
    let mut app = app();
    let scene = stage_scene(&mut app, &scene_file(1));
    let tileset = loaded_tileset(vec![scene_tile(scene), plain_tile()]);
    let size = IVec2::splat(256);
    let mut tiles = vec![TileCell2D::new(1); 256 * 256];
    for y in (0..256).step_by(32) {
        for x in (0..256).step_by(32) {
            tiles[y * 256 + x] = TileCell2D::new(0);
        }
    }
    let tilemap = spawn_tilemap(&mut app.world, tileset, size, tiles);
    sync_tilemap_2d_scene_tiles_system(&mut app.world);
    let roots = instance_roots(&app.world, tilemap);
    assert_eq!(roots.len(), 64);
    let entities = app.world.alive_count();

    let mut reader = ChangeReader::from_cursor(app.world.change_cursor());
    sync_tilemap_2d_scene_tiles_system(&mut app.world);
    sync_tilemap_2d_scene_tiles_system(&mut app.world);

    assert!(
        !tilemap_written(&app.world, tilemap, &mut reader),
        "an idle sync must not write the tilemap or its state"
    );
    assert_eq!(app.world.alive_count(), entities);
    assert_eq!(instance_roots(&app.world, tilemap), roots);

    set_tile(&mut app.world, tilemap, IVec2::new(5, 5), TileCell2D::new(0));
    sync_tilemap_2d_scene_tiles_system(&mut app.world);

    let added = instance_at(&app.world, tilemap, IVec2::new(5, 5)).expect("the edited cell's instance");
    let mut expected = roots.clone();
    expected.push(added);
    expected.sort_unstable();
    assert_eq!(
        instance_roots(&app.world, tilemap),
        expected,
        "every other cell keeps its instance"
    );
    assert_eq!(app.world.alive_count(), entities + 2);
}

#[test]
fn a_destroyed_instance_reads_as_none_and_is_not_spawned_again_until_its_tile_changes() {
    let mut app = app();
    let scene = stage_scene(&mut app, &scene_file(1));
    let tileset = loaded_tileset(vec![scene_tile(scene)]);
    let tilemap = spawn_tilemap(&mut app.world, tileset, IVec2::new(2, 1), vec![TileCell2D::new(0); 2]);
    sync_tilemap_2d_scene_tiles_system(&mut app.world);
    let cell = IVec2::new(0, 0);
    let root = instance_at(&app.world, tilemap, cell).unwrap();
    let neighbour = instance_at(&app.world, tilemap, IVec2::new(1, 0)).unwrap();

    app.world.despawn_recursive(root);
    sync_tilemap_2d_scene_tiles_system(&mut app.world);

    assert_eq!(instance_at(&app.world, tilemap, cell), None);
    assert_eq!(
        instance_roots(&app.world, tilemap),
        vec![neighbour],
        "no instance comes back"
    );

    set_tile(
        &mut app.world,
        tilemap,
        IVec2::new(1, 0),
        TileCell2D::new(0).with_tint(1),
    );
    sync_tilemap_2d_scene_tiles_system(&mut app.world);
    assert_eq!(
        instance_at(&app.world, tilemap, cell),
        None,
        "an edit elsewhere brings nothing back"
    );

    set_tile(
        &mut app.world,
        tilemap,
        cell,
        TileCell2D::transformed(0, false, true, false),
    );
    sync_tilemap_2d_scene_tiles_system(&mut app.world);
    assert!(
        instance_at(&app.world, tilemap, cell).is_some(),
        "a changed tile spawns again"
    );
}

#[test]
fn a_cloned_tilemap_spawns_its_own_instances_and_leaves_the_source_s_alone() {
    let mut app = app();
    let scene = stage_scene(&mut app, &scene_file(1));
    let tileset = loaded_tileset(vec![scene_tile(scene)]);
    let tilemap = spawn_tilemap(&mut app.world, tileset, IVec2::ONE, vec![TileCell2D::new(0)]);
    sync_tilemap_2d_scene_tiles_system(&mut app.world);
    let root = instance_at(&app.world, tilemap, IVec2::ZERO).unwrap();

    let copy = app.world.clone_entity_recursive(tilemap, None).expect("clone");
    assert_eq!(instance_at(&app.world, copy, IVec2::ZERO), None);
    assert!(
        app.world.collect_descendants(copy).is_empty(),
        "the copy takes no instance along"
    );
    sync_tilemap_2d_scene_tiles_system(&mut app.world);

    let copied = instance_at(&app.world, copy, IVec2::ZERO).expect("the copy's own instance");
    assert_ne!(copied, root);
    assert_eq!(instance_at(&app.world, tilemap, IVec2::ZERO), Some(root));
    assert_eq!(instance_roots(&app.world, tilemap), vec![root]);
    assert_eq!(instance_roots(&app.world, copy), vec![copied]);
}

#[test]
fn a_saved_and_loaded_map_holds_no_instance_twice() {
    let mut app = app();
    let scene = stage_scene(&mut app, &scene_file(1));
    let tileset = loaded_tileset(vec![scene_tile(scene)]);
    let tilemap = spawn_tilemap(&mut app.world, tileset, IVec2::new(2, 1), vec![TileCell2D::new(0); 2]);
    let tilemap_id = app.world.assign_id(tilemap);
    sync_tilemap_2d_scene_tiles_system(&mut app.world);
    let mut entities = vec![tilemap];
    entities.extend(app.world.collect_descendants(tilemap));
    assert_eq!(entities.len(), 5);

    let file = {
        let registry = app.world.resource::<NodeComponentRegistry>();
        acacia_node::save_node(&app.world, &registry, AssetId::new().value(), "Map", &entities).expect("saved map")
    };
    assert_eq!(
        file.nodes.iter().map(|node| node.id).collect::<Vec<_>>(),
        vec![tilemap_id],
        "the save holds the tilemap and none of its instances"
    );

    app.world.despawn_recursive(tilemap);
    let loaded = acacia_node::load_node_file_into_world(&mut app.world, &file).expect("loaded map");
    sync_tilemap_2d_scene_tiles_system(&mut app.world);
    sync_tilemap_2d_scene_tiles_system(&mut app.world);

    assert_eq!(loaded.all_entities.len(), 1);
    let mut markers = 0;
    app.world
        .query_each::<&TilemapSceneTileChild2D, acacia_ecs::IncludeInactive, ()>(|_| markers += 1);
    assert!(markers <= 2, "a load must not double the instances, found {markers}");
}

#[test]
fn removing_the_tilemap_component_removes_its_instances_and_state() {
    let mut app = app();
    let scene = stage_scene(&mut app, &scene_file(1));
    let tileset = loaded_tileset(vec![scene_tile(scene)]);
    let tilemap = spawn_tilemap(&mut app.world, tileset, IVec2::ONE, vec![TileCell2D::new(0)]);
    let own_child = app.world.spawn();
    app.world.set_parent(own_child, tilemap);
    sync_tilemap_2d_scene_tiles_system(&mut app.world);
    let root = instance_at(&app.world, tilemap, IVec2::ZERO).unwrap();
    assert!(app.world.get_component::<TilemapSceneTileState2D>(tilemap).is_some());

    app.world.remove_component::<Tilemap2D>(tilemap);
    sync_tilemap_2d_scene_tiles_system(&mut app.world);

    assert!(!app.world.is_alive(root));
    assert!(app.world.is_alive(own_child), "children the tilemap did not spawn stay");
    assert!(app.world.get_component::<TilemapSceneTileState2D>(tilemap).is_none());
}

#[test]
fn a_changed_layout_spawns_every_instance_again_at_its_new_place() {
    let mut app = app();
    let scene = stage_scene(&mut app, &scene_file(1));
    let tileset = loaded_tileset(vec![scene_tile(scene)]);
    let tilemap = spawn_tilemap(&mut app.world, tileset, IVec2::new(2, 1), vec![TileCell2D::new(0); 2]);
    sync_tilemap_2d_scene_tiles_system(&mut app.world);
    let cell = IVec2::new(1, 0);
    let before = instance_at(&app.world, tilemap, cell).unwrap();
    assert_eq!(local(&app.world, before).local_position(), Vector2::new(1.5, 0.5));

    *app.world.resource_mut::<PixelsPerUnit>() = PixelsPerUnit::new(8.0);
    sync_tilemap_2d_scene_tiles_system(&mut app.world);

    let after = instance_at(&app.world, tilemap, cell).expect("instance at the new scale");
    assert!(!app.world.is_alive(before));
    assert_eq!(local(&app.world, after).local_position(), Vector2::new(3.0, 1.0));
    assert_eq!(instance_roots(&app.world, tilemap).len(), 2);
}

#[test]
fn a_tilemap_whose_tileset_has_not_loaded_spawns_once_it_has() {
    let mut app = app();
    let scene = stage_scene(&mut app, &scene_file(1));
    let tileset = Handle::<Tileset2D>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&tileset);
    let tilemap = spawn_tilemap(&mut app.world, tileset.clone(), IVec2::ONE, vec![TileCell2D::new(0)]);

    sync_tilemap_2d_scene_tiles_system(&mut app.world);
    assert_eq!(instance_at(&app.world, tilemap, IVec2::ZERO), None);
    assert!(app.world.get_component::<TilemapSceneTileState2D>(tilemap).is_none());

    acacia_loader::engine::handle_set_loaded(
        &tileset,
        crate::engine::tilemap2d::new_tileset_2d(
            Handle::<TextureAtlas>::new(AssetId::new()),
            UVec2::splat(16),
            vec![scene_tile(scene)],
        ),
    );
    sync_tilemap_2d_scene_tiles_system(&mut app.world);
    assert!(instance_at(&app.world, tilemap, IVec2::ZERO).is_some());
}

#[test]
fn the_plugin_gives_a_new_instance_its_world_transform_in_the_frame_it_spawns() {
    let mut app = app();
    let scene = stage_scene(&mut app, &scene_file(1));
    let tileset = loaded_tileset(vec![scene_tile(scene)]);
    let tilemap = spawn_tilemap(&mut app.world, tileset, IVec2::new(2, 1), vec![TileCell2D::new(0); 2]);
    app.world.add_component(
        tilemap,
        Transform2D::identity().with_local_position(Vector2::new(10.0, 20.0)),
    );

    app.run_frame(FrameExecution::UpdateAndRender);

    let root = instance_at(&app.world, tilemap, IVec2::new(1, 0)).expect("spawned in the first frame");
    let world_transform = app
        .world
        .get_component::<WorldTransform2D>(root)
        .expect("WorldTransform2D");
    assert_eq!(world_transform.position(), Vector2::new(11.5, 20.5));
}

struct SingleCatalog {
    group: GroupDescriptor,
    entry: CatalogEntry,
}

impl Catalog for SingleCatalog {
    fn resolve_id(&self, id: AssetId) -> Option<&CatalogEntry> {
        (self.entry.asset_id == id).then_some(&self.entry)
    }
    fn resolve_key(&self, key: &str) -> Option<&CatalogEntry> {
        self.entry.keys.iter().any(|k| k == key).then_some(&self.entry)
    }
    fn resolve_label(&self, _: &str) -> Vec<&CatalogEntry> {
        Vec::new()
    }
    fn group_descriptor(&self, id: GroupId) -> Option<&GroupDescriptor> {
        (self.group.id == id).then_some(&self.group)
    }
    fn all_entries(&self) -> &[CatalogEntry] {
        std::slice::from_ref(&self.entry)
    }
}

type Gate = Arc<(Mutex<bool>, Condvar)>;

struct GatedProvider {
    id: AssetId,
    bytes: Vec<u8>,
    gate: Gate,
}

impl AssetProvider for GatedProvider {
    fn can_serve(&self, _: &GroupDescriptor, entry: &CatalogEntry) -> bool {
        entry.asset_id == self.id
    }
    fn fetch(&self, _: &GroupDescriptor, _: &CatalogEntry) -> Result<Vec<u8>, AssetError> {
        let (lock, cvar) = &*self.gate;
        let mut open = lock.lock().unwrap();
        while !*open {
            open = cvar.wait(open).unwrap();
        }
        Ok(self.bytes.clone())
    }
}

struct OpenGateOnDrop(Gate);

impl Drop for OpenGateOnDrop {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.0;
        if let Ok(mut open) = lock.lock() {
            *open = true;
            cvar.notify_all();
        }
    }
}

#[test]
fn a_scene_that_is_still_loading_spawns_when_it_arrives_without_an_edit() {
    let mut app = app();
    let scene = AssetId::new();
    let bytes = acacia_node::binary::write::write_binary(&scene_file(1)).unwrap();
    let gate: Gate = Arc::new((Mutex::new(false), Condvar::new()));
    let _open_gate = OpenGateOnDrop(Arc::clone(&gate));
    {
        let mut server = app.world.resource_mut::<AssetServer>();
        server.add_catalog(SingleCatalog {
            group: GroupDescriptor {
                id: GroupId(1),
                file: "scenes.pack".to_owned(),
                compression: PackCompression::None,
                always_loaded: false,
            },
            entry: CatalogEntry {
                asset_id: scene,
                type_name: NodeAsset::TYPE_NAME.to_owned(),
                content_group: GroupId(1),
                offset: 0,
                compressed_size: bytes.len() as u32,
                uncompressed_size: bytes.len() as u32,
                dependencies: Vec::new(),
                keys: vec!["scenes/door.acacia".to_owned()],
                labels: Vec::new(),
            },
        });
        server.add_provider(GatedProvider {
            id: scene,
            bytes,
            gate: Arc::clone(&gate),
        });
    }
    let tileset = loaded_tileset(vec![scene_tile(scene)]);
    let tilemap = spawn_tilemap(&mut app.world, tileset, IVec2::ONE, vec![TileCell2D::new(0)]);

    for _ in 0..3 {
        sync_tilemap_2d_scene_tiles_system(&mut app.world);
        assert_eq!(instance_at(&app.world, tilemap, IVec2::ZERO), None);
        assert!(app.world.collect_descendants(tilemap).is_empty());
    }

    {
        let (lock, cvar) = &*gate;
        *lock.lock().unwrap() = true;
        cvar.notify_all();
    }
    let pending = app
        .world
        .resource::<AssetServer>()
        .get_handle::<NodeAsset>(scene)
        .expect("the sync asked for the scene");
    let deadline = Instant::now() + Duration::from_secs(5);
    while pending.get().is_none() {
        assert!(Instant::now() < deadline, "gated scene load timed out");
        std::thread::sleep(Duration::from_millis(2));
    }
    sync_tilemap_2d_scene_tiles_system(&mut app.world);

    assert!(instance_at(&app.world, tilemap, IVec2::ZERO).is_some());
    assert_eq!(instance_roots(&app.world, tilemap).len(), 1);
}
