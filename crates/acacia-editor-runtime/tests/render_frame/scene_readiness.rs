use super::*;
use acacia_loader::{
    AssetProvider, AssetServer, CatalogEntry, GroupDescriptor, MemoryProvider, TomlCatalog,
};

const CSS_ID: &str = "66666666-6666-4666-8666-666666666666";
const CSS: &[u8] =
    b"#hud-panel { width: 16px; height: 8px; margin: 2px; background-color: #ffff00; }";

struct DelayedAssets(MemoryProvider);

impl AssetProvider for DelayedAssets {
    fn can_serve(&self, group: &GroupDescriptor, entry: &CatalogEntry) -> bool {
        self.0.can_serve(group, entry)
    }

    fn fetch(
        &self,
        group: &GroupDescriptor,
        entry: &CatalogEntry,
    ) -> Result<Vec<u8>, acacia_loader::AssetError> {
        if entry.asset_id.to_string() == CSS_ID || entry.asset_id.to_string() == ATLAS_ID {
            std::thread::sleep(Duration::from_millis(300));
        }
        self.0.fetch(group, entry)
    }
}

fn assets() -> (TomlCatalog, DelayedAssets) {
    let mut assets = fixture_assets();
    assets
        .iter_mut()
        .find(|asset| asset.id.to_string() == HUD_ID)
        .unwrap()
        .bytes = compiled_ui_document(
        "<html><head><link rel=stylesheet href=skin.css></head><body><panel id=hud-panel></panel></body></html>",
    );
    assets.push(ImportedAsset {
        id: CSS_ID.parse().unwrap(),
        type_name: acacia_ui::CascadingStyleSheets::TYPE_NAME,
        bytes: CSS.to_vec(),
    });
    let mut catalog =
        "schema = 1\n[[groups]]\nid = 0\nfile = \"delayed-content\"\ncompression = \"none\"\n"
            .to_owned();
    let mut provider = MemoryProvider::new();
    for asset in assets {
        let key = if asset.id.to_string() == CSS_ID {
            "project://assets/skin.css".to_owned()
        } else {
            format!("project://{}", source_path(&asset))
        };
        let dependencies = "[]";
        catalog.push_str(&format!(
            "\n[[entries]]\nasset_id = \"{}\"\ntype_name = \"{}\"\ncontent_group = 0\noffset = 0\ncompressed_size = {}\nuncompressed_size = {}\nkeys = [\"{key}\"]\ndependencies = {dependencies}\n",
            asset.id, asset.type_name, asset.bytes.len(), asset.bytes.len(),
        ));
        provider.insert(asset.id, asset.bytes);
    }
    (
        TomlCatalog::from_toml(&catalog).unwrap(),
        DelayedAssets(provider),
    )
}

fn read_frame(app: &mut acacia_app::App) -> Vec<u8> {
    app.update();
    let gpu = app.world.resource::<GpuDevice>().clone();
    let frame = app.world.resource::<FrameTarget>();
    let textures = app.world.resource::<TextureStore>();
    pollster::block_on(read_texture_rgba8(
        &gpu,
        textures.texture(frame.texture).unwrap(),
        WIDTH,
        HEIGHT,
    ))
}

#[test]
fn the_first_player_frame_has_its_external_stylesheet_and_sprite_atlas() {
    let _guard = one_render_at_a_time();
    let Some(device) = gpu_or_skip(GpuDevice::new_with_config(&super::super::graphics_config()))
    else {
        return;
    };
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("project");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(
        project.join("acacia.toml"),
        project_manifest(
            "scene-readiness",
            &[
                "acacia-core",
                "acacia-window",
                "acacia-rendering2d",
                "acacia-ui",
            ],
        ),
    )
    .unwrap();
    let data = temp.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    let manifest = RuntimeManifest {
        engine_identity: acacia_engine_identity::compiled(),
        project_name: "Scene readiness".into(),
        startup_world: None,
        startup_node_bin: None,
        engine_packages: vec![
            "acacia-core".into(),
            "acacia-window".into(),
            "acacia-rendering2d".into(),
            "acacia-ui".into(),
        ],
        project_settings: Vec::new(),
        graphics: GraphicsManifest {
            device_preference: GraphicsPreference::Auto,
            software_adapter: ManifestAdapterPolicy::Forbid,
        },
        max_save_slots: 10,
        persistence_encryption: "none".into(),
        persistence_integrity: "none".into(),
        persistence_secret_key_env: None,
        embedded_native_plugins: Vec::new(),
        native_plugins: Vec::new(),
        renderers: Default::default(),
    };
    std::fs::write(
        data.join("runtime.bin"),
        acacia_loader::binary_manifest::encode(&manifest).unwrap(),
    )
    .unwrap();
    std::fs::write(
        data.join("catalog.bin"),
        acacia_loader::BinaryCatalog::encode(&[], &[]).unwrap(),
    )
    .unwrap();
    let shaders = Arc::new(
        acacia_shader::ShaderLibrary::decode(include_bytes!(env!(
            "ACACIA_EDITOR_RUNTIME_SHADER_LIBRARY_PATH"
        )))
        .unwrap(),
    );
    let mut app = acacia_runtime::build_app(
        acacia_runtime::AppBoot::at(&data)
            .graphics(acacia_runtime::PlayerGraphics::Device { device, shaders })
            .prepare(|app, _| {
                let (catalog, provider) = assets();
                {
                    let server = app.world.resource_mut::<AssetServer>();
                    server.add_catalog(catalog);
                    server.add_provider(provider);
                }
                let (world, issues) = canonicalize_node_components(
                    &parity_world(),
                    &app.world.resource::<NodeComponentRegistry>(),
                );
                assert!(issues.is_empty(), "{issues:?}");
                load_node_file_into_world(&mut app.world, &world)
                    .map_err(|error| error.to_string())?;
                let primary = {
                    let window = app.world.resource_mut::<WindowState>();
                    window.width = WIDTH;
                    window.height = HEIGHT;
                    window.clone()
                };
                app.world
                    .resource_mut::<Windows>()
                    .sync_primary_state(&primary);
                app.world.insert_resource(ScreenSize {
                    width: WIDTH,
                    height: HEIGHT,
                });
                let device = app.world.resource::<GpuDevice>().clone();
                let target = FrameTargetDescriptor::game_view(WIDTH, HEIGHT)
                    .with_debug_readback()
                    .create(&device, app.world.resource_mut::<TextureStore>());
                app.world.insert_resource(target);
                Ok(())
            }),
    )
    .unwrap();
    let first = read_frame(&mut app);
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let server = app.world.resource::<AssetServer>();
        server.process_dependencies();
        let ready = [TEXTURE_ID, ATLAS_ID, SPRITE_ID, HUD_ID, CSS_ID]
            .iter()
            .all(|id| {
                server
                    .get_untyped_handle(id.parse().unwrap())
                    .is_some_and(|handle| handle.state() == acacia_loader::HandleState::Loaded)
            });
        if ready {
            break;
        }
        assert!(Instant::now() < deadline, "fixture assets never loaded");
        std::thread::sleep(Duration::from_millis(1));
    }
    let loaded = read_frame(&mut app);
    let stable = read_frame(&mut app);
    app.shutdown().unwrap();
    assert_eq!(loaded, stable, "the loaded fixture must be static");
    assert!(
        loaded
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[0] > 240 && pixel[1] > 240 && pixel[2] < 20),
        "the external sheet must paint the yellow panel"
    );
    assert_same_frame("the first player frame", &first, &loaded);
}
