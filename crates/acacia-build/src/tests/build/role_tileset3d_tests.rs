// A dedicated server simulates a 3D tilemap: its colliders and its navmesh
// come from the tileset and the meshes its tiles name. It draws nothing, so
// its build leaves the materials and the meshes only a prefab draws behind.

#[cfg(all(
    feature = "acacia-tilemap3d",
    feature = "acacia-import-obj",
    feature = "acacia-physics3d",
    feature = "acacia-navigation3d"
))]
mod role_tileset3d {
    use std::time::{Duration, Instant};

    use acacia_app::App;
    use acacia_binary::Value;
    use acacia_core::{Asset, AssetState};
    use acacia_loader::{AssetServer, Handle, LocalProvider};
    use acacia_node::NodeAsset;
    use acacia_tilemap3d::{TilemapPlugin3D, Tileset3D};

    use super::*;

    const CUBE_OBJ: &str = "\
o Block
v 0 0 0
v 1 0 0
v 1 1 0
v 0 1 0
v 0 0 1
v 1 0 1
v 1 1 1
v 0 1 1
f 1 4 3 2
f 5 6 7 8
f 1 2 6 5
f 2 3 7 6
f 3 4 8 7
f 4 1 5 8
";

    /// The project's assets by file name, with their ids and types.
    const ASSETS: [(&str, &str, &str); 7] = [
        ("block.obj", "5b0e6a52-0000-4000-8000-000000000001", "acacia.mesh.mesh"),
        (
            "blocks.acaciadata",
            "5b0e6a52-0000-4000-8000-000000000002",
            "acacia.tilemap.tileset3d",
        ),
        (
            "icon.png",
            "5b0e6a52-0000-4000-8000-000000000003",
            "acacia.image.texture",
        ),
        (
            "post.acacia",
            "5b0e6a52-0000-4000-8000-000000000004",
            "acacia.node.nodeasset",
        ),
        ("ramp.obj", "5b0e6a52-0000-4000-8000-000000000005", "acacia.mesh.mesh"),
        ("statue.obj", "5b0e6a52-0000-4000-8000-000000000006", "acacia.mesh.mesh"),
        (
            "stone.acaciadata",
            "5b0e6a52-0000-4000-8000-000000000007",
            "acacia.material.pbrmaterial",
        ),
    ];

    fn asset_id(name: &str) -> AssetId {
        let (_, id, _) = ASSETS.iter().find(|(asset, ..)| *asset == name).unwrap();
        id.parse().unwrap()
    }

    fn table<const N: usize>(fields: [(&str, Value); N]) -> Value {
        Value::Table(
            fields
                .into_iter()
                .map(|(name, value)| (name.to_owned(), value))
                .collect(),
        )
    }

    /// Registers the project's assets with the default settings of their
    /// importers. The block's settings also override a texture of the model.
    fn register_assets(root: &Path, importers: &acacia_asset::ImporterCatalog) {
        let string = |value: &str| Value::String(value.to_owned());
        let entries = ASSETS
            .iter()
            .map(|(name, id, type_name)| {
                let binding = importers.default_binding_for_source(Path::new(name)).unwrap();
                let mut settings = binding.settings().values().clone();
                if *name == "block.obj" {
                    let texture = table([("stone", string("project://assets/icon.png"))]);
                    settings.insert("textures".to_owned(), texture);
                }
                table([
                    ("id", string(id)),
                    ("path", string(&format!("assets/{name}"))),
                    ("key", string(&format!("project://assets/{name}"))),
                    ("type_name", string(type_name)),
                    (
                        "importer",
                        table([
                            ("importer_id", string(binding.importer_id())),
                            ("settings", Value::Table(settings)),
                        ]),
                    ),
                ])
            })
            .collect();
        let registry = table([
            ("schema", Value::Integer(i64::from(FIXTURE_REGISTRY_SCHEMA))),
            ("assets", Value::Array(entries)),
        ]);
        write_project_registry(root, &toml::to_string(&registry).unwrap());
    }

    /// Writes a project with a tileset and a prefab. One tile collides as the
    /// box of its mesh, the other with a mesh of its own. The prefab draws the
    /// block of the tiles and a statue no tile names. The tileset's preview is
    /// a texture.
    fn write_project(root: &Path) {
        std::fs::write(
            root.join("tileset3d-roles.acaprj"),
            "[project]\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\n\
             enabled = [\"acacia-import-obj\", \"acacia-navigation3d\", \"acacia-physics3d\", \"acacia-tilemap3d\"]\n",
        )
        .unwrap();
        let assets = root.join("assets");
        std::fs::create_dir_all(&assets).unwrap();
        for (name, object) in [("block.obj", "Block"), ("ramp.obj", "Ramp"), ("statue.obj", "Statue")] {
            std::fs::write(assets.join(name), CUBE_OBJ.replace("Block", object)).unwrap();
        }
        std::fs::write(assets.join("icon.png"), include_bytes!("fixtures/compression.png")).unwrap();
        std::fs::write(
            assets.join("stone.acaciadata"),
            "type = \"acacia.material.pbrmaterial\"\nbase_color = [0.5, 0.5, 0.5, 1.0]\n",
        )
        .unwrap();
        std::fs::write(
            assets.join("blocks.acaciadata"),
            "type = \"acacia.tilemap.tileset3d\"\n\
             \n[[tiles]]\nid = 0\nname = \"Block\"\ncollision = \"box\"\n\
             preview = \"project://assets/icon.png\"\n\
             \n[[tiles.parts]]\nmesh = \"project://assets/block.obj\"\n\
             material = \"project://assets/stone.acaciadata\"\n\
             \n[[tiles]]\nid = 1\nname = \"Ramp\"\ncollision = \"mesh\"\n\
             collision_mesh = \"project://assets/ramp.obj\"\n\
             \n[[tiles.parts]]\nmesh = \"project://assets/block.obj\"\n\
             material = \"project://assets/stone.acaciadata\"\n",
        )
        .unwrap();
        let drawn = |node: u32, name: &str, parent: &str, mesh: AssetId| {
            format!(
                "[[node]]\nid = \"00000000-0000-0000-0000-0000000000{node}\"\nname = \"{name}\"\n{parent}\
                 dimension = \"3d\"\n\n[node.components.MeshFilter]\nMesh = \"{mesh}\"\n\n\
                 [node.components.MeshRenderer]\nMaterial = \"{}\"\n\n",
                asset_id("stone.acaciadata")
            )
        };
        std::fs::write(
            assets.join("post.acacia"),
            format!(
                "[node_file]\nid = \"00000000-0000-0000-0000-000000000001\"\nname = \"Post\"\n\
                 format_version = {NODE_FORMAT}\n\n{}{}",
                drawn(10, "Post", "", asset_id("block.obj")),
                drawn(
                    20,
                    "Statue",
                    "parent = \"00000000-0000-0000-0000-000000000010\"\n",
                    asset_id("statue.obj")
                ),
            ),
        )
        .unwrap();
    }

    /// Imports, packs and catalogs the project at `root` for `role`.
    fn build(root: &Path, role: RuntimeRole) -> Result<BuildContext, BuildError> {
        let ctx = BuildContext::new(root, BuildProfile::Dev, TargetPlatform::Linux, role, None)?;
        let service = assets::project_import_service_with_worker(&ctx, Some(fixture_import_worker_path()))?;
        register_assets(root, &service.catalog_snapshot().unwrap());
        assets::step_import(&ctx, &service)?;
        build_and_pack_content_groups(&ctx)?;
        step_generate_catalog(&ctx)?;
        Ok(ctx)
    }

    fn catalog(ctx: &BuildContext) -> BinaryCatalog {
        let bytes = std::fs::read(ctx.paths.product_dir().join("data/catalog.bin")).unwrap();
        BinaryCatalog::from_bytes(&bytes).unwrap()
    }

    /// The project's assets the build packed, by file name.
    fn packed(ctx: &BuildContext) -> Vec<&'static str> {
        let catalog = catalog(ctx);
        ASSETS
            .into_iter()
            .filter(|(name, ..)| catalog.resolve_id(asset_id(name)).is_some())
            .map(|(name, ..)| name)
            .collect()
    }

    /// Loads `name` and everything its catalog entry names.
    fn load<T: Asset>(app: &App, name: &str) -> Handle<T> {
        let server = app.world.resource::<AssetServer>();
        let handle = server.load::<T>(asset_id(name));
        let deadline = Instant::now() + Duration::from_secs(5);
        while handle.state() == AssetState::Loading {
            assert!(Instant::now() < deadline, "{name} load timed out");
            server.process_dependencies();
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(
            handle.state(),
            AssetState::Loaded,
            "{name}: {:?}",
            acacia_loader::engine::handle_error(&handle)
        );
        handle
    }

    #[test]
    fn a_client_build_packs_every_asset() {
        let dir = tempfile::tempdir().unwrap();
        write_project(dir.path());
        let ctx = build(dir.path(), RuntimeRole::Client).unwrap();
        assert_eq!(packed(&ctx), ASSETS.map(|(name, ..)| name));
    }

    #[test]
    fn a_server_build_packs_the_tileset_with_the_meshes_it_simulates_and_loads_them() {
        let dir = tempfile::tempdir().unwrap();
        write_project(dir.path());
        let ctx = match build(dir.path(), RuntimeRole::Server) {
            Ok(ctx) => ctx,
            Err(error) => panic!("the server build failed: {error}"),
        };
        assert_eq!(
            packed(&ctx),
            ["block.obj", "blocks.acaciadata", "post.acacia", "ramp.obj"]
        );

        let mut app = App::new();
        app.add_plugin(acacia_node::NodePlugin);
        app.add_plugin(TilemapPlugin3D);
        {
            let mut server = app.world.resource_mut::<AssetServer>();
            server.add_catalog(catalog(&ctx));
            server.add_provider(LocalProvider::new(ctx.paths.product_dir().join("data")));
        }
        let mesh_state = |app: &App, name: &str| {
            let server = app.world.resource::<AssetServer>();
            server.get_untyped_handle(asset_id(name)).map(|handle| handle.state())
        };

        let prefab = load::<NodeAsset>(&app, "post.acacia").get().unwrap();
        acacia_node::load_node_file_into_world(&mut app.world, acacia_node::engine::node_asset_file(&prefab)).unwrap();
        app.run_once();
        assert_eq!(mesh_state(&app, "block.obj"), None, "a server draws no prefab");

        load::<Tileset3D>(&app, "blocks.acaciadata");
        assert_eq!(mesh_state(&app, "block.obj"), Some(AssetState::Loaded));
        assert_eq!(mesh_state(&app, "ramp.obj"), Some(AssetState::Loaded));
    }
}
