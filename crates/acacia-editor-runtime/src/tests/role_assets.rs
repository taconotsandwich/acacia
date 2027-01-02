//! A game in Play is served the imported assets with the dependencies that a
//! build of its role packs: a dedicated server waits for no material or mesh
//! its build would leave behind, and still fails where its build would.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use acacia_asset::{
    AssetKey, ImportActionIdentity, ImportAssetDependency, ImportPrimaryInput, ImportRecord, ImportTarget,
    ImporterActionIdentity, ImporterImplementation, ImporterSettings, ManifestOutput, ProjectImportStore, hash_bytes,
};
use acacia_core::{Asset, AssetState};
use acacia_editor_play::PlayLaunchValue;
use acacia_loader::{AssetError, AssetServer, Text, UntypedHandle};
use acacia_node::NodeAsset;

use super::server_role::project_with;
use super::*;

const MATERIAL: &str = "acacia.material.pbrmaterial";
const MESH: &str = "acacia.mesh.mesh";
const NODE: &str = NodeAsset::TYPE_NAME;
const SKIN: &str = "acacia.animation3d.skin";
const TEXTURE: &str = "acacia.image.texture";
const TILESET: &str = "acacia.tilemap.tileset3d";
const VIDEO: &str = "acacia.video.videoclip";

const PACKAGES: &[&str] = &["acacia-animation3d", "acacia-rendering3d", "acacia-tilemap3d"];

/// The packages of [`PACKAGES`] a server runs, as its image links them.
const SERVER_PACKAGES: &[&str] = &["acacia-core", "acacia-animation3d", "acacia-tilemap3d"];

/// An imported asset: its file, its type, its bytes and the files it depends
/// on, which come before it.
type Imported = (&'static str, &'static str, Vec<u8>, &'static [&'static str]);

/// Publish `assets` in `project`'s editor import, as an editor does on every
/// change of a source, and answer their ids.
fn publish(project: &Path, assets: &[Imported]) -> Vec<AssetId> {
    let target = ImportTarget::editor();
    let mut write = ProjectImportStore::begin_write(project).unwrap();
    let savepoint = write.begin_savepoint().unwrap();
    let staged: Vec<_> = assets
        .iter()
        .enumerate()
        .map(|(index, (_, _, bytes, _))| {
            let path = savepoint.output_dir().join(format!("{index}.bin"));
            std::fs::write(&path, bytes).unwrap();
            path
        })
        .collect();
    let prepared = savepoint.prepare(&staged).unwrap();
    let objects: Vec<_> = prepared
        .outputs()
        .map(|output| output.object_sha256().clone())
        .collect();
    let ids: Vec<_> = assets
        .iter()
        .map(|(path, type_name, ..)| write.registry_mut().register_authored_source(path, *type_name).unwrap())
        .collect();
    let id_of = |file: &&str| ids[assets.iter().position(|(path, ..)| path == file).unwrap()];
    for ((path, type_name, bytes, dependencies), (id, object)) in assets.iter().zip(ids.iter().zip(objects)) {
        let dependencies: Vec<AssetId> = dependencies.iter().map(id_of).collect();
        let declared = dependencies
            .iter()
            .map(|dependency| ImportAssetDependency::new(*dependency, None, Vec::new()).unwrap())
            .collect();
        let importer = ImporterActionIdentity::new(
            "test",
            "1",
            "1",
            "acacia-editor-runtime-tests",
            "acacia-test-engine",
            ImporterImplementation::BuiltIn,
        );
        let action = ImportActionIdentity::new(
            ImportPrimaryInput::new(*id, AssetKey::project(*path).unwrap(), hash_bytes(bytes)).unwrap(),
            Vec::new(),
            declared,
            ImporterSettings::empty(),
            target.clone(),
            importer.unwrap(),
        );
        write
            .manifest_mut(&target)
            .upsert(ImportRecord {
                action: action.unwrap(),
                outputs: vec![ManifestOutput {
                    asset_id: *id,
                    subasset: None,
                    type_name: (*type_name).to_owned(),
                    object_sha256: object,
                    dependencies,
                    references: Vec::new(),
                }],
            })
            .unwrap();
    }
    write.publish_savepoint(prepared).unwrap();
    write.commit().unwrap();
    ids
}

fn unread(file: &'static str, type_name: &'static str, dependencies: &'static [&'static str]) -> Imported {
    (file, type_name, file.as_bytes().to_vec(), dependencies)
}

/// A session of `role` in `project`, whose client plays without a view.
fn enter(role: RuntimeRole, project: &Path) -> RuntimePlayBackend {
    let world = node_world_at(0.0);
    let mut backend = match role {
        RuntimeRole::Client => RuntimePlayBackend::new(PACKAGES),
        RuntimeRole::Server => RuntimePlayBackend::new_server(SERVER_PACKAGES),
    };
    backend
        .enter(PlaySessionStart {
            launch_values: &[PlayLaunchValue::new("instance.view", "headless")],
            ..PlaySessionStart::new(&world, project)
        })
        .unwrap();
    backend
}

fn assets(backend: &RuntimePlayBackend) -> impl std::ops::Deref<Target = AssetServer> {
    backend.play_session().unwrap().world().resource::<AssetServer>()
}

/// Step the game until `done`.
fn step_until(backend: &mut RuntimePlayBackend, what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "{what} did not happen");
        backend.step(1).unwrap();
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Load `id` in the running game, whatever comes of it.
fn load(backend: &mut RuntimePlayBackend, id: AssetId) -> UntypedHandle {
    let handle = assets(backend).load_by_id_untyped(id).unwrap();
    step_until(backend, "the end of the load", || handle.state() != AssetState::Loading);
    handle
}

fn prefab_at(height: f32, dependencies: &'static [&'static str]) -> [Imported; 4] {
    let bytes = acacia_node::binary::write::write_binary(&node_world_at(height)).unwrap();
    [
        unread("assets/stone.png", TEXTURE, &[]),
        unread("assets/stone.acaciadata", MATERIAL, &["assets/stone.png"]),
        unread("assets/block.glb", MESH, &["assets/stone.png"]),
        ("assets/post.acacia", NODE, bytes, dependencies),
    ]
}

/// The prefab draws a mesh with a material. A server's nodes lack the
/// components that draw, and its program has no loader for either asset.
#[test]
fn a_server_session_loads_a_prefab_that_draws_and_its_next_edit() {
    let project = project_with(PACKAGES);
    let first = prefab_at(1.0, &["assets/block.glb"]);
    let post = publish(project.path(), &first)[3];
    let mut server = enter(RuntimeRole::Server, project.path());

    let handle = load(&mut server, post);
    assert_eq!(handle.state(), AssetState::Loaded, "{:?}", handle.error());
    let prefab = assets(&server).load::<NodeAsset>(post);
    assert_eq!(
        node_y(acacia_node::engine::node_asset_file(&prefab.get().unwrap())),
        1.0
    );

    let edited = prefab_at(2.0, &["assets/block.glb", "assets/stone.acaciadata"]);
    publish(project.path(), &edited);
    server.refresh_imports().unwrap();
    step_until(&mut server, "the reload of the edited prefab", || {
        node_y(acacia_node::engine::node_asset_file(&prefab.get().unwrap())) == 2.0
    });
    assert_eq!(prefab.state(), AssetState::Loaded);
    assert_eq!(assets(&server).dependencies_of(post), []);
    server.exit().unwrap();
}

/// A prefab with a skinned hero, and a tileset whose tile has a mesh.
fn hero_and_tiles() -> [Imported; 7] {
    [
        unread("assets/stone.png", TEXTURE, &[]),
        unread("assets/stone.acaciadata", MATERIAL, &["assets/stone.png"]),
        unread("assets/hero.glb", MESH, &["assets/stone.png"]),
        unread("assets/hero-skin.acaciadata", SKIN, &["assets/hero.glb"]),
        unread(
            "assets/hero.acacia",
            NODE,
            &[
                "assets/stone.acaciadata",
                "assets/hero.glb",
                "assets/hero-skin.acaciadata",
            ],
        ),
        unread("assets/block.glb", MESH, &["assets/stone.png"]),
        unread(
            "assets/blocks.acaciadata",
            TILESET,
            &["assets/stone.png", "assets/stone.acaciadata", "assets/block.glb"],
        ),
    ]
}

/// The files each asset of [`hero_and_tiles`] depends on in a session of
/// `role`.
fn served_dependencies(role: RuntimeRole) -> [BTreeSet<&'static str>; 7] {
    let project = project_with(PACKAGES);
    let imported = hero_and_tiles();
    let ids = publish(project.path(), &imported);
    let mut backend = enter(role, project.path());
    let served = std::array::from_fn(|index| {
        assets(&backend)
            .dependencies_of(ids[index])
            .iter()
            .map(|dependency| imported[ids.iter().position(|id| id == dependency).unwrap()].0)
            .collect()
    });
    backend.exit().unwrap();
    served
}

#[test]
fn a_client_session_is_served_every_dependency() {
    let imported = hero_and_tiles().map(|(.., dependencies)| dependencies.iter().copied().collect());
    assert_eq!(served_dependencies(RuntimeRole::Client), imported);
}

#[test]
fn a_server_session_is_served_the_dependencies_its_build_packs() {
    let packed: [&[&str]; 7] = [
        &[],
        &["assets/stone.png"],
        &[],
        &[],
        &["assets/hero-skin.acaciadata"],
        &[],
        &["assets/block.glb"],
    ];
    assert_eq!(
        served_dependencies(RuntimeRole::Server),
        packed.map(|files| files.iter().copied().collect())
    );
}

/// The server's build refuses this project: a text needs a texture, which no
/// package lets a server's text do without, and the package that loads the
/// prefab's video is disabled.
#[test]
fn a_server_session_fails_the_assets_its_build_would_refuse() {
    let project = project_with(PACKAGES);
    let prefab = acacia_node::binary::write::write_binary(&node_world_at(1.0)).unwrap();
    let ids = publish(
        project.path(),
        &[
            unread("assets/stone.png", TEXTURE, &[]),
            unread("assets/notes.txt", Text::TYPE_NAME, &["assets/stone.png"]),
            unread("assets/intro.mp4", VIDEO, &[]),
            ("assets/screen.acacia", NODE, prefab, &["assets/intro.mp4"]),
        ],
    );
    let mut server = enter(RuntimeRole::Server, project.path());
    for (id, missing) in [(ids[1], TEXTURE), (ids[3], VIDEO)] {
        let handle = load(&mut server, id);
        assert_eq!(handle.state(), AssetState::Failed, "{missing}");
        let error = handle.error().unwrap();
        assert!(
            matches!(&*error, AssetError::NoLoader(message) if message.contains(missing)),
            "{error}"
        );
    }
    server.exit().unwrap();
}

struct StubTexture;
impl acacia_core::Resource for StubTexture {}
impl Asset for StubTexture {
    const TYPE_NAME: &'static str = TEXTURE;
}

struct StubTextureLoader;
impl acacia_loader::AssetLoader for StubTextureLoader {
    type Asset = StubTexture;
    fn load(&self, _bytes: &[u8], _ctx: &mut acacia_loader::LoadContext) -> Result<StubTexture, AssetError> {
        Ok(StubTexture)
    }
    fn extensions(&self) -> &[&str] {
        &["png"]
    }
}

/// Direct requests for an asset outside the server role return `NotFound`,
/// while a packed asset that depends on it through a non-dropped edge still
/// fails with `NoLoader` naming the missing type, a packed asset whose
/// dependency edge is dropped still loads, and a client session of the same
/// project loads both.
#[test]
fn a_server_session_returns_not_found_for_direct_outside_role_assets() {
    let project = project_with(PACKAGES);
    let prefab = acacia_node::binary::write::write_binary(&node_world_at(1.0)).unwrap();
    let ids = publish(
        project.path(),
        &[
            unread("assets/stone.png", TEXTURE, &[]),
            unread("assets/notes.txt", Text::TYPE_NAME, &["assets/stone.png"]),
            ("assets/post.acacia", NODE, prefab, &["assets/stone.png"]),
        ],
    );
    let [stone, notes, post] = [ids[0], ids[1], ids[2]];

    let mut server = enter(RuntimeRole::Server, project.path());
    assert!(matches!(
        assets(&server).load_by_id_untyped(stone),
        Err(AssetError::NotFound(_))
    ));
    assert!(matches!(
        assets(&server).fetch_raw_bytes(stone),
        Err(AssetError::NotFound(_))
    ));
    let notes_handle = load(&mut server, notes);
    assert_eq!(notes_handle.state(), AssetState::Failed);
    let error = notes_handle.error().unwrap();
    assert!(
        matches!(&*error, AssetError::NoLoader(message) if message.contains(TEXTURE)),
        "{error}"
    );
    let post_handle = load(&mut server, post);
    assert_eq!(post_handle.state(), AssetState::Loaded, "{:?}", post_handle.error());
    server.exit().unwrap();

    let mut client = enter(RuntimeRole::Client, project.path());
    client
        .play_session_mut()
        .unwrap()
        .world_mut()
        .resource_mut::<AssetServer>()
        .register_loader(StubTextureLoader);
    let stone_handle = load(&mut client, stone);
    assert_eq!(stone_handle.state(), AssetState::Loaded, "{:?}", stone_handle.error());
    let client_notes = load(&mut client, notes);
    assert_eq!(client_notes.state(), AssetState::Loaded, "{:?}", client_notes.error());
    client.exit().unwrap();
}
