//! A packed game on disk and the player that boots it without a window or a
//! graphics device.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use acacia_app::App;
use acacia_asset::encode_asset_group;
use acacia_core::{AssetId, DevicePreference, PackCompression, SoftwareAdapterPolicy};
use acacia_loader::catalog::{CatalogEntry, GroupDescriptor, GroupId};
use acacia_loader::{BinaryCatalog, GraphicsManifest, RendererManifest, RuntimeManifest, binary_manifest};
use acacia_node::{NodeComponentRegistry, NodeFile, canonicalize_node_components};
use acacia_runtime::{AppBoot, build_app, launch_values};

/// The engine packages of a 3D game, as `sample-3d-minimal` selects them.
pub const GAME_3D: &[&str] = &["acacia-rendering3d"];

/// One asset as the importer leaves it for the build to pack.
pub struct Asset {
    pub id: AssetId,
    pub type_name: &'static str,
    pub key: String,
    pub dependencies: Vec<AssetId>,
    pub bytes: Vec<u8>,
}

/// A packed game, known by the data directory a build leaves beside a player.
pub struct PackedGame {
    pub data: PathBuf,
}

impl PackedGame {
    /// Pack `assets` into one LZ4 group in `data`, the default of a build, and
    /// name `world` as the startup world when there is one.
    pub fn pack(data: PathBuf, packages: &[&str], assets: &[Asset], world: Option<&NodeFile>) -> Self {
        let game = Self { data };
        game.write("runtime.bin", &manifest(packages, None));
        game.write_assets(assets);
        if let Some(world) = world {
            let packed = game.add_world(&game.boot(), "startup.bin", world);
            let name = packed.file_name().and_then(|name| name.to_str());
            game.write("runtime.bin", &manifest(packages, name));
        }
        game
    }

    pub fn file(&self, name: &str) -> PathBuf {
        self.data.join(name)
    }

    /// Pack `world` with the component descriptors `player` registers.
    pub fn add_world(&self, player: &App, name: &str, world: &NodeFile) -> PathBuf {
        let registry = player.world.resource::<NodeComponentRegistry>();
        let (world, issues) = canonicalize_node_components(world, &registry);
        assert!(issues.is_empty(), "the world names unknown components: {issues:?}");
        let bytes = acacia_node::binary::write::write_binary(&world).expect("the world packs");
        self.write(name, &bytes);
        self.file(name)
    }

    /// Boot the game to the point where its first frame can run.
    pub fn boot(&self) -> App {
        let arguments = ["player", "--set", "instance.view=headless"].map(OsString::from);
        let values = launch_values([], arguments).expect("valid launch values");
        build_app(AppBoot::at(&self.data).launch_values(values)).expect("the game boots")
    }

    fn write(&self, name: impl AsRef<Path>, bytes: &[u8]) {
        std::fs::write(self.data.join(name), bytes).expect("a writable data directory");
    }

    fn write_assets(&self, assets: &[Asset]) {
        let compression = PackCompression::Lz4;
        let compressed: Vec<_> = assets
            .iter()
            .map(|asset| acacia_loader::compress(&asset.bytes, compression).expect("the asset compresses"))
            .collect();
        let inputs: Vec<_> = assets
            .iter()
            .zip(&compressed)
            .map(|(asset, bytes)| (asset.id, bytes.as_slice()))
            .collect();
        let group = encode_asset_group(compression, &inputs).expect("the group encodes");
        let entries: Vec<_> = assets
            .iter()
            .zip(group.records())
            .map(|(asset, record)| CatalogEntry {
                asset_id: asset.id,
                type_name: asset.type_name.to_owned(),
                content_group: GroupId(0),
                offset: record.offset,
                compressed_size: record.compressed_size,
                uncompressed_size: asset.bytes.len() as u32,
                dependencies: asset.dependencies.clone(),
                keys: vec![asset.key.clone()],
                labels: Vec::new(),
            })
            .collect();
        let descriptor = GroupDescriptor {
            id: GroupId(0),
            file: "default.group".to_owned(),
            compression,
            always_loaded: false,
        };
        self.write("default.group", group.as_bytes());
        let catalog = BinaryCatalog::encode(&entries, &[descriptor]).expect("the catalog encodes");
        self.write("catalog.bin", &catalog);
    }
}

fn manifest(packages: &[&str], startup_world: Option<&str>) -> Vec<u8> {
    binary_manifest::encode(&RuntimeManifest {
        engine_identity: acacia_engine_identity::compiled(),
        project_name: "Packed game".to_owned(),
        save_name: "packed-game".to_owned(),
        startup_world: None,
        startup_node_bin: startup_world.map(str::to_owned),
        engine_packages: packages.iter().map(|package| (*package).to_owned()).collect(),
        project_settings: Vec::new(),
        graphics: GraphicsManifest {
            device_preference: DevicePreference::Auto,
            software_adapter: SoftwareAdapterPolicy::Forbid,
        },
        max_save_slots: 10,
        persistence_encryption: "none".to_owned(),
        persistence_integrity: "none".to_owned(),
        persistence_secret_key_env: None,
        embedded_native_plugins: Vec::new(),
        native_plugins: Vec::new(),
        launch: Vec::new(),
        renderers: RendererManifest::default(),
    })
    .expect("the manifest encodes")
}
