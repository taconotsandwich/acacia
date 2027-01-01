// Terrain3D packing rules:
// - Client builds pack `TerrainData`, its listed `.terrain-tile` assets, and
//   its layer textures without eager-loading tiles when `TerrainData` loads.
// - Dedicated server builds pack `TerrainData` and `.terrain-tile` while
//   dropping `acacia.image.texture` layer dependencies.
// - Content-group validation fails the build when a listed tile is missing,
//   has a non-tile type, or sits in a content group neither equal to the
//   terrain's group nor marked `always_loaded = true`.

#[cfg(feature = "acacia-terrain3d")]
mod role_terrain3d {
    use std::time::{Duration, Instant};

    use acacia_app::App;
    use acacia_binary::Value;
    use acacia_core::{Asset, AssetState};
    use acacia_ecs::hierarchy::{Children, Parent};
    use acacia_ecs::{Transform3D, WorldTransform3D};
    use acacia_loader::{AssetLoaderPlugin, AssetServer, Handle, LocalProvider};
    use acacia_terrain::{
        HoleMask, StreamingConfig, Terrain3D, TerrainData, TerrainPlugin3D, TerrainStreamingSource, TerrainSurface,
        TerrainTile,
    };
    use glam::{UVec2, Vec3};

    use super::*;

    const TERRAIN_TYPE: &str = "acacia.terrain.terraindata";
    const TILE_TYPE: &str = "acacia.terrain.tiledata";
    const TEXTURE_TYPE: &str = "acacia.image.texture";

    const TERRAIN_ID: &str = "7f1e2d3c-0000-4000-8000-000000000001";
    const TILE_0_0_ID: &str = "7f1e2d3c-0000-4000-8000-000000000002";
    const TILE_1_0_ID: &str = "7f1e2d3c-0000-4000-8000-000000000003";
    const ALBEDO_ID: &str = "7f1e2d3c-0000-4000-8000-000000000004";

    const FLAT_U16: u16 = 32768;

    fn exact_flat_height() -> f32 {
        -100.0 + (f32::from(FLAT_U16) / f32::from(u16::MAX)) * 200.0
    }

    #[derive(serde::Serialize)]
    struct FixtureRawSplatmap {
        resolution: u32,
        index: u32,
        payload: Vec<u8>,
    }

    #[derive(serde::Serialize)]
    struct FixtureRawTile {
        coord: UVec2,
        heightmap_resolution: u32,
        heightmap: Vec<u8>,
        heightmap_mips_resolution: u32,
        heightmap_mips: Vec<Vec<u8>>,
        splatmaps: Vec<FixtureRawSplatmap>,
        hole_mask: HoleMask,
        detail_density_resolution: u32,
        detail_density: Vec<u8>,
        normal_map_resolution: u32,
        normal_map: Vec<u8>,
    }

    fn encode_flat_tile_5x5(coord: UVec2) -> Vec<u8> {
        let resolution = 5u32;
        let sample_bytes = FLAT_U16.to_le_bytes();
        let make_r16 = |side: u32| -> Vec<u8> {
            let mut buf = Vec::with_capacity((side * side * 2) as usize);
            for _ in 0..(side * side) {
                buf.extend_from_slice(&sample_bytes);
            }
            buf
        };
        let mut splat = Vec::with_capacity((resolution * resolution * 4) as usize);
        let mut normals = Vec::with_capacity((resolution * resolution * 4) as usize);
        for _ in 0..(resolution * resolution) {
            splat.extend_from_slice(&[255, 0, 0, 0]);
            normals.extend_from_slice(&[128, 255, 128, 255]);
        }
        let raw = FixtureRawTile {
            coord,
            heightmap_resolution: resolution,
            heightmap: make_r16(resolution),
            heightmap_mips_resolution: resolution,
            heightmap_mips: vec![make_r16(2), make_r16(1)],
            splatmaps: vec![FixtureRawSplatmap {
                resolution,
                index: 0,
                payload: splat,
            }],
            hole_mask: HoleMask::new(resolution),
            detail_density_resolution: resolution,
            detail_density: vec![0u8; (resolution * resolution) as usize],
            normal_map_resolution: resolution,
            normal_map: normals,
        };
        acacia_binary::typed_payload::encode(TILE_TYPE, &raw).expect("encode fixture terrain tile")
    }

    fn table<const N: usize>(fields: [(&str, Value); N]) -> Value {
        Value::Table(
            fields
                .into_iter()
                .map(|(name, value)| (name.to_owned(), value))
                .collect(),
        )
    }

    fn register_entries(root: &Path, importers: &acacia_asset::ImporterCatalog, assets: &[(&str, &str, &str)]) {
        let string = |value: &str| Value::String(value.to_owned());
        let entries = assets
            .iter()
            .map(|(name, id, type_name)| {
                let binding = importers.default_binding_for_source(Path::new(name)).unwrap();
                table([
                    ("id", string(id)),
                    ("path", string(&format!("assets/{name}"))),
                    ("key", string(&format!("project://assets/{name}"))),
                    ("type_name", string(type_name)),
                    (
                        "importer",
                        table([
                            ("importer_id", string(binding.importer_id())),
                            ("settings", Value::Table(binding.settings().values().clone())),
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

    fn write_terrain_project(
        root: &Path,
        manifest_extra: &str,
        two_tiles: bool,
    ) -> Vec<(&'static str, &'static str, &'static str)> {
        std::fs::write(
            root.join("terrain3d-roles.acaprj"),
            format!(
                "[project]\n[engine]\nversion = \"0.1.0\"\n\
                 [engine.packages]\nenabled = [\"acacia-terrain3d\"]\n{manifest_extra}"
            ),
        )
        .unwrap();
        let assets_dir = root.join("assets");
        std::fs::create_dir_all(&assets_dir).unwrap();
        std::fs::write(
            assets_dir.join("albedo.png"),
            include_bytes!("fixtures/compression.png"),
        )
        .unwrap();
        std::fs::write(
            assets_dir.join("tile-0-0.terrain-tile"),
            encode_flat_tile_5x5(UVec2::new(0, 0)),
        )
        .unwrap();
        let mut tiles_toml = format!("[[tiles]]\ncoord = [0, 0]\ntile = \"{TILE_0_0_ID}\"\n");
        let mut entries = vec![
            ("albedo.png", ALBEDO_ID, TEXTURE_TYPE),
            ("tile-0-0.terrain-tile", TILE_0_0_ID, TILE_TYPE),
            ("terrain.acaciadata", TERRAIN_ID, TERRAIN_TYPE),
        ];
        let grid_x = if two_tiles {
            std::fs::write(
                assets_dir.join("tile-1-0.terrain-tile"),
                encode_flat_tile_5x5(UVec2::new(1, 0)),
            )
            .unwrap();
            tiles_toml.push_str(&format!("\n[[tiles]]\ncoord = [1, 0]\ntile = \"{TILE_1_0_ID}\"\n"));
            entries.insert(2, ("tile-1-0.terrain-tile", TILE_1_0_ID, TILE_TYPE));
            2
        } else {
            1
        };
        std::fs::write(
            assets_dir.join("terrain.acaciadata"),
            format!(
                "type = \"{TERRAIN_TYPE}\"\n\n\
                 [terrain]\n\
                 grid_size = [{grid_x}, 1]\n\
                 tile_world_size = 64.0\n\
                 height_range = [-100.0, 100.0]\n\
                 heightmap_resolution = 5\n\
                 heightmap_format = \"r16_unorm\"\n\
                 splatmap_resolution = 5\n\
                 collision_resolution = 0\n\n\
                 [physics]\n\
                 friction = 1.0\n\
                 restitution = 0.0\n\n\
                 [physics.collision_filter]\n\
                 membership = 4294967295\n\
                 mask = 4294967295\n\n\
                 [[layers]]\n\
                 name = \"grass\"\n\
                 albedo = \"{ALBEDO_ID}\"\n\
                 roughness = 0.8\n\
                 tiling = [1.0, 1.0]\n\
                 height_scale = 1.0\n\n\
                 {tiles_toml}"
            ),
        )
        .unwrap();
        entries
    }

    fn import_and_pack(
        root: &Path,
        role: RuntimeRole,
        entries: &[(&str, &str, &str)],
    ) -> Result<BuildContext, BuildError> {
        let ctx = BuildContext::new(root, BuildProfile::Dev, TargetPlatform::Linux, role, None)?;
        let service = assets::project_import_service_with_worker(&ctx, Some(fixture_import_worker_path()))?;
        register_entries(root, &service.catalog_snapshot().unwrap(), entries);
        assets::step_import(&ctx, &service)?;
        build_and_pack_content_groups(&ctx)?;
        step_generate_catalog(&ctx)?;
        Ok(ctx)
    }

    fn catalog_of(ctx: &BuildContext) -> BinaryCatalog {
        let bytes = std::fs::read(ctx.paths.product_dir().join("data/catalog.bin")).unwrap();
        BinaryCatalog::from_bytes(&bytes).unwrap()
    }

    fn wait_loaded<T: Asset>(app: &App, handle: &Handle<T>, label: &str) {
        let server = app.world.resource::<AssetServer>();
        let deadline = Instant::now() + Duration::from_secs(5);
        while handle.state() == AssetState::Loading {
            assert!(Instant::now() < deadline, "{label} load timed out");
            server.process_dependencies();
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(
            handle.state(),
            AssetState::Loaded,
            "{label}: {:?}",
            acacia_loader::engine::handle_error(handle)
        );
    }

    #[derive(Debug)]
    struct FixtureAtexTexture;

    impl acacia_core::Resource for FixtureAtexTexture {}
    impl Asset for FixtureAtexTexture {
        const TYPE_NAME: &'static str = TEXTURE_TYPE;
    }

    struct FixtureAtexTextureLoader;

    impl acacia_loader::AssetLoader for FixtureAtexTextureLoader {
        type Asset = FixtureAtexTexture;

        fn extensions(&self) -> &[&str] {
            &["png"]
        }

        fn load(
            &self,
            bytes: &[u8],
            _ctx: &mut acacia_loader::LoadContext,
        ) -> Result<Self::Asset, acacia_loader::error::AssetError> {
            if bytes.len() < 4 || &bytes[..4] != b"ATEX" {
                return Err(acacia_loader::error::AssetError::Deserialize(
                    "expected ATEX texture payload".into(),
                ));
            }
            Ok(FixtureAtexTexture)
        }
    }

    fn sample_from_bundle(ctx: &BuildContext, expect_albedo_loaded: bool) {
        let terrain_id: AssetId = TERRAIN_ID.parse().unwrap();
        let tile_id: AssetId = TILE_0_0_ID.parse().unwrap();
        let albedo_id: AssetId = ALBEDO_ID.parse().unwrap();

        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        app.add_plugin(TerrainPlugin3D);
        app.world.register_component::<Children>("Children");
        app.world.register_component::<Parent>("Parent");
        app.world.register_component::<WorldTransform3D>("WorldTransform3D");
        {
            let mut server = app.world.resource_mut::<AssetServer>();
            if expect_albedo_loaded {
                server.register_loader(FixtureAtexTextureLoader);
            }
            server.add_catalog(catalog_of(ctx));
            server.add_provider(LocalProvider::new(ctx.paths.product_dir().join("data")));
        }

        // Loading TerrainData alone must load ZERO tiles.
        let terrain_handle = {
            let server = app.world.resource::<AssetServer>();
            server.load::<TerrainData>(terrain_id)
        };
        wait_loaded(&app, &terrain_handle, "terrain.acaciadata");
        {
            let server = app.world.resource::<AssetServer>();
            assert!(
                server.get_untyped_handle(tile_id).is_none(),
                "loading TerrainData from the built bundle must load zero tiles"
            );
            if expect_albedo_loaded {
                assert!(
                    server.get_untyped_handle(albedo_id).is_some(),
                    "client bundle load must pull layer texture dependencies"
                );
            } else {
                assert!(
                    server.get_untyped_handle(albedo_id).is_none(),
                    "server bundle must not pull dropped texture dependencies"
                );
            }
        }

        // Stream the tile via Terrain3D + TerrainStreamingSource and sample height.
        let terrain_entity = app.world.spawn();
        app.world.add_component(
            terrain_entity,
            Terrain3D::default()
                .with_terrain_data(terrain_handle)
                .with_streaming_config(
                    StreamingConfig::default()
                        .with_load_distance(256.0)
                        .with_hysteresis_margin(32.0)
                        .with_memory_budget_mb(64)
                        .with_max_concurrent_loads(4)
                        .with_mip_streaming(true),
                )
                .unwrap(),
        );
        let source = app.world.spawn();
        app.world.add_component(source, TerrainStreamingSource {});
        app.world.add_component(
            source,
            Transform3D::identity()
                .with_local_position(acacia_core::Vector3::new(32.0, 0.0, 32.0))
                .to_world(),
        );

        let deadline = Instant::now() + Duration::from_secs(5);
        let mut sampled = None;
        while Instant::now() < deadline {
            app.run_once();
            let terrain = app.world.get_component::<Terrain3D>(terrain_entity).unwrap();
            let tiles: Vec<TerrainTile> = app
                .world
                .get_component::<Children>(terrain_entity)
                .map(|children| {
                    children
                        .0
                        .iter()
                        .filter_map(|child| app.world.get_component::<TerrainTile>(*child).map(|t| t.clone()))
                        .collect()
                })
                .unwrap_or_default();
            if let Some(height) = TerrainSurface::new(&terrain, tiles.iter())
                .and_then(|surface| surface.height(Vec3::new(32.0, 0.0, 32.0)))
            {
                sampled = Some(height);
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            sampled,
            Some(exact_flat_height()),
            "built bundle terrain must stream and sample the exact stored tile height"
        );
    }

    #[test]
    fn client_bundle_packs_terrain_loads_zero_tiles_initially_and_streams_tile_height() {
        let dir = tempfile::tempdir().unwrap();
        let entries = write_terrain_project(dir.path(), "", false);
        let ctx = import_and_pack(dir.path(), RuntimeRole::Client, &entries).unwrap();
        let catalog = catalog_of(&ctx);
        let terrain_id: AssetId = TERRAIN_ID.parse().unwrap();
        let tile_id: AssetId = TILE_0_0_ID.parse().unwrap();
        let albedo_id: AssetId = ALBEDO_ID.parse().unwrap();
        assert!(catalog.resolve_id(terrain_id).is_some());
        assert!(catalog.resolve_id(tile_id).is_some());
        assert!(catalog.resolve_id(albedo_id).is_some());
        assert_eq!(catalog.resolve_id(terrain_id).unwrap().dependencies, vec![albedo_id]);
        sample_from_bundle(&ctx, true);
    }

    #[test]
    fn server_bundle_packs_terrain_and_tiles_while_dropping_layer_textures() {
        let dir = tempfile::tempdir().unwrap();
        let entries = write_terrain_project(dir.path(), "", false);
        let ctx = import_and_pack(dir.path(), RuntimeRole::Server, &entries).unwrap();
        let catalog = catalog_of(&ctx);
        let terrain_id: AssetId = TERRAIN_ID.parse().unwrap();
        let tile_id: AssetId = TILE_0_0_ID.parse().unwrap();
        let albedo_id: AssetId = ALBEDO_ID.parse().unwrap();
        assert!(catalog.resolve_id(terrain_id).is_some());
        assert!(catalog.resolve_id(tile_id).is_some());
        assert!(catalog.resolve_id(albedo_id).is_none());
        assert!(catalog.resolve_id(terrain_id).unwrap().dependencies.is_empty());
        sample_from_bundle(&ctx, false);
    }

    #[test]
    fn pack_fails_when_listed_tile_is_not_packed() {
        let dir = tempfile::tempdir().unwrap();
        let entries = write_terrain_project(dir.path(), "", false);
        let ctx = BuildContext::new(
            dir.path(),
            BuildProfile::Dev,
            TargetPlatform::Linux,
            RuntimeRole::Client,
            None,
        )
        .unwrap();
        let service = assets::project_import_service_with_worker(&ctx, Some(fixture_import_worker_path())).unwrap();
        register_entries(dir.path(), &service.catalog_snapshot().unwrap(), &entries);
        assets::step_import(&ctx, &service).unwrap();

        // Exclude the tile file after import so TerrainData lists an unpacked tile id.
        std::fs::write(dir.path().join(".acaciaignore"), "assets/tile-0-0.terrain-tile\n").unwrap();
        let ctx = BuildContext::new(
            dir.path(),
            BuildProfile::Dev,
            TargetPlatform::Linux,
            RuntimeRole::Client,
            None,
        )
        .unwrap();
        let err = build_and_pack_content_groups(&ctx).expect_err("missing listed tile must fail packing");
        let msg = err.to_string();
        assert!(msg.contains("terrain.acaciadata"), "error must name terrain: {msg}");
        assert!(msg.contains(TILE_0_0_ID), "error must name tile id: {msg}");
    }

    #[test]
    fn pack_fails_when_listed_tile_has_wrong_asset_type() {
        let dir = tempfile::tempdir().unwrap();
        let terrain_id: AssetId = TERRAIN_ID.parse().unwrap();
        let wrong_id: AssetId = ALBEDO_ID.parse().unwrap();
        std::fs::write(
            dir.path().join("terrain3d-wrong-type.acaprj"),
            "[project]\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = [\"acacia-terrain3d\"]\n",
        )
        .unwrap();
        std::fs::create_dir_all(dir.path().join("assets")).unwrap();
        let stored = acacia_terrain::StoredTerrainData {
            type_name: Some(TERRAIN_TYPE.to_owned()),
            terrain: acacia_terrain::StoredTerrainHeader {
                grid_size: [1, 1],
                tile_world_size: 64.0,
                height_range: [-100.0, 100.0],
                heightmap_resolution: 5,
                splatmap_resolution: 5,
                heightmap_format: acacia_core::HeightmapFormat::R16Unorm,
                collision_resolution: 0,
            },
            layers: Vec::new(),
            physics: acacia_terrain::StoredPhysicsSection {
                friction: 1.0,
                restitution: 0.0,
                collision_filter: acacia_ecs::CollisionFilter {
                    membership: u32::MAX,
                    mask: u32::MAX,
                },
            },
            tiles: vec![acacia_terrain::StoredTerrainTile {
                coord: [0, 0],
                tile: wrong_id,
            }],
        };
        let aval = acacia_binary::binary_value::encode(&acacia_binary::to_value(&stored).unwrap()).unwrap();
        let target = acacia_asset::ImportTarget::standard("linux", acacia_asset::ImportRole::Client).unwrap();
        publish_import_output(
            dir.path(),
            &target,
            PublishedOutput {
                primary_asset_id: terrain_id,
                asset_id: terrain_id,
                subasset: None,
                type_name: TERRAIN_TYPE,
                dependencies: &[],
                references: &[],
            },
            "terrain.bin",
            &aval,
        );
        publish_import_output(
            dir.path(),
            &target,
            PublishedOutput {
                primary_asset_id: wrong_id,
                asset_id: wrong_id,
                subasset: None,
                type_name: TEXTURE_TYPE,
                dependencies: &[],
                references: &[],
            },
            "albedo.bin",
            b"fake-texture",
        );
        write_project_registry(
            dir.path(),
            &format!(
                "schema = {FIXTURE_REGISTRY_SCHEMA}\n\n\
                 [[assets]]\nid = \"{terrain_id}\"\npath = \"assets/terrain.acaciadata\"\n\
                 key = \"project://assets/terrain.acaciadata\"\ntype_name = \"{TERRAIN_TYPE}\"\n\
                 [assets.importer]\nimporter_id = \"acaciadata\"\n[assets.importer.settings]\n\n\
                 [[assets]]\nid = \"{wrong_id}\"\npath = \"assets/albedo.png\"\n\
                 key = \"project://assets/albedo.png\"\ntype_name = \"{TEXTURE_TYPE}\"\n\
                 [assets.importer]\nimporter_id = \"image\"\n[assets.importer.settings]\n"
            ),
        );
        let ctx = BuildContext::new(
            dir.path(),
            BuildProfile::Dev,
            TargetPlatform::Linux,
            RuntimeRole::Client,
            None,
        )
        .unwrap();
        let err = build_and_pack_content_groups(&ctx).expect_err("wrong-type tile must fail packing");
        let msg = err.to_string();
        assert!(msg.contains("terrain.acaciadata"), "error must name terrain: {msg}");
        assert!(msg.contains(ALBEDO_ID), "error must name tile id: {msg}");
        assert!(msg.contains(TEXTURE_TYPE), "error must name actual type: {msg}");
    }

    #[test]
    fn pack_fails_when_listed_tile_is_in_an_incompatible_content_group() {
        let dir = tempfile::tempdir().unwrap();
        let manifest_extra = format!(
            "\n[assets.labels]\n\
             terrain_lbl = [\"{TERRAIN_ID}\", \"{ALBEDO_ID}\"]\n\
             other_lbl = [\"{TILE_0_0_ID}\"]\n\n\
             [assets.content_groups.world_a]\n\
             labels = [\"terrain_lbl\"]\n\
             always_loaded = false\n\n\
             [assets.content_groups.world_b]\n\
             labels = [\"other_lbl\"]\n\
             always_loaded = false\n"
        );
        let entries = write_terrain_project(dir.path(), &manifest_extra, false);
        let err = match import_and_pack(dir.path(), RuntimeRole::Client, &entries) {
            Ok(_) => panic!("tile in separate non-always-loaded group must fail packing"),
            Err(err) => err,
        };
        let msg = err.to_string();
        assert!(msg.contains("terrain.acaciadata"), "error must name terrain: {msg}");
        assert!(msg.contains(TILE_0_0_ID), "error must name tile id: {msg}");
        assert!(msg.contains("world_a"), "error must name terrain group: {msg}");
        assert!(msg.contains("world_b"), "error must name tile group: {msg}");
    }

    #[test]
    fn pack_allows_listed_tile_in_same_or_always_loaded_content_group() {
        let dir = tempfile::tempdir().unwrap();
        let manifest_extra = format!(
            "\n[assets.labels]\n\
             terrain_lbl = [\"{TERRAIN_ID}\", \"{ALBEDO_ID}\", \"{TILE_0_0_ID}\"]\n\
             shared_lbl = [\"{TILE_1_0_ID}\"]\n\n\
             [assets.content_groups.world_a]\n\
             labels = [\"terrain_lbl\"]\n\
             always_loaded = false\n\n\
             [assets.content_groups.shared]\n\
             labels = [\"shared_lbl\"]\n\
             always_loaded = true\n"
        );
        let entries = write_terrain_project(dir.path(), &manifest_extra, true);
        let ctx = import_and_pack(dir.path(), RuntimeRole::Client, &entries).unwrap();
        let catalog = catalog_of(&ctx);
        assert!(catalog.resolve_id(TILE_0_0_ID.parse().unwrap()).is_some());
        assert!(catalog.resolve_id(TILE_1_0_ID.parse().unwrap()).is_some());
    }
}
