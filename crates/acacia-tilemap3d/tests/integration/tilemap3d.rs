//! A `Tilemap3D` read from a node file loads its cells from the
//! `TileData3D` asset its `TileData` field names.

use acacia_loader::catalog::TOML_CATALOG_SCHEMA as FIXTURE_CATALOG_SCHEMA;

use std::time::{Duration, Instant};

use acacia_app::App;
use acacia_core::{Asset, AssetId, AssetState, ShadowCastingMode, Vector3, Vector3Int};
use acacia_loader::{AssetServer, MemoryProvider, TomlCatalog};
use acacia_node::NodeComponentRegistry;
use acacia_tilemap_core::{TilemapStaggerAxis, TilemapStaggerIndex};
use acacia_tilemap3d::{
    CellOrientation, TileCell3D, TileData3D, Tilemap3D, Tilemap3DHydrationState, TilemapCellLayout, TilemapPlugin3D,
    register_tilemap_3d_descriptor,
};

fn catalog(id: AssetId, bytes: &[u8]) -> String {
    format!(
        "schema = {FIXTURE_CATALOG_SCHEMA}\n\n[[groups]]\nid = 1\nfile = \"authored.bin\"\ncompression = \"none\"\n\n\
         [[entries]]\n\
         asset_id = \"{id}\"\n\
         type_name = \"{}\"\n\
         content_group = 1\n\
         offset = 0\n\
         compressed_size = {}\n\
         uncompressed_size = {}\n\
         dependencies = []\n\
         keys = [\"project://assets/generated/level.acaciadata\"]\n",
        TileData3D::TYPE_NAME,
        bytes.len(),
        bytes.len(),
    )
}

fn component_value(source: &str) -> acacia_binary::Value {
    let parsed: acacia_binary::Value = toml::from_str(source).expect("valid TOML");
    parsed
        .get("node")
        .and_then(|node| node.get("components"))
        .and_then(|components| components.get("Tilemap3D"))
        .cloned()
        .expect("[node.components.Tilemap3D] present")
}

#[test]
fn node_file_tilemap3d_hydrates_cells_from_its_data_asset() {
    let mut data = TileData3D::new();
    let turned = CellOrientation::new(5).unwrap();
    data.set_tile(Vector3Int::new(2, -1, 5), TileCell3D::new(3, turned))
        .unwrap();
    data.set_tile(
        Vector3Int::new(-20, 0, 0),
        TileCell3D::new(1, CellOrientation::IDENTITY),
    )
    .unwrap();
    let data_id = AssetId::new();
    let bytes = acacia_tilemap3d::engine::tile_data_3d_to_bytes(&data).unwrap();

    let mut app = App::new();
    app.add_plugin(TilemapPlugin3D);
    {
        let mut provider = MemoryProvider::new();
        provider.insert(data_id, bytes.clone());
        let mut server = app.world.resource_mut::<AssetServer>();
        server.add_catalog(TomlCatalog::from_toml(&catalog(data_id, &bytes)).unwrap());
        server.add_provider(provider);
    }

    let mut registry = NodeComponentRegistry::new();
    register_tilemap_3d_descriptor(&mut registry);
    let descriptor = registry.get_by_name("Tilemap3D").unwrap();
    let value = component_value(&format!(
        "[node]\nname = \"Level\"\n\n\
         [node.components.Tilemap3D]\n\
         TileData = \"{data_id}\"\nCellSizeY = 0.5\n\
         ShadowCastingMode = \"TwoSided\"\nReceiveShadows = false\n\
         CellLayout = \"Hexagonal\"\nStaggerAxis = \"X\"\nHexSideLength = 0.25\n"
    ));
    let entity = app.world.spawn();
    (descriptor.deserialize_fn)(&mut app.world, entity, &value).unwrap();
    {
        let tilemap = app.world.get_component::<Tilemap3D>(entity).unwrap();
        assert_eq!(tilemap.tile_data().id(), data_id);
        assert_eq!(tilemap.tileset().id(), AssetId::NIL);
        assert_eq!(tilemap.used_cell_count(), 0, "cells arrive with the asset");
        assert_eq!(tilemap.cell_size(), Vector3::new(1.0, 0.5, 1.0));
        assert_eq!(tilemap.tile_anchor(), Tilemap3D::new().tile_anchor());
        assert_eq!(tilemap.shadow_casting_mode(), ShadowCastingMode::TwoSided);
        assert!(!tilemap.receive_shadows());
        assert_eq!(tilemap.cell_layout(), TilemapCellLayout::Hexagonal);
        assert_eq!(tilemap.stagger_axis(), TilemapStaggerAxis::X);
        assert_eq!(tilemap.stagger_index(), TilemapStaggerIndex::Odd);
        assert_eq!(tilemap.hex_side_length(), 0.25);
        assert_eq!(tilemap.auto_tile_seed(), 0);
    }

    let handle = app
        .world
        .resource::<AssetServer>()
        .get_handle::<TileData3D>(data_id)
        .expect("the descriptor starts loading the tile data");
    let deadline = Instant::now() + Duration::from_secs(5);
    while handle.state() == AssetState::Loading {
        assert!(Instant::now() < deadline, "tile data load timed out");
        app.world.resource::<AssetServer>().process_dependencies();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(
        handle.state(),
        AssetState::Loaded,
        "{:?}",
        acacia_loader::engine::handle_error(&handle)
    );

    app.run_once();
    {
        let tilemap = app.world.get_component::<Tilemap3D>(entity).unwrap();
        assert_eq!(tilemap.cells(), &data);
        assert_eq!(tilemap.get_tile(Vector3Int::new(2, -1, 5)), TileCell3D::new(3, turned));
        assert!(acacia_tilemap3d::engine::tilemap_3d_revision(&tilemap) > 0);
    }
    assert_eq!(
        app.world
            .get_component::<Tilemap3DHydrationState>(entity)
            .map(|state| *state),
        Some(Tilemap3DHydrationState { tile_data: data_id }),
    );

    // A runtime edit stays: hydration applies an asset once per id.
    let mut edited = app.world.get_component::<Tilemap3D>(entity).unwrap().clone();
    edited
        .set_tile(Vector3Int::new(0, 7, 0), TileCell3D::new(9, CellOrientation::IDENTITY))
        .unwrap();
    edited.set_auto_tile_seed(0x1234_5678_9ABC_DEF0);
    app.world.add_component(entity, edited);
    app.run_once();
    let tilemap = app.world.get_component::<Tilemap3D>(entity).unwrap().clone();
    assert_eq!(tilemap.used_cell_count(), 3);

    // The descriptor writes back the handles and settings, not the cells.
    let saved = (descriptor.serialize_fn.as_ref().unwrap())(&app.world, entity)
        .unwrap()
        .expect("the entity has a Tilemap3D");
    let reloaded = app.world.spawn();
    (descriptor.deserialize_fn)(&mut app.world, reloaded, &saved).unwrap();
    let copy = app.world.get_component::<Tilemap3D>(reloaded).unwrap();
    assert_eq!(copy.tile_data().id(), data_id);
    assert_eq!(copy.cell_size(), tilemap.cell_size());
    assert_eq!(copy.tile_anchor(), tilemap.tile_anchor());
    assert_eq!(copy.shadow_casting_mode(), tilemap.shadow_casting_mode());
    assert_eq!(copy.receive_shadows(), tilemap.receive_shadows());
    assert_eq!(copy.cell_layout(), tilemap.cell_layout());
    assert_eq!(copy.stagger_axis(), tilemap.stagger_axis());
    assert_eq!(copy.stagger_index(), tilemap.stagger_index());
    assert_eq!(copy.hex_side_length(), tilemap.hex_side_length());
    assert_eq!(copy.auto_tile_seed(), 0x1234_5678_9ABC_DEF0);
    let default = (descriptor.default_fn.as_ref().unwrap())().unwrap();
    assert!(matches!(default, acacia_binary::Value::Table(ref table) if table.len() == 15));
}

#[test]
fn node_file_tilemap3d_refuses_unknown_layouts_and_negative_hex_sides() {
    let mut registry = NodeComponentRegistry::new();
    register_tilemap_3d_descriptor(&mut registry);
    let descriptor = registry.get_by_name("Tilemap3D").unwrap();
    let mut app = App::new();
    for (body, field) in [
        ("CastsShadows = true\n", "CastsShadows"),
        ("ShadowCastingMode = \"Invalid\"\n", "ShadowCastingMode"),
        ("CellLayout = \"Triangular\"\n", "CellLayout"),
        ("StaggerAxis = \"Z\"\n", "StaggerAxis"),
        ("StaggerIndex = \"Third\"\n", "StaggerIndex"),
        ("HexSideLength = -1.0\n", "HexSideLength"),
    ] {
        let value = component_value(&format!(
            "[node]\nname = \"Level\"\n\n[node.components.Tilemap3D]\n{body}"
        ));
        let entity = app.world.spawn();
        let error = (descriptor.deserialize_fn)(&mut app.world, entity, &value).unwrap_err();
        assert!(error.to_string().contains(field), "{field}: {error}");
        assert!(app.world.get_component::<Tilemap3D>(entity).is_none(), "{field}");
    }
}
