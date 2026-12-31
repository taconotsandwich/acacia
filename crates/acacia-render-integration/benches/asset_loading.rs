//! Instruction counts for what a running game asks of its packed content: the
//! catalog, single assets, scenes and their unload, and the frames in which
//! the loader and the scene runtime have nothing to do.
//!
//! The assets and scenes are asked of the player a build ships, booted without
//! a window over a data directory packed the way a build packs one. A wait for
//! the loader's workers sleeps long between two looks, so that waiting adds
//! next to nothing to a count.

use std::hint::black_box;
use std::path::PathBuf;
use std::time::Duration;

use acacia_app::{App, DefaultPlugins};
use acacia_benchmark_support::{Instructions, criterion_case, criterion_parameterized_cases};
use acacia_core::{Asset as AssetType, AssetId, AssetState};
use acacia_ecs::FixedTimestep;
use acacia_image::Texture;
use acacia_loader::{
    AssetLoaderPlugin, AssetServer, BinaryCatalog, Bytes, BytesLoader, Handle, LocalProvider, UntypedHandle,
};
use acacia_material::PbrMaterial;
use acacia_mesh::Mesh;
use acacia_node::{
    LoadedNodeOwner, LoadedNodeRegistry, NodePlugin, load_node_async, load_registered_node_file, unload_node,
};
use criterion::{Bencher, Criterion};
use tempfile::TempDir;
use uuid::Uuid;

#[path = "support/counted.rs"]
mod counted;
#[path = "support/level.rs"]
mod level;
#[path = "support/packed_game.rs"]
mod packed_game;

use counted::{count, frame};
use level::{level, material, mesh, shared_assets, texture};
use packed_game::{Asset, GAME_3D, PackedGame};

/// The level a case loads.
const LEVEL: u128 = 7;
/// The frames between two looks of the loader at its memory budget.
const BUDGET_FRAMES: usize = 30;

fn asset_id(index: usize) -> AssetId {
    AssetId::from_uuid(Uuid::from_u128(0x10_0000 + index as u128))
}

/// `count` assets of a few bytes each.
fn small_assets(count: usize) -> Vec<Asset> {
    (0..count)
        .map(|index| Asset {
            id: asset_id(index),
            type_name: Bytes::TYPE_NAME,
            key: format!("project://data/{index:05}.bytes"),
            dependencies: Vec::new(),
            bytes: index.to_le_bytes().to_vec(),
        })
        .collect()
}

/// Small assets in `levels`, the first alone at the top: each depends on `fan`
/// assets of its own in the level below.
fn dependent_assets(levels: u32, fan: usize) -> Vec<Asset> {
    let mut assets = small_assets((0..levels).map(|level| fan.pow(level)).sum());
    let count = assets.len();
    for (index, asset) in assets.iter_mut().enumerate() {
        let below = index * fan + 1..=index * fan + fan;
        asset.dependencies = below.filter(|&below| below < count).map(asset_id).collect();
    }
    assets
}

/// The loader alone over the packed `game`.
fn loader(game: &PackedGame) -> AssetServer {
    let mut server = AssetServer::new();
    server.register_loader(BytesLoader);
    server.add_catalog(open_catalog(game));
    server.add_provider(LocalProvider::new(game.file("")));
    server
}

/// Pack `assets` for a player with `packages` into a directory of their own.
fn pack(packages: &[&str], assets: &[Asset]) -> (TempDir, PackedGame) {
    let data = tempfile::tempdir().expect("a data directory");
    let game = PackedGame::pack(data.path().to_owned(), packages, assets, None);
    (data, game)
}

/// Wait for the load of `handle`, resolving dependencies as the loader's system
/// does each frame.
fn finish(server: &AssetServer, handle: &UntypedHandle) {
    loop {
        server.process_dependencies();
        match handle.state() {
            AssetState::NotLoaded | AssetState::Loading => std::thread::sleep(Duration::from_millis(20)),
            state => return assert_eq!(state, AssetState::Loaded),
        }
    }
}

/// Load every asset in `assets` and hold it. Few at a time are in flight, since
/// each has a thread to itself and the counting tool allows 500.
fn hold(app: &App, assets: &[Asset]) -> Vec<UntypedHandle> {
    let server = app.world.resource::<AssetServer>();
    let mut held = Vec::with_capacity(assets.len());
    for assets in assets.chunks(64) {
        let started = held.len();
        held.extend(
            assets
                .iter()
                .map(|asset| server.load_by_id_untyped(asset.id).expect("a packed asset")),
        );
        for handle in &held[started..] {
            finish(&server, handle);
        }
    }
    held
}

fn all_loaded(handles: &[UntypedHandle]) -> bool {
    handles.iter().all(|handle| handle.state() == AssetState::Loaded)
}

/// Count the load of the `wanted` assets, one after the other, in a game that
/// has loaded the assets they depend on. Loading anything else first would
/// leave the loader's thread freed memory, which it clears when a load uses it
/// again and which not every run uses.
fn load_assets<T: AssetType>(b: &mut Bencher<'_, Instructions>, dependencies: Vec<Asset>, wanted: Vec<Asset>) {
    let ids: Vec<_> = wanted.iter().map(|asset| asset.id).collect();
    let loaded = dependencies.len();
    let mut assets = dependencies;
    assets.extend(wanted);
    let (_data, game) = pack(GAME_3D, &assets);
    count(
        b,
        || {
            let app = game.boot();
            let held = hold(&app, &assets[..loaded]);
            (app, held)
        },
        |(app, _)| {
            let server = app.world.resource::<AssetServer>();
            let load = |&id| {
                let handle: Handle<T> = server.load(id);
                let handle = UntypedHandle::from_typed(&handle);
                finish(&server, &handle);
                handle
            };
            ids.iter().map(load).collect::<Vec<_>>()
        },
        |_, handles| assert!(handles.len() == ids.len() && all_loaded(handles)),
    );
}

/// A booted 3D game with a level packed beside its assets.
struct Scene {
    app: App,
    path: PathBuf,
    nodes: usize,
    held: Vec<UntypedHandle>,
    /// The packed files a load reads.
    _data: TempDir,
}

impl Scene {
    /// The level is not loaded, and the assets it draws are.
    fn packed(nodes: usize) -> Self {
        let assets = shared_assets();
        let (data, game) = pack(GAME_3D, &assets);
        let mut app = game.boot();
        let path = game.add_world(&app, "level.bin", &level(LEVEL, nodes));
        let held = hold(&app, &assets);
        frame(&mut app);
        Self {
            app,
            path,
            nodes,
            held,
            _data: data,
        }
    }

    fn loaded(nodes: usize) -> Self {
        let mut scene = Self::packed(nodes);
        scene.load();
        frame(&mut scene.app);
        scene
    }

    /// Load the level at once, as a script's `Nodes.Load` does.
    fn load(&mut self) {
        let bytes = std::fs::read(&self.path).expect("the packed level");
        let file = acacia_node::binary::read::read_binary(&bytes).expect("the level decodes");
        load_registered_node_file(&mut self.app.world, &self.path.display().to_string(), &file)
            .expect("the level loads");
    }

    /// Load the level in the background and activate it, as a script's
    /// `Nodes.LoadAsync` does.
    fn load_async(&mut self) {
        let path = self.path.display().to_string();
        let operation = load_node_async(&mut self.app.world, &path);
        while !operation.is_complete() {
            assert!(!operation.has_failed(), "the level loads");
            operation.allow_activation();
            frame(&mut self.app);
        }
    }

    fn unload(&mut self) {
        assert!(unload_node(&mut self.app.world, level(LEVEL, 0).header.id));
        frame(&mut self.app);
    }

    fn assert_loaded(&self, loaded: bool) {
        let world = &self.app.world;
        let nodes = world
            .entities()
            .filter(|&entity| world.get_component::<LoadedNodeOwner>(entity).is_some())
            .count();
        assert_eq!(nodes, if loaded { self.nodes } else { 0 });
        let registry = world.resource::<LoadedNodeRegistry>();
        assert_eq!(registry.is_loaded(level(LEVEL, 0).header.id), loaded);
        assert!(all_loaded(&self.held));
    }
}

/// The loader and the scene runtime alone, with `count` assets and `count`
/// nodes loaded.
fn idle_app(game: &PackedGame, assets: &[Asset]) -> (App, Vec<UntypedHandle>) {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    app.add_plugin(NodePlugin);
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(FixedTimestep::default());
    {
        let mut server = app.world.resource_mut::<AssetServer>();
        server.add_catalog(open_catalog(game));
        server.add_provider(LocalProvider::new(game.file("")));
    }
    let held = hold(&app, assets);
    let mut nodes = level(LEVEL, assets.len());
    for node in &mut nodes.nodes {
        node.components = Default::default();
    }
    load_registered_node_file(&mut app.world, "", &nodes).expect("the nodes load");
    for _ in 0..BUDGET_FRAMES {
        frame(&mut app);
    }
    (app, held)
}

fn open_catalog(game: &PackedGame) -> BinaryCatalog {
    let bytes = std::fs::read(game.file("catalog.bin")).expect("the packed catalog");
    BinaryCatalog::from_bytes(&bytes).expect("the catalog decodes")
}

fn suite(c: &mut Criterion<Instructions>) {
    if std::env::var_os("ACACIA_BENCH_RUN").is_none() {
        return;
    }
    let mut group = c.benchmark_group("asset_loading");
    criterion_case!(group, "loading.catalog.open.10000-assets", |b| {
        let (_data, game) = pack(&[], &small_assets(10_000));
        count(
            b,
            AssetServer::new,
            |server| server.add_catalog(open_catalog(&game)),
            |server, ()| assert!(server.has_catalog_entry(asset_id(9_999))),
        );
    });
    criterion_case!(group, "loading.catalog.find-1000-keys.10000-assets", |b| {
        let assets = small_assets(10_000);
        let (_data, game) = pack(&[], &assets);
        count(
            b,
            || {
                let mut server = AssetServer::new();
                server.add_catalog(open_catalog(&game));
                server
            },
            |server| {
                let keys = assets.iter().step_by(10).map(|asset| &asset.key);
                keys.filter(|key| black_box(server.key_to_id(key)).is_some()).count()
            },
            |_, &found| assert_eq!(found, 1_000),
        );
    });
    criterion_parameterized_cases!(
        group,
        [
            ("loading.meshes-16.2000-vertices", (16, 32)),
            ("loading.mesh.33000-vertices", (1, 128)),
        ],
        |b, &(count, rings)| load_assets::<Mesh>(
            b,
            Vec::new(),
            (0..count).map(|index| mesh(asset_id(index), rings)).collect()
        )
    );
    criterion_parameterized_cases!(
        group,
        [("loading.texture.1024", 1024), ("loading.texture.2048", 2048)],
        |b, &size| load_assets::<Texture>(b, Vec::new(), vec![texture(asset_id(0), size)])
    );
    criterion_case!(group, "loading.materials-64.textures-loaded", |b| {
        let assets = shared_assets();
        let textures: Vec<_> = assets
            .iter()
            .filter(|asset| asset.type_name == Texture::TYPE_NAME)
            .map(|asset| asset.id)
            .collect();
        let pairs = textures.as_chunks::<2>().0.iter().copied().cycle();
        let materials = pairs.take(64).enumerate();
        let materials = materials.map(|(index, pair)| material(asset_id(index), pair)).collect();
        load_assets::<PbrMaterial>(b, assets, materials);
    });
    criterion_parameterized_cases!(
        group,
        [
            ("loading.dependencies.chain-of-8", (8, 1)),
            ("loading.dependencies.tree-of-85", (4, 4)),
        ],
        |b, &(levels, fan)| {
            let assets = dependent_assets(levels, fan);
            let (_data, game) = pack(&[], &assets);
            count(
                b,
                || loader(&game),
                |server| {
                    let top = UntypedHandle::from_typed(&server.load::<Bytes>(asset_id(0)));
                    finish(server, &top);
                    top
                },
                |server, _| {
                    let handles = assets.iter().filter_map(|asset| server.get_untyped_handle(asset.id));
                    let handles: Vec<_> = handles.collect();
                    assert!(handles.len() == assets.len() && all_loaded(&handles));
                },
            );
        }
    );
    criterion_parameterized_cases!(
        group,
        [
            ("loading.scene.load.100-nodes", 100),
            ("loading.scene.load.5000-nodes", 5_000),
        ],
        |b, &nodes| count(
            b,
            || Scene::packed(nodes),
            Scene::load,
            |scene, ()| scene.assert_loaded(true)
        )
    );
    criterion_case!(group, "loading.scene.load-async.5000-nodes", |b| {
        count(
            b,
            || Scene::packed(5_000),
            Scene::load_async,
            |scene, ()| scene.assert_loaded(true),
        );
    });
    criterion_parameterized_cases!(
        group,
        [
            ("loading.scene.unload.100-nodes", 100),
            ("loading.scene.unload.5000-nodes", 5_000),
        ],
        |b, &nodes| count(
            b,
            || Scene::loaded(nodes),
            Scene::unload,
            |scene, ()| scene.assert_loaded(false)
        )
    );
    criterion_case!(group, "loading.idle-30-frames.1000-assets-and-nodes", |b| {
        let assets = small_assets(1_000);
        let (_data, game) = pack(&[], &assets);
        count(
            b,
            || idle_app(&game, &assets),
            |(app, _)| {
                for _ in 0..BUDGET_FRAMES {
                    frame(app);
                }
            },
            |(_, held), ()| assert!(all_loaded(held)),
        );
    });
    group.finish();
}

acacia_benchmark_support::instruction_group!(benches, suite);

fn main() {
    counted::use_one_worker();
    benches();
}
