// A role packs only the asset types its runtime loads: a dedicated server has
// no input and plays no sprite animation, so its catalog carries no input
// action maps and no sprite animation clips, while the client build of the
// same project keeps every asset.

// Every test builds a project, and a build refuses a package it is compiled
// without, so each is gated on the packages its project names.
#[cfg(all(
    feature = "acacia-input",
    feature = "acacia-animation2d",
    feature = "acacia-tilemap",
    feature = "acacia-physics2d"
))]
mod role_content {
    use super::*;

    const INPUT_MAP_TYPE: &str = acacia_input::INPUT_ACTION_MAP_ASSET_TYPE;
    const TEXTURE_TYPE: &str = "acacia.image.texture";
    const TILESET_TYPE: &str = "acacia.tilemap.tileset";
    const ATLAS_TYPE: &str = "acacia.render2d.textureatlas";
    const SPRITE_CLIP_TYPE: &str = "acacia.animation2d.spriteanimationclip";
    const NODE_ASSET_TYPE: &str = "acacia.node.nodeasset";
    #[cfg(any(
        feature = "acacia-tilemap3d",
        all(feature = "acacia-animation3d", feature = "acacia-rendering3d")
    ))]
    const MESH_TYPE: &str = "acacia.mesh.mesh";
    #[cfg(all(feature = "acacia-animation3d", feature = "acacia-rendering3d"))]
    const MATERIAL_TYPE: &str = "acacia.material.pbrmaterial";
    #[cfg(any(
        feature = "acacia-tilemap3d",
        all(feature = "acacia-animation3d", feature = "acacia-rendering3d")
    ))]
    const TILESET_3D_TYPE: &str = "acacia.tilemap.tileset3d";
    #[cfg(all(feature = "acacia-animation3d", feature = "acacia-rendering3d"))]
    const SKIN_TYPE: &str = "acacia.animation3d.skin";
    #[cfg(all(feature = "acacia-animation3d", feature = "acacia-rendering3d"))]
    const MORPH_TYPE: &str = "acacia.animation3d.morphtargetdata";

    const ALL_PACKAGES: &str = "[\"acacia-input\", \"acacia-rendering2d\", \"acacia-animation2d\", \
                                \"acacia-tilemap\", \"acacia-physics2d\"]";

    struct FixtureAsset {
        id: AssetId,
        path: &'static str,
        type_name: &'static str,
        importer: &'static str,
        payload: Vec<u8>,
        dependencies: Vec<AssetId>,
        references: Vec<AssetId>,
    }

    impl FixtureAsset {
        fn new(path: &'static str, type_name: &'static str, importer: &'static str) -> Self {
            Self {
                id: AssetId::new(),
                path,
                type_name,
                importer,
                payload: path.as_bytes().to_vec(),
                dependencies: Vec::new(),
                references: Vec::new(),
            }
        }

        fn depending_on(mut self, dependency: AssetId) -> Self {
            self.dependencies.push(dependency);
            self
        }

        /// Records `references` on the published output, as an import does
        /// for the asset ids a data asset's fields hold.
        #[cfg(feature = "acacia-tilemap3d")]
        fn referencing(mut self, references: &[AssetId]) -> Self {
            self.references.extend_from_slice(references);
            self
        }

        fn with_payload(mut self, payload: Vec<u8>) -> Self {
            self.payload = payload;
            self
        }
    }

    fn input_map_asset() -> FixtureAsset {
        let table: acacia_binary::Table = toml::from_str(
            r#"
type = "acacia.input.inputactionmap"
[maps.Gameplay.actions.Jump]
type = "Button"
[[maps.Gameplay.actions.Jump.bindings]]
scheme = "KeyboardMouse"
path = "Keyboard/Space"
"#,
        )
        .unwrap();
        let payload = acacia_binary::binary_value::encode(&acacia_binary::Value::Table(table)).unwrap();
        FixtureAsset::new("controls.acaciadata", INPUT_MAP_TYPE, "acaciadata").with_payload(payload)
    }

    fn fixture_assets() -> Vec<FixtureAsset> {
        vec![
            input_map_asset(),
            FixtureAsset::new("textures/hero.png", TEXTURE_TYPE, "image"),
            FixtureAsset::new("tiles/ground.acaciadata", TILESET_TYPE, "acaciadata"),
            FixtureAsset::new("tiles/ground.atlas", ATLAS_TYPE, "acaciadata"),
            FixtureAsset::new("sprites/walk.acaciadata", SPRITE_CLIP_TYPE, "acaciadata"),
        ]
    }

    fn build_context(root: &Path, role: RuntimeRole) -> BuildContext {
        BuildContext::new(root, BuildProfile::Dev, TargetPlatform::Linux, role, None).unwrap()
    }

    /// Writes a project enabling `packages` with every asset in one content
    /// group, then runs the content-group steps for `role`.
    fn build_project(
        root: &Path,
        role: RuntimeRole,
        packages: &str,
        assets: &[FixtureAsset],
    ) -> (BuildContext, Result<(), BuildError>) {
        let labelled = assets
            .iter()
            .map(|asset| format!("\"{}\"", asset.id))
            .collect::<Vec<_>>()
            .join(", ");
        std::fs::write(
            root.join("role-content.acaprj"),
            format!(
                "[project]\n[engine]\nversion = \"0.1.0\"\n\
                 [engine.packages]\nenabled = {packages}\n[assets.labels]\nall = [{labelled}]\n\
                 [assets.content_groups.core]\nlabels = [\"all\"]\ncompression = \"none\"\n"
            ),
        )
        .unwrap();
        std::fs::create_dir_all(root.join("assets")).unwrap();
        write_settings_file(
            root,
            "settings/project/input.acaciadata",
            "[input.schemes.KeyboardMouse]\nrequires=[\"Keyboard\",\"Mouse\"]\ndefault=true\n",
        );
        let target = acacia_asset::ImportTarget::standard("linux", role.into()).unwrap();
        let mut registry = format!("schema = {FIXTURE_REGISTRY_SCHEMA}\n\n");
        for asset in assets {
            let subasset = (asset.type_name == NODE_ASSET_TYPE).then_some("node.acacia");
            publish_import_output(
                root,
                &target,
                PublishedOutput {
                    primary_asset_id: asset.id,
                    asset_id: asset.id,
                    subasset,
                    type_name: asset.type_name,
                    dependencies: &asset.dependencies,
                    references: &asset.references,
                },
                &format!("{}.bin", asset.id),
                &asset.payload,
            );
            registry.push_str(&format!(
                "[[assets]]\nid = \"{id}\"\npath = \"assets/{path}\"\nkey = \"project://assets/{path}\"\n\
                 type_name = \"{type_name}\"\n[assets.importer]\nimporter_id = \"{importer}\"\n\
                 [assets.importer.settings]\n\n",
                id = asset.id,
                path = asset.path,
                type_name = asset.type_name,
                importer = asset.importer,
            ));
        }
        write_project_registry(root, &registry);
        let ctx = build_context(root, role);
        let result = (|| {
            step_copy_project_settings(&ctx)?;
            step_write_runtime_manifest(&ctx)?;
            build_and_pack_content_groups(&ctx)?;
            step_generate_catalog(&ctx)
        })();
        (ctx, result)
    }

    fn catalog_of(ctx: &BuildContext) -> BinaryCatalog {
        let bytes = std::fs::read(ctx.paths.product_dir().join("data/catalog.bin")).unwrap();
        BinaryCatalog::from_bytes(&bytes).unwrap()
    }

    fn cataloged_types(catalog: &BinaryCatalog, assets: &[FixtureAsset]) -> Vec<&'static str> {
        assets
            .iter()
            .filter(|asset| catalog.resolve_id(asset.id).is_some())
            .map(|asset| asset.type_name)
            .collect()
    }

    /// Each packed asset of `assets` with the assets its catalog entry
    /// depends on, all by path.
    #[cfg(all(feature = "acacia-animation3d", feature = "acacia-rendering3d"))]
    fn packed_dependencies(ctx: &BuildContext, assets: &[FixtureAsset]) -> Vec<(&'static str, Vec<&'static str>)> {
        let catalog = catalog_of(ctx);
        assets
            .iter()
            .filter_map(|asset| {
                let entry = catalog.resolve_id(asset.id)?;
                let dependencies = assets
                    .iter()
                    .filter(|candidate| entry.dependencies.contains(&candidate.id))
                    .map(|candidate| candidate.path)
                    .collect();
                Some((asset.path, dependencies))
            })
            .collect()
    }

    fn content_group_error(result: Result<(), BuildError>) -> crate::error::ContentGroupBuildError {
        match result.expect_err("the build must fail") {
            BuildError::ContentGroups(inner) => *inner,
            other => panic!("expected a ContentGroups error, got: {other:?}"),
        }
    }

    #[test]
    fn a_server_catalog_omits_the_asset_types_only_absent_packages_load() {
        let assets = fixture_assets();
        let client_dir = tempfile::tempdir().unwrap();
        let (client_ctx, client_result) = build_project(client_dir.path(), RuntimeRole::Client, ALL_PACKAGES, &assets);
        client_result.unwrap();
        let client = cataloged_types(&catalog_of(&client_ctx), &assets);
        assert_eq!(
            client,
            vec![INPUT_MAP_TYPE, TEXTURE_TYPE, TILESET_TYPE, ATLAS_TYPE, SPRITE_CLIP_TYPE]
        );

        let server_dir = tempfile::tempdir().unwrap();
        let (server_ctx, server_result) = build_project(server_dir.path(), RuntimeRole::Server, ALL_PACKAGES, &assets);
        server_result.unwrap();
        let server = cataloged_types(&catalog_of(&server_ctx), &assets);
        assert_eq!(server, vec![TEXTURE_TYPE, TILESET_TYPE, ATLAS_TYPE]);
    }

    #[test]
    fn a_non_node_asset_depending_on_an_excluded_type_fails_the_server_build() {
        let map = input_map_asset();
        let tileset = FixtureAsset::new("tiles/ground.acaciadata", TILESET_TYPE, "acaciadata").depending_on(map.id);
        let assets = vec![map, tileset];
        let dir = tempfile::tempdir().unwrap();
        let (_, result) = build_project(dir.path(), RuntimeRole::Server, ALL_PACKAGES, &assets);
        match content_group_error(result) {
            crate::error::ContentGroupBuildError::RoleExcludedDependency {
                asset,
                asset_type,
                dependency,
                dependency_type,
                role,
            } => {
                assert_eq!(asset, "assets/tiles/ground.acaciadata");
                assert_eq!(asset_type, TILESET_TYPE);
                assert_eq!(dependency, "assets/controls.acaciadata");
                assert_eq!(dependency_type, INPUT_MAP_TYPE);
                assert_eq!(role, "server");
            }
            other => panic!("expected RoleExcludedDependency, got: {other:?}"),
        }
    }

    /// A prefab that draws a skinned hero, and a tileset whose tile has a mesh
    /// with a level of detail. Both models name a texture in their settings.
    #[cfg(all(feature = "acacia-animation3d", feature = "acacia-rendering3d"))]
    fn hero_and_tiles() -> Vec<FixtureAsset> {
        let texture = FixtureAsset::new("stone.png", TEXTURE_TYPE, "image");
        let material = FixtureAsset::new("stone.acaciadata", MATERIAL_TYPE, "acaciadata").depending_on(texture.id);
        let hero = FixtureAsset::new("hero.glb", MESH_TYPE, "gltf").depending_on(texture.id);
        let skin = FixtureAsset::new("hero-skin.acaciadata", SKIN_TYPE, "acaciadata").depending_on(hero.id);
        let morph = FixtureAsset::new("hero-morph.acaciadata", MORPH_TYPE, "acaciadata").depending_on(hero.id);
        let prefab = FixtureAsset::new("hero.acacia", NODE_ASSET_TYPE, "node")
            .with_payload(node_with_roles("server"))
            .depending_on(hero.id)
            .depending_on(material.id)
            .depending_on(skin.id);
        let far_block = FixtureAsset::new("block-far.glb", MESH_TYPE, "gltf");
        let block = FixtureAsset::new("block.glb", MESH_TYPE, "gltf")
            .depending_on(texture.id)
            .depending_on(far_block.id);
        let tileset = FixtureAsset::new("blocks.acaciadata", TILESET_3D_TYPE, "acaciadata")
            .depending_on(block.id)
            .depending_on(material.id)
            .depending_on(texture.id);
        vec![texture, material, hero, skin, morph, prefab, far_block, block, tileset]
    }

    #[cfg(all(feature = "acacia-animation3d", feature = "acacia-tilemap3d"))]
    #[test]
    fn a_client_packs_every_mesh_with_every_edge() {
        let assets = hero_and_tiles();
        let dir = tempfile::tempdir().unwrap();
        let packages = "[\"acacia-animation3d\", \"acacia-tilemap3d\"]";
        let (ctx, result) = build_project(dir.path(), RuntimeRole::Client, packages, &assets);
        result.unwrap();
        assert_eq!(
            packed_dependencies(&ctx, &assets),
            [
                ("stone.png", vec![]),
                ("stone.acaciadata", vec!["stone.png"]),
                ("hero.glb", vec!["stone.png"]),
                ("hero-skin.acaciadata", vec!["hero.glb"]),
                ("hero-morph.acaciadata", vec!["hero.glb"]),
                (
                    "hero.acacia",
                    vec!["stone.acaciadata", "hero.glb", "hero-skin.acaciadata"]
                ),
                ("block-far.glb", vec![]),
                ("block.glb", vec!["stone.png", "block-far.glb"]),
                ("blocks.acaciadata", vec!["stone.png", "stone.acaciadata", "block.glb"]),
            ]
        );
    }

    #[cfg(all(feature = "acacia-animation3d", feature = "acacia-tilemap3d"))]
    #[test]
    fn a_server_packs_the_meshes_its_tiles_need_and_no_mesh_a_prefab_draws() {
        let assets = hero_and_tiles();
        let dir = tempfile::tempdir().unwrap();
        let packages = "[\"acacia-animation3d\", \"acacia-tilemap3d\"]";
        let (ctx, result) = build_project(dir.path(), RuntimeRole::Server, packages, &assets);
        result.unwrap();
        assert_eq!(
            packed_dependencies(&ctx, &assets),
            [
                ("hero-skin.acaciadata", vec![]),
                ("hero-morph.acaciadata", vec![]),
                ("hero.acacia", vec!["hero-skin.acaciadata"]),
                ("block-far.glb", vec![]),
                ("block.glb", vec!["block-far.glb"]),
                ("blocks.acaciadata", vec!["block.glb"]),
            ]
        );
    }

    #[cfg(all(feature = "acacia-animation3d", feature = "acacia-rendering3d"))]
    #[test]
    fn a_server_without_tilemaps_packs_a_skin_and_a_morph_target_without_their_mesh() {
        let assets = hero_and_tiles().into_iter().take(6).collect::<Vec<_>>();
        let dir = tempfile::tempdir().unwrap();
        let packages = "[\"acacia-animation3d\", \"acacia-rendering3d\"]";
        let (ctx, result) = build_project(dir.path(), RuntimeRole::Server, packages, &assets);
        result.unwrap();
        assert_eq!(
            packed_dependencies(&ctx, &assets),
            [
                ("hero-skin.acaciadata", vec![]),
                ("hero-morph.acaciadata", vec![]),
                ("hero.acacia", vec!["hero-skin.acaciadata"]),
            ]
        );
    }

    #[cfg(feature = "acacia-tilemap3d")]
    #[test]
    fn a_3d_tileset_depending_on_an_excluded_type_it_never_names_fails_the_server_build() {
        let map = input_map_asset();
        let tileset = FixtureAsset::new("blocks.acaciadata", TILESET_3D_TYPE, "acaciadata").depending_on(map.id);
        let assets = vec![map, tileset];
        let dir = tempfile::tempdir().unwrap();
        let packages = "[\"acacia-input\", \"acacia-tilemap3d\"]";
        let (_, result) = build_project(dir.path(), RuntimeRole::Server, packages, &assets);
        match content_group_error(result) {
            crate::error::ContentGroupBuildError::RoleExcludedDependency {
                asset, dependency_type, ..
            } => {
                assert_eq!(asset, "assets/blocks.acaciadata");
                assert_eq!(dependency_type, INPUT_MAP_TYPE);
            }
            other => panic!("expected RoleExcludedDependency, got: {other:?}"),
        }
    }

    #[test]
    fn a_client_with_input_disabled_and_maps_present_needs_the_package() {
        let assets = vec![input_map_asset()];
        let dir = tempfile::tempdir().unwrap();
        let (_, result) = build_project(dir.path(), RuntimeRole::Client, "[\"acacia-rendering2d\"]", &assets);
        match content_group_error(result) {
            crate::error::ContentGroupBuildError::AssetTypeNeedsPackage {
                path,
                type_name,
                packages,
            } => {
                assert_eq!(path, "assets/controls.acaciadata");
                assert_eq!(type_name, INPUT_MAP_TYPE);
                assert_eq!(packages, vec!["acacia-input".to_owned()]);
            }
            other => panic!("expected AssetTypeNeedsPackage, got: {other:?}"),
        }
    }

    #[test]
    fn a_server_node_loses_the_components_and_edges_outside_its_runtime_set() {
        let camera = importer_output(&authored_camera_node(2.5));
        let texture = FixtureAsset::new("textures/hero.png", TEXTURE_TYPE, "image");
        let packages = "[\"acacia-rendering2d\", \"acacia-physics2d\"]";
        let node = FixtureAsset::new("worlds/main.acacia", NODE_ASSET_TYPE, "node")
            .with_payload(camera)
            .depending_on(texture.id);
        let assets = vec![texture, node];
        let node_id = assets[1].id;

        let client_dir = tempfile::tempdir().unwrap();
        let (client_ctx, client_result) = build_project(client_dir.path(), RuntimeRole::Client, packages, &assets);
        client_result.unwrap();
        let client_catalog = catalog_of(&client_ctx);
        assert_eq!(client_catalog.resolve_id(node_id).unwrap().dependencies.len(), 1);

        let server_dir = tempfile::tempdir().unwrap();
        let (server_ctx, server_result) = build_project(server_dir.path(), RuntimeRole::Server, packages, &assets);
        server_result.unwrap();
        let server_catalog = catalog_of(&server_ctx);
        assert!(server_catalog.resolve_id(assets[0].id).is_none());
        assert!(server_catalog.resolve_id(node_id).unwrap().dependencies.is_empty());

        let group = server_ctx.paths.product_dir().join("data/groups/core.group");
        let (_, payload) = read_group_asset(&group, node_id);
        let packed = acacia_node::binary::read::read_binary(&payload).unwrap();
        assert!(
            packed.nodes.iter().all(|node| node.components.is_empty()),
            "Camera2D belongs to a package the server does not run: {:?}",
            packed.nodes.iter().map(|node| &node.components).collect::<Vec<_>>()
        );
    }

    /// No build packs an editor-only asset. A server's node drops its edge to
    /// one of a type the server does not load, as it drops any edge to that
    /// type; the client loads the type, so its build still refuses the edge.
    #[test]
    fn a_server_node_drops_its_edge_to_an_editor_only_asset_of_a_type_outside_the_role() {
        let mut map = input_map_asset();
        map.path = "Editor/controls.acaciadata";
        let node = FixtureAsset::new("worlds/main.acacia", NODE_ASSET_TYPE, "node")
            .with_payload(importer_output(&authored_camera_node(2.5)))
            .depending_on(map.id);
        let (map_id, node_id) = (map.id, node.id);
        let assets = vec![map, node];

        let server_dir = tempfile::tempdir().unwrap();
        let (server_ctx, server_result) = build_project(server_dir.path(), RuntimeRole::Server, ALL_PACKAGES, &assets);
        server_result.expect("a server drops a node's edge to an editor-only input map");
        let server_catalog = catalog_of(&server_ctx);
        assert!(server_catalog.resolve_id(map_id).is_none());
        assert!(server_catalog.resolve_id(node_id).unwrap().dependencies.is_empty());

        let client_dir = tempfile::tempdir().unwrap();
        let (_, client_result) = build_project(client_dir.path(), RuntimeRole::Client, ALL_PACKAGES, &assets);
        match content_group_error(client_result) {
            crate::error::ContentGroupBuildError::UnpackedDependency {
                asset_id, dependency, ..
            } => {
                assert_eq!((asset_id, dependency), (node_id, map_id));
            }
            other => panic!("expected UnpackedDependency, got: {other:?}"),
        }
    }

    #[test]
    fn a_server_running_only_tilemap_strips_the_camera_and_keeps_the_transform() {
        let node = FixtureAsset::new("worlds/main.acacia", NODE_ASSET_TYPE, "node")
            .with_payload(importer_output(&authored_camera_node(2.5)));
        let node_id = node.id;
        let assets = vec![node];
        let packages = "[\"acacia-rendering2d\", \"acacia-tilemap\"]";

        let dir = tempfile::tempdir().unwrap();
        let (ctx, result) = build_project(dir.path(), RuntimeRole::Server, packages, &assets);
        result.unwrap();
        assert!(ctx.runtime_includes("acacia-tilemap"));
        assert!(!ctx.runtime_includes("acacia-rendering2d"));

        let group = ctx.paths.product_dir().join("data/groups/core.group");
        let (_, payload) = read_group_asset(&group, node_id);
        let packed = acacia_node::binary::read::read_binary(&payload).unwrap();
        assert!(packed.nodes.iter().all(|node| node.transform_2d.is_some()));
        assert!(
            packed.nodes.iter().all(|node| node.components.is_empty()),
            "Camera2D belongs to rendering2d, which the server does not run"
        );
    }

    /// The bytes the node importer writes for a `Lamp`, its server-only child
    /// `Timer` and `Timer`'s child, which names `child_role`.
    fn node_with_roles(child_role: &str) -> Vec<u8> {
        let node = |name: &str, number: u8, parent: Option<u8>, role: &str| {
            let id = |number: u8| format!("f3000000-0000-0000-0000-00000000000{number}");
            let parent = parent.map(|parent| format!("parent = \"{}\"\n", id(parent)));
            format!(
                "[[node]]\nid = \"{}\"\nname = \"{name}\"\norder = 0\ndimension = \"general\"\n{}\
                 [node.components.NodeRole]\nrole = \"{role}\"\n",
                id(number),
                parent.unwrap_or_default()
            )
        };
        let text = format!(
            "[node_file]\nid = \"f3000000-0000-0000-0000-000000000000\"\nname = \"lamp\"\n\
             format_version = {NODE_FORMAT}\n{}{}{}",
            node("Lamp", 1, None, "any"),
            node("Timer", 2, Some(1), "server"),
            node("Bell", 3, Some(2), child_role),
        );
        importer_output(&acacia_node::parse_node_file(&text).unwrap())
    }

    #[test]
    fn a_node_asset_ships_without_the_nodes_of_the_other_role() {
        let imported = node_with_roles("server");
        let node = FixtureAsset::new("lamp.acacia", NODE_ASSET_TYPE, "node").with_payload(imported.clone());
        let node_id = node.id;
        let assets = [node];
        let shipped = |role| {
            let dir = tempfile::tempdir().unwrap();
            let (ctx, result) = build_project(dir.path(), role, "[]", &assets);
            result.unwrap();
            read_group_asset(&ctx.paths.product_dir().join("data/groups/core.group"), node_id).1
        };
        assert_eq!(shipped(RuntimeRole::Server), imported);
        let client = acacia_node::binary::read::read_binary(&shipped(RuntimeRole::Client)).unwrap();
        let names = client.nodes.iter().map(|node| &*node.name).collect::<Vec<_>>();
        assert_eq!(names, ["Lamp"]);
    }

    #[test]
    fn a_node_asset_with_a_node_no_role_holds_fails_both_builds() {
        let node = FixtureAsset::new("lamp.acacia", NODE_ASSET_TYPE, "node").with_payload(node_with_roles("client"));
        let assets = [node];
        for role in [RuntimeRole::Client, RuntimeRole::Server] {
            let dir = tempfile::tempdir().unwrap();
            let (_, result) = build_project(dir.path(), role, "[]", &assets);
            match content_group_error(result) {
                crate::error::ContentGroupBuildError::UnpackableImportedNode { asset_path, issues } => {
                    assert_eq!(asset_path, "assets/lamp.acacia");
                    assert_eq!(issues.len(), 1, "{issues:?}");
                    assert!(issues[0].contains("'Bell'") && issues[0].contains("'Timer'"), "{issues:?}");
                }
                other => panic!("expected UnpackableImportedNode, got: {other:?}"),
            }
        }
    }

    /// The published bytes of a data asset of `type_name` with `fields` after
    /// its type header: what the `.acaciadata` importer writes for a type no
    /// package imports, and a managed importer for an `AcaciaDataAsset`.
    #[cfg(feature = "acacia-tilemap3d")]
    fn data_asset_payload(type_name: &str, fields: &str) -> Vec<u8> {
        let table: acacia_binary::Table = toml::from_str(&format!("type = \"{type_name}\"\n{fields}")).unwrap();
        acacia_binary::binary_value::encode(&acacia_binary::Value::Table(table)).unwrap()
    }

    /// Meshes no node or tileset asks for, an input map, and two data assets
    /// that reference each other. The quest names a mesh in a field, in a
    /// struct, in a list and as a dictionary value, beside an unset reference,
    /// an id the project does not have, the path of the spare mesh and the
    /// input map; the journal names one more mesh. Each data asset's record
    /// lists the ids its fields hold, as the `.acaciadata` import writes it.
    #[cfg(feature = "acacia-tilemap3d")]
    fn quest_and_journal() -> Vec<FixtureAsset> {
        let mesh = |path| FixtureAsset::new(path, MESH_TYPE, "gltf");
        let [lamp, chest, door, bell, key, spare] = [
            "meshes/lamp.glb",
            "meshes/chest.glb",
            "meshes/door.glb",
            "meshes/bell.glb",
            "meshes/key.glb",
            "meshes/spare.glb",
        ]
        .map(mesh);
        let map = input_map_asset();
        let quest = FixtureAsset::new("quest.acaciadata", "QuestData", "acaciadata");
        let journal = FixtureAsset::new("journal.acaciadata", "JournalData", "acaciadata");
        let gone = AssetId::new();
        let quest_fields = format!(
            "title = \"Find the lamp\"\nicon = \"{}\"\nnone = \"{}\"\nunset = \"\"\ngone = \"{}\"\n\
             spare = \"assets/meshes/spare.glb\"\ncontrols = \"{}\"\njournal = \"{}\"\nstages = [\"{}\"]\n\
             \n[reward]\nitem = \"{}\"\n\n[portraits]\nhero = \"{}\"\n",
            lamp.id,
            AssetId::NIL,
            gone,
            map.id,
            journal.id,
            chest.id,
            door.id,
            bell.id,
        );
        let quest_references = [lamp.id, gone, map.id, journal.id, chest.id, door.id, bell.id];
        let journal_fields = format!("quest = \"{}\"\nprop = \"{}\"\n", quest.id, key.id);
        let journal_references = [quest.id, key.id];
        let quest = quest
            .with_payload(data_asset_payload("QuestData", &quest_fields))
            .referencing(&quest_references);
        let journal = journal
            .with_payload(data_asset_payload("JournalData", &journal_fields))
            .referencing(&journal_references);
        vec![lamp, chest, door, bell, key, spare, map, quest, journal]
    }

    #[cfg(feature = "acacia-tilemap3d")]
    #[test]
    fn a_server_packs_the_assets_its_data_assets_reference() {
        let assets = quest_and_journal();
        let packages = "[\"acacia-input\", \"acacia-tilemap3d\"]";
        let packed = |role| {
            let dir = tempfile::tempdir().unwrap();
            let (ctx, result) = build_project(dir.path(), role, packages, &assets);
            result.unwrap();
            let catalog = catalog_of(&ctx);
            assets
                .iter()
                .filter_map(|asset| Some((asset.path, catalog.resolve_id(asset.id)?.dependencies.len())))
                .collect::<Vec<_>>()
        };

        assert_eq!(
            packed(RuntimeRole::Server),
            [
                ("meshes/lamp.glb", 0),
                ("meshes/chest.glb", 0),
                ("meshes/door.glb", 0),
                ("meshes/bell.glb", 0),
                ("meshes/key.glb", 0),
                ("quest.acaciadata", 0),
                ("journal.acaciadata", 0),
            ],
            "a reference keeps its asset in the catalog without becoming a dependency the loader waits for"
        );
        assert_eq!(
            packed(RuntimeRole::Client),
            [
                ("meshes/lamp.glb", 0),
                ("meshes/chest.glb", 0),
                ("meshes/door.glb", 0),
                ("meshes/bell.glb", 0),
                ("meshes/key.glb", 0),
                ("meshes/spare.glb", 0),
                ("controls.acaciadata", 0),
                ("quest.acaciadata", 0),
                ("journal.acaciadata", 0),
            ]
        );
    }
}
