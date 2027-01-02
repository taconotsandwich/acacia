use crate::engine::Tilemap3DHandles;
use acacia_core::engine::{ToGlam, ToScript};
use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use acacia_app::{App, FrameExecution};
use acacia_core::{Asset, AssetId, AssetRef, BoundsInt, ComponentTypeId, Entity, PackCompression, Vector3, Vector3Int};
use acacia_ecs::ChangeReader;
use acacia_ecs::hierarchy::Parent;
use acacia_ecs::transform3d::{Transform3D, WorldTransform3D};
use acacia_ecs::world::World;
use acacia_loader::{AssetError, AssetProvider, AssetServer, Catalog, CatalogEntry, GroupDescriptor, GroupId, Handle};
use acacia_node::{NodeAsset, NodeComponentRegistry, NodeFile, NodeInstanceSource, NodePlugin};
use glam::{IVec3, Quat, Vec3};

use crate::{
    CellOrientation, TileCell3D, TileCollision3D, TileDef3D, TileNavigationSource3D, Tilemap3D, TilemapPlugin3D,
    TilemapSceneTileChild3D, TilemapSceneTileState3D, Tileset3D, sync_tilemap_3d_scene_tiles_system,
};

fn app() -> App {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(TilemapPlugin3D);
    app
}

/// A node file of 3D nodes: `roots` roots, the first with one child.
fn scene_file(roots: usize) -> NodeFile {
    let mut text = format!(
        "[node_file]\nid = \"00000000-0000-0000-0000-0000000000a1\"\nname = \"Door\"\nformat_version = {}\n",
        acacia_node::NODE_FILE_FORMAT
    );
    for root in 0..roots {
        text.push_str(&format!(
            "\n[[node]]\nid = \"00000000-0000-0000-0000-0000000001{root:02x}\"\nname = \"Root\"\ndimension = \"3d\"\n\n\
             [node.transform_3d]\nposition = [3.0, 4.0, 5.0]\nrotation = [0.0, 0.0, 0.0, 1.0]\n\
             scale = [1.0, 1.0, 1.0]\n"
        ));
    }
    text.push_str(
        "\n[[node]]\nid = \"00000000-0000-0000-0000-000000000200\"\nname = \"Knob\"\n\
         parent = \"00000000-0000-0000-0000-000000000100\"\ndimension = \"3d\"\n\n\
         [node.transform_3d]\nposition = [1.0, 0.0, 0.0]\nrotation = [0.0, 0.0, 0.0, 1.0]\nscale = [1.0, 1.0, 1.0]\n",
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

/// A tile without parts; `scene` makes it a scene tile.
fn tile(id: u32, scene: Option<AssetId>) -> TileDef3D {
    TileDef3D {
        id,
        name: String::new(),
        preview: AssetId::NIL,
        parts: Vec::new(),
        collision: TileCollision3D::None,
        navigation: TileNavigationSource3D::None,
        navigation_area: None,
        shadow_casting_mode: acacia_core::ShadowCastingMode::On,
        properties: HashMap::new(),
        auto_tile: None,
        scene: scene.map(AssetRef::new),
        draw: true,
    }
}

fn loaded_tileset(tiles: Vec<TileDef3D>) -> Handle<Tileset3D> {
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, Tileset3D::new(tiles).unwrap());
    handle
}

fn cell_of(id: u32) -> TileCell3D {
    TileCell3D::new(id, CellOrientation::IDENTITY)
}

fn spawn_tilemap(world: &mut World, tileset: Handle<Tileset3D>, cells: &[(IVec3, TileCell3D)]) -> Entity {
    let mut tilemap = Tilemap3D::new();
    tilemap.set_tileset_handle(tileset);
    for &(cell, tile) in cells {
        tilemap.set_tile(cell.to_script(), tile).unwrap();
    }
    let entity = acacia_node::create_node(world, acacia_node::NodeDimension::D3);
    world.add_component(entity, tilemap);
    entity
}

fn instance_at(world: &World, tilemap: Entity, cell: IVec3) -> Option<Entity> {
    world
        .get_component::<Tilemap3D>(tilemap)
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
                .get_component::<TilemapSceneTileChild3D>(*child)
                .is_some_and(|marker| marker.tilemap == tilemap)
        })
        .collect();
    roots.sort_unstable();
    roots
}

fn edit<R>(world: &mut World, tilemap: Entity, change: impl FnOnce(&mut Tilemap3D) -> R) -> R {
    change(&mut world.get_component_mut::<Tilemap3D>(tilemap).expect("tilemap"))
}

fn local(world: &World, entity: Entity) -> Transform3D {
    *world.get_component::<Transform3D>(entity).expect("Transform3D")
}

#[test]
fn a_scene_tile_spawns_one_instance_placed_as_its_parts_and_a_second_sync_adds_none() {
    let mut app = app();
    let scene = stage_scene(&mut app, &scene_file(1));
    let tileset = loaded_tileset(vec![tile(0, Some(scene)), tile(1, None)]);
    let turned = CellOrientation::new(5).unwrap();
    let (plain, straight, rotated) = (IVec3::new(0, 0, 0), IVec3::new(2, 1, -3), IVec3::new(-1, 0, 4));
    let tilemap = spawn_tilemap(
        &mut app.world,
        tileset,
        &[
            (plain, cell_of(1)),
            (straight, cell_of(0)),
            (rotated, TileCell3D::new(0, turned)),
        ],
    );
    edit(&mut app.world, tilemap, |tilemap| {
        tilemap.set_cell_size(Vector3::new(2.0, 1.0, 3.0)).unwrap();
        tilemap.set_tile_anchor(Vector3::new(0.5, 0.0, 0.5)).unwrap();
    });
    assert_eq!(instance_at(&app.world, tilemap, straight), None);

    sync_tilemap_3d_scene_tiles_system(&mut app.world);

    let root = instance_at(&app.world, tilemap, straight).expect("the scene tile's instance");
    let turned_root = instance_at(&app.world, tilemap, rotated).expect("the turned tile's instance");
    assert_eq!(instance_at(&app.world, tilemap, plain), None);
    assert_eq!(instance_at(&app.world, tilemap, IVec3::splat(9)), None);
    let mut expected = vec![root, turned_root];
    expected.sort_unstable();
    assert_eq!(instance_roots(&app.world, tilemap), expected);
    assert_eq!(
        app.world.get_component::<Parent>(root).map(|parent| parent.0),
        Some(tilemap)
    );
    assert_eq!(
        *app.world.get_component::<TilemapSceneTileChild3D>(root).unwrap(),
        TilemapSceneTileChild3D {
            tilemap,
            cell: straight
        }
    );
    assert_eq!(
        app.world.get_component::<NodeInstanceSource>(root).unwrap().asset_id,
        Some(scene)
    );
    let placed = local(&app.world, root);
    assert_eq!(placed.local_position(), Vector3::new(5.0, 1.0, -7.5));
    assert!(placed.local_rotation().to_glam().abs_diff_eq(Quat::IDENTITY, 1e-6));
    assert_eq!(placed.local_scale(), Vector3::ONE);
    let placed = local(&app.world, turned_root);
    assert_eq!(placed.local_position(), Vector3::new(-1.0, 0.0, 13.5));
    let expected_turn = turned.to_quaternion();
    assert!(
        placed.local_rotation().dot(expected_turn).abs() > 1.0 - 1e-6,
        "{:?} is not {expected_turn:?}",
        placed.local_rotation()
    );
    assert_eq!(
        app.world.collect_descendants(tilemap).len(),
        4,
        "two roots, each with its child"
    );

    sync_tilemap_3d_scene_tiles_system(&mut app.world);

    assert_eq!(instance_at(&app.world, tilemap, straight), Some(root));
    assert_eq!(app.world.collect_descendants(tilemap).len(), 4);
}

#[test]
fn a_changed_or_erased_tile_loses_its_instance_in_the_same_sync_and_the_same_tile_keeps_it() {
    let mut app = app();
    let scene = stage_scene(&mut app, &scene_file(1));
    let other_scene = stage_scene(&mut app, &scene_file(1));
    let tileset = loaded_tileset(vec![tile(0, Some(scene)), tile(1, None), tile(2, Some(other_scene))]);
    let cells = [
        IVec3::new(0, 0, 0),
        IVec3::new(1, 0, 0),
        IVec3::new(2, 0, 0),
        IVec3::new(3, 0, 0),
    ];
    let tilemap = spawn_tilemap(&mut app.world, tileset, &cells.map(|cell| (cell, cell_of(0))));
    sync_tilemap_3d_scene_tiles_system(&mut app.world);
    let first = cells.map(|cell| instance_at(&app.world, tilemap, cell).expect("instance"));

    edit(&mut app.world, tilemap, |tilemap| {
        tilemap.set_tile(cells[0].to_script(), cell_of(0)).unwrap();
        tilemap.set_tile(cells[1].to_script(), cell_of(1)).unwrap();
        tilemap.set_tile(cells[2].to_script(), TileCell3D::EMPTY).unwrap();
        tilemap
            .set_tile(
                cells[3].to_script(),
                TileCell3D::new(0, CellOrientation::new(3).unwrap()),
            )
            .unwrap();
    });
    sync_tilemap_3d_scene_tiles_system(&mut app.world);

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
    assert!(!app.world.is_alive(first[3]), "a turned tile replaces its instance");
    let turned = instance_at(&app.world, tilemap, cells[3]).expect("the turned tile's instance");
    let mut expected = vec![first[0], turned];
    expected.sort_unstable();
    assert_eq!(instance_roots(&app.world, tilemap), expected);

    edit(&mut app.world, tilemap, |tilemap| {
        tilemap.set_tile(cells[0].to_script(), cell_of(2)).unwrap()
    });
    sync_tilemap_3d_scene_tiles_system(&mut app.world);

    assert!(!app.world.is_alive(first[0]), "another scene replaces the instance");
    let replaced = instance_at(&app.world, tilemap, cells[0]).expect("the other scene's instance");
    assert_eq!(
        app.world
            .get_component::<NodeInstanceSource>(replaced)
            .unwrap()
            .asset_id,
        Some(other_scene)
    );
}

#[test]
fn every_way_to_change_cells_reaches_the_instances() {
    let mut app = app();
    let scene = stage_scene(&mut app, &scene_file(1));
    let tileset = loaded_tileset(vec![tile(0, Some(scene)), tile(1, None)]);
    let tilemap = spawn_tilemap(&mut app.world, tileset, &[(IVec3::ZERO, cell_of(1))]);
    sync_tilemap_3d_scene_tiles_system(&mut app.world);
    assert!(instance_roots(&app.world, tilemap).is_empty());

    let area = BoundsInt::new(Vector3Int::ZERO, Vector3Int::new(2, 1, 2));
    edit(&mut app.world, tilemap, |tilemap| {
        tilemap.box_fill(area, cell_of(0)).unwrap()
    });
    sync_tilemap_3d_scene_tiles_system(&mut app.world);
    assert_eq!(instance_roots(&app.world, tilemap).len(), 4, "box_fill");

    edit(&mut app.world, tilemap, |tilemap| {
        tilemap.resize_bounds(BoundsInt::new(Vector3Int::ZERO, Vector3Int::new(1, 1, 2)))
    });
    sync_tilemap_3d_scene_tiles_system(&mut app.world);
    assert_eq!(instance_roots(&app.world, tilemap).len(), 2, "resize_bounds");
    assert_eq!(instance_at(&app.world, tilemap, IVec3::new(1, 0, 0)), None);

    let mut data = crate::TileData3D::new();
    data.set_tile(Vector3Int::new(7, 0, 0), cell_of(0)).unwrap();
    edit(&mut app.world, tilemap, |tilemap| tilemap.replace_tile_data(&data));
    sync_tilemap_3d_scene_tiles_system(&mut app.world);
    assert_eq!(instance_roots(&app.world, tilemap).len(), 1, "hydration");
    assert!(instance_at(&app.world, tilemap, IVec3::new(7, 0, 0)).is_some());

    edit(&mut app.world, tilemap, |tilemap| tilemap.clear_all_cells());
    sync_tilemap_3d_scene_tiles_system(&mut app.world);
    assert!(instance_roots(&app.world, tilemap).is_empty(), "clear_all_cells");
    assert!(app.world.collect_descendants(tilemap).is_empty());
}

fn tilemap_written(world: &World, entity: Entity, reader: &mut ChangeReader) -> bool {
    let read = world.change_read(reader);
    reader.advance_to(read.through());
    [
        ComponentTypeId::of::<Tilemap3D>(),
        ComponentTypeId::of::<TilemapSceneTileState3D>(),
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
    let tileset = loaded_tileset(vec![tile(0, Some(scene)), tile(1, None)]);
    let mut cells = Vec::new();
    for z in 0..256 {
        for x in 0..256 {
            let id = if x % 32 == 0 && z % 32 == 0 { 0 } else { 1 };
            cells.push((IVec3::new(x, 0, z), cell_of(id)));
        }
    }
    let tilemap = spawn_tilemap(&mut app.world, tileset, &cells);
    sync_tilemap_3d_scene_tiles_system(&mut app.world);
    let roots = instance_roots(&app.world, tilemap);
    assert_eq!(roots.len(), 64);
    let entities = app.world.alive_count();

    let mut reader = ChangeReader::from_cursor(app.world.change_cursor());
    sync_tilemap_3d_scene_tiles_system(&mut app.world);
    sync_tilemap_3d_scene_tiles_system(&mut app.world);

    assert!(
        !tilemap_written(&app.world, tilemap, &mut reader),
        "an idle sync must not write the tilemap or its state"
    );
    assert_eq!(app.world.alive_count(), entities);
    assert_eq!(instance_roots(&app.world, tilemap), roots);

    let edited = IVec3::new(5, 0, 5);
    edit(&mut app.world, tilemap, |tilemap| {
        tilemap.set_tile(edited.to_script(), cell_of(0)).unwrap()
    });
    sync_tilemap_3d_scene_tiles_system(&mut app.world);

    let added = instance_at(&app.world, tilemap, edited).expect("the edited cell's instance");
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
    let tileset = loaded_tileset(vec![tile(0, Some(scene))]);
    let (cell, other) = (IVec3::ZERO, IVec3::X);
    let tilemap = spawn_tilemap(&mut app.world, tileset, &[(cell, cell_of(0)), (other, cell_of(0))]);
    sync_tilemap_3d_scene_tiles_system(&mut app.world);
    let root = instance_at(&app.world, tilemap, cell).unwrap();
    let neighbour = instance_at(&app.world, tilemap, other).unwrap();

    app.world.despawn_recursive(root);
    sync_tilemap_3d_scene_tiles_system(&mut app.world);

    assert_eq!(instance_at(&app.world, tilemap, cell), None);
    assert_eq!(
        instance_roots(&app.world, tilemap),
        vec![neighbour],
        "no instance comes back"
    );

    edit(&mut app.world, tilemap, |tilemap| {
        tilemap.set_tile(Vector3Int::new(4, 0, 0), cell_of(0)).unwrap()
    });
    sync_tilemap_3d_scene_tiles_system(&mut app.world);
    assert_eq!(
        instance_at(&app.world, tilemap, cell),
        None,
        "an edit elsewhere brings nothing back"
    );

    edit(&mut app.world, tilemap, |tilemap| {
        tilemap
            .set_tile(cell.to_script(), TileCell3D::new(0, CellOrientation::new(1).unwrap()))
            .unwrap()
    });
    sync_tilemap_3d_scene_tiles_system(&mut app.world);
    assert!(
        instance_at(&app.world, tilemap, cell).is_some(),
        "a changed tile spawns again"
    );
}

#[test]
fn a_cloned_tilemap_spawns_its_own_instances_and_leaves_the_source_s_alone() {
    let mut app = app();
    let scene = stage_scene(&mut app, &scene_file(1));
    let tileset = loaded_tileset(vec![tile(0, Some(scene))]);
    let tilemap = spawn_tilemap(&mut app.world, tileset, &[(IVec3::ZERO, cell_of(0))]);
    sync_tilemap_3d_scene_tiles_system(&mut app.world);
    let root = instance_at(&app.world, tilemap, IVec3::ZERO).unwrap();

    let copy = app.world.clone_entity_recursive(tilemap, None).expect("clone");
    assert_eq!(instance_at(&app.world, copy, IVec3::ZERO), None);
    assert!(
        app.world.collect_descendants(copy).is_empty(),
        "the copy takes no instance along"
    );
    sync_tilemap_3d_scene_tiles_system(&mut app.world);

    let copied = instance_at(&app.world, copy, IVec3::ZERO).expect("the copy's own instance");
    assert_ne!(copied, root);
    assert_eq!(instance_at(&app.world, tilemap, IVec3::ZERO), Some(root));
    assert_eq!(instance_roots(&app.world, tilemap), vec![root]);
    assert_eq!(instance_roots(&app.world, copy), vec![copied]);
}

#[test]
fn a_saved_map_holds_none_of_its_instances() {
    let mut app = app();
    let scene = stage_scene(&mut app, &scene_file(1));
    let tileset = loaded_tileset(vec![tile(0, Some(scene))]);
    let tilemap = spawn_tilemap(
        &mut app.world,
        tileset,
        &[(IVec3::ZERO, cell_of(0)), (IVec3::X, cell_of(0))],
    );
    let tilemap_id = app.world.assign_id(tilemap);
    sync_tilemap_3d_scene_tiles_system(&mut app.world);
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
}

#[test]
fn removing_the_tilemap_component_removes_its_instances_and_state() {
    let mut app = app();
    let scene = stage_scene(&mut app, &scene_file(1));
    let tileset = loaded_tileset(vec![tile(0, Some(scene))]);
    let tilemap = spawn_tilemap(&mut app.world, tileset, &[(IVec3::ZERO, cell_of(0))]);
    let own_child = app.world.spawn();
    app.world.set_parent(own_child, tilemap);
    sync_tilemap_3d_scene_tiles_system(&mut app.world);
    let root = instance_at(&app.world, tilemap, IVec3::ZERO).unwrap();
    assert!(app.world.get_component::<TilemapSceneTileState3D>(tilemap).is_some());

    app.world.remove_component::<Tilemap3D>(tilemap);
    sync_tilemap_3d_scene_tiles_system(&mut app.world);

    assert!(!app.world.is_alive(root));
    assert!(app.world.is_alive(own_child), "children the tilemap did not spawn stay");
    assert!(app.world.get_component::<TilemapSceneTileState3D>(tilemap).is_none());
}

#[test]
fn each_setting_that_moves_cells_spawns_every_instance_again_at_its_new_place() {
    let mut app = app();
    let scene = stage_scene(&mut app, &scene_file(1));
    let tileset = loaded_tileset(vec![tile(0, Some(scene))]);
    let cell = IVec3::new(1, 0, 1);
    let tilemap = spawn_tilemap(&mut app.world, tileset, &[(cell, cell_of(0))]);
    sync_tilemap_3d_scene_tiles_system(&mut app.world);
    let mut current = instance_at(&app.world, tilemap, cell).unwrap();
    assert_eq!(
        local(&app.world, current).local_position(),
        Vec3::splat(1.5).with_y(0.5).to_script()
    );

    type LayoutChange = (&'static str, fn(&mut Tilemap3D));
    let changes: [LayoutChange; 6] = [
        ("cell size", |tilemap| {
            tilemap.set_cell_size(Vector3::splat(2.0)).unwrap()
        }),
        ("tile anchor", |tilemap| tilemap.set_tile_anchor(Vector3::ZERO).unwrap()),
        ("cell layout", |tilemap| {
            tilemap.set_cell_layout(crate::TilemapCellLayout::Hexagonal)
        }),
        ("stagger axis", |tilemap| {
            tilemap.set_stagger_axis(acacia_tilemap_core::TilemapStaggerAxis::X)
        }),
        ("stagger index", |tilemap| {
            tilemap.set_stagger_index(acacia_tilemap_core::TilemapStaggerIndex::Even)
        }),
        ("hex side length", |tilemap| tilemap.set_hex_side_length(0.5).unwrap()),
    ];
    for (name, change) in changes {
        edit(&mut app.world, tilemap, change);
        sync_tilemap_3d_scene_tiles_system(&mut app.world);
        let next = instance_at(&app.world, tilemap, cell).unwrap_or_else(|| panic!("instance after {name}"));
        assert!(!app.world.is_alive(current), "{name} must respawn");
        let expected = app
            .world
            .get_component::<Tilemap3D>(tilemap)
            .unwrap()
            .tile_placement(cell.to_script(), CellOrientation::IDENTITY)
            .position;
        assert_eq!(local(&app.world, next).local_position(), expected, "{name}");
        assert_eq!(instance_roots(&app.world, tilemap), vec![next], "{name}");
        current = next;
    }

    let other = loaded_tileset(vec![tile(0, None)]);
    edit(&mut app.world, tilemap, |tilemap| tilemap.set_tileset_handle(other));
    sync_tilemap_3d_scene_tiles_system(&mut app.world);
    assert!(
        !app.world.is_alive(current),
        "another tileset removes the instances of the old one"
    );
    assert_eq!(instance_at(&app.world, tilemap, cell), None);
}

#[test]
fn a_scene_with_two_roots_is_refused_for_its_tile_and_the_other_tiles_still_spawn() {
    let mut app = app();
    let scene = stage_scene(&mut app, &scene_file(2));
    let good = stage_scene(&mut app, &scene_file(1));
    let tileset = loaded_tileset(vec![tile(0, Some(good)), tile(1, Some(scene))]);
    let tilemap = spawn_tilemap(
        &mut app.world,
        tileset,
        &[
            (IVec3::new(0, 0, 0), cell_of(1)),
            (IVec3::new(1, 0, 0), cell_of(1)),
            (IVec3::new(2, 0, 0), cell_of(0)),
        ],
    );

    sync_tilemap_3d_scene_tiles_system(&mut app.world);
    sync_tilemap_3d_scene_tiles_system(&mut app.world);

    assert_eq!(instance_at(&app.world, tilemap, IVec3::new(0, 0, 0)), None);
    assert_eq!(instance_at(&app.world, tilemap, IVec3::new(1, 0, 0)), None);
    assert_eq!(
        instance_roots(&app.world, tilemap).len(),
        1,
        "the good tile still spawns"
    );
    assert_eq!(app.world.collect_descendants(tilemap).len(), 2);
    assert!(
        app.world
            .get_component::<Tilemap3D>(tilemap)
            .unwrap()
            .scene_tiles()
            .is_settled()
    );

    edit(&mut app.world, tilemap, |tilemap| {
        tilemap.set_tile(Vector3Int::new(2, 0, 0), cell_of(1)).unwrap()
    });
    sync_tilemap_3d_scene_tiles_system(&mut app.world);
    assert!(
        instance_roots(&app.world, tilemap).is_empty(),
        "a refused tile is not tried again"
    );
}

#[test]
fn a_scene_that_holds_its_own_tilemap_is_refused_and_not_followed() {
    let mut app = app();
    let scene = stage_scene(&mut app, &scene_file(1));
    let tileset = loaded_tileset(vec![tile(0, Some(scene))]);
    let outer = spawn_tilemap(&mut app.world, tileset.clone(), &[(IVec3::ZERO, cell_of(0))]);
    sync_tilemap_3d_scene_tiles_system(&mut app.world);
    let root = instance_at(&app.world, outer, IVec3::ZERO).unwrap();
    let knob = app.world.collect_descendants(root)[0];
    let mut inner = Tilemap3D::new();
    inner.set_tileset_handle(tileset);
    inner.set_tile(Vector3Int::ZERO, cell_of(0)).unwrap();
    inner.set_tile(Vector3Int::RIGHT, cell_of(0)).unwrap();
    app.world.add_component(knob, inner);
    let entities = app.world.alive_count();

    for _ in 0..3 {
        sync_tilemap_3d_scene_tiles_system(&mut app.world);
    }

    assert_eq!(instance_at(&app.world, knob, IVec3::ZERO), None);
    assert_eq!(instance_at(&app.world, knob, IVec3::X), None);
    assert!(app.world.collect_descendants(knob).is_empty());
    assert_eq!(app.world.alive_count(), entities);
    assert_eq!(instance_at(&app.world, outer, IVec3::ZERO), Some(root));
}

#[test]
fn a_scene_that_cannot_load_settles_without_an_instance() {
    let mut app = app();
    let tileset = loaded_tileset(vec![tile(0, Some(AssetId::new()))]);
    let tilemap = spawn_tilemap(&mut app.world, tileset, &[(IVec3::ZERO, cell_of(0))]);

    sync_tilemap_3d_scene_tiles_system(&mut app.world);

    assert_eq!(instance_at(&app.world, tilemap, IVec3::ZERO), None);
    assert!(app.world.collect_descendants(tilemap).is_empty());
    assert!(
        app.world
            .get_component::<Tilemap3D>(tilemap)
            .unwrap()
            .scene_tiles()
            .is_settled()
    );
}

#[test]
fn a_tilemap_whose_tileset_has_not_loaded_spawns_once_it_has() {
    let mut app = app();
    let scene = stage_scene(&mut app, &scene_file(1));
    let tileset = Handle::<Tileset3D>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&tileset);
    let tilemap = spawn_tilemap(&mut app.world, tileset.clone(), &[(IVec3::ZERO, cell_of(0))]);

    sync_tilemap_3d_scene_tiles_system(&mut app.world);
    assert_eq!(instance_at(&app.world, tilemap, IVec3::ZERO), None);
    assert!(app.world.get_component::<TilemapSceneTileState3D>(tilemap).is_none());

    acacia_loader::engine::handle_set_loaded(&tileset, Tileset3D::new(vec![tile(0, Some(scene))]).unwrap());
    sync_tilemap_3d_scene_tiles_system(&mut app.world);
    assert!(instance_at(&app.world, tilemap, IVec3::ZERO).is_some());
}

#[test]
fn the_plugin_gives_a_new_instance_its_world_transform_in_the_frame_it_spawns() {
    let mut app = app();
    let scene = stage_scene(&mut app, &scene_file(1));
    let tileset = loaded_tileset(vec![tile(0, Some(scene))]);
    let cell = IVec3::new(1, 0, 0);
    let tilemap = spawn_tilemap(&mut app.world, tileset, &[(cell, cell_of(0))]);
    app.world.add_component(
        tilemap,
        Transform3D::identity().with_local_position(Vector3::new(10.0, 20.0, 30.0)),
    );

    app.run_frame(FrameExecution::UpdateAndRender);

    let root = instance_at(&app.world, tilemap, cell).expect("spawned in the first frame");
    let world_transform = app
        .world
        .get_component::<WorldTransform3D>(root)
        .expect("WorldTransform3D");
    assert_eq!(world_transform.position(), Vector3::new(11.5, 20.5, 30.5));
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
    let tileset = loaded_tileset(vec![tile(0, Some(scene))]);
    let tilemap = spawn_tilemap(&mut app.world, tileset, &[(IVec3::ZERO, cell_of(0))]);

    for _ in 0..3 {
        sync_tilemap_3d_scene_tiles_system(&mut app.world);
        assert_eq!(instance_at(&app.world, tilemap, IVec3::ZERO), None);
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
    sync_tilemap_3d_scene_tiles_system(&mut app.world);

    assert!(instance_at(&app.world, tilemap, IVec3::ZERO).is_some());
    assert_eq!(instance_roots(&app.world, tilemap).len(), 1);
}
