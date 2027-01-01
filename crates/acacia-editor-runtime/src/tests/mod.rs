mod clock;
use super::test_support::{two_root_world, write_test_manifest, write_test_setting};
use super::*;
use acacia_core::{AssetId, Vector3};
use acacia_ecs::Transform3D;
use acacia_editor_play::PlaySessionStart;
use acacia_node::create_node;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use uuid::Uuid;

mod apply_authoring;
mod architecture;
mod backend_contract;
// The staged child links `presentation`: only a backend that links it too
// differs from that child by nothing but the process boundary.
#[cfg(feature = "presentation")]
mod backend_equivalence;
mod cleanup;
mod configuration;
mod enter_hooks;
mod enter_hydration;
mod failed_loads;
mod headless;
mod import_refresh;
mod inspection;
mod loaded_world;
mod logs;
mod native_plugins;
mod play_setup;
mod preview_lifecycle;
mod role_assets;
mod role_worlds;
mod server_role;
mod session_extension;
mod stepping;
mod world_diff;

pub(super) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    play_setup::register(registry);
    inspection::register(registry);
    server_role::register(registry);
    headless::register(registry);
    session_extension::register(registry);
}

/// Build a valid one-node world whose 3D node stands at height `y`, by
/// spawning into a temp world and serializing it. Going through
/// `save_world_node` guarantees the `NodeFile` uses the exact on-disk schema
/// (component descriptor keys + payload wrapping) rather than hand-authored
/// TOML.
fn node_world_at(y: f32) -> NodeFile {
    let mut app = RuntimePlayBackend::build_app();
    let entity = create_node(&mut app.world, acacia_node::NodeDimension::D3);
    app.world.assign_id(entity);
    if let Some(mut transform) = app.world.get_component_mut::<Transform3D>(entity) {
        let pos = transform.local_position();
        transform.set_local_position(Vector3::new(pos.x, y, pos.z));
    }
    save_world_node(&app.world, Uuid::new_v4(), "NodeWorld", &[entity]).expect("world should serialize")
}

fn authored_script_world() -> NodeFile {
    use acacia_node::{NodeData, NodeDimension, NodeHeader, NodeSettings, TransformData3D};

    let mut scripts = acacia_binary::Table::new();
    scripts.insert(
        "SomeScript".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: "ScriptedWorld".to_string(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: vec![NodeData {
            id: Uuid::new_v4(),
            name: "Scripted".into(),
            order: 0,
            parent: None,
            dimension: Some(acacia_node::engine::node_dimension_as_serialized_key(NodeDimension::D3).into()),
            transform_3d: Some(TransformData3D::default()),
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts,
            refs: Default::default(),
            instance: None,
            overrides: None,
        }],
    }
}

/// A project that enables no engine package.
fn no_package_project() -> tempfile::TempDir {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &[], "");
    project
}

/// Answers the script packet in `packet` as C# answers one it accepts.
pub(super) fn accept_packet(packet: &mut [u8]) -> u32 {
    use acacia_scripting_core::script_packet::{PACKET_FLAG_RESPONSE, PACKET_HEADER_BYTES, PacketHeader, PacketStatus};

    let request = PacketHeader::decode(packet).unwrap();
    packet.fill(0);
    PacketHeader {
        opcode: request.opcode,
        flags: PACKET_FLAG_RESPONSE,
        status: PacketStatus::Ok,
        used_bytes: PACKET_HEADER_BYTES as u32,
        required_bytes: PACKET_HEADER_BYTES as u32,
        record_count: 0,
        records_offset: 0,
        payload_offset: 0,
        payload_length: 0,
        request_id: request.request_id,
        transaction_id: 0,
        storage_epoch: request.storage_epoch,
    }
    .encode(packet)
    .unwrap();
    u32::from(PacketStatus::Ok)
}

fn node_y(world: &NodeFile) -> f32 {
    world.nodes[0].transform_3d.as_ref().unwrap().position[1]
}

/// The fixture crate `<name>` of the sibling crate `<owner>` lives here.
fn fixture_source_dir(owner: &str, name: &str) -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(owner)
        .join("tests")
        .join("fixtures")
        .join(name)
}

/// Build fixture `<name>` of `<owner>` and return the target directory its
/// artifacts landed in.
///
/// `CARGO_BUILD_TARGET` is cleared: the callers read the flat
/// `<shared target>/debug` layout, and a fixture library is dlopen'd - or a
/// fixture image run - by this very process, so the build must stay host-native.
///
/// Cargo writes its status lines to this process's own stderr as it builds:
/// the step runner reads them there to keep the build's time out of the
/// step's timeout.
fn build_fixture(owner: &str, name: &str) -> std::path::PathBuf {
    let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace = manifest_dir
        .parent()
        .and_then(std::path::Path::parent)
        .expect("editor-runtime must live under crates/");
    let workspace_target = match std::env::var_os("CARGO_TARGET_DIR") {
        Some(value) => {
            let path = std::path::PathBuf::from(value);
            if path.is_absolute() { path } else { workspace.join(path) }
        }
        None => workspace.join("target"),
    };
    let shared_target = workspace_target.join("fixture-plugins");
    let output = std::process::Command::new(env!("CARGO"))
        .args(["build", "--locked"])
        .current_dir(fixture_source_dir(owner, name))
        .env("CARGO_TARGET_DIR", &shared_target)
        .env_remove("CARGO_BUILD_TARGET")
        .stderr(std::process::Stdio::inherit())
        .output()
        .unwrap_or_else(|err| panic!("failed to build fixture `{owner}/{name}`: {err}"));
    assert!(
        output.status.success(),
        "cargo build failed for fixture `{owner}/{name}`; its diagnostics are on stderr above\nstdout: {}",
        String::from_utf8_lossy(&output.stdout),
    );
    shared_target
}

/// Build fixture `<name>` of `<owner>` and return the host-native image `<bin>`
/// it carries.
///
/// The image is run as a child process, never loaded, so nothing of the fixture
/// enters the test process through it.
fn build_fixture_binary(owner: &str, name: &str, bin: &str) -> std::path::PathBuf {
    let binary = build_fixture(owner, name)
        .join("debug")
        .join(format!("{bin}{}", std::env::consts::EXE_SUFFIX));
    assert!(
        binary.is_file(),
        "fixture `{owner}/{name}` must build the image `{bin}` at {}",
        binary.display()
    );
    binary
}

fn stage_fixture_manifest(owner: &str, name: &str, staged_dir: &Path) {
    let source = fixture_source_dir(owner, name).canonicalize().unwrap();
    let mut manifest: toml::Value =
        toml::from_str(&std::fs::read_to_string(source.join("Cargo.toml")).unwrap()).unwrap();
    manifest.as_table_mut().unwrap().remove("workspace");
    let absolute = |relative: &str| {
        toml::Value::String(
            source
                .join(relative)
                .canonicalize()
                .unwrap()
                .to_str()
                .unwrap()
                .to_owned(),
        )
    };
    // The staged crate keeps the real fixture's source and dependency graph.
    manifest["lib"]
        .as_table_mut()
        .unwrap()
        .insert("path".to_owned(), absolute("src/lib.rs"));
    if let Some(binaries) = manifest.get_mut("bin").and_then(toml::Value::as_array_mut) {
        for binary in binaries {
            binary["path"] = absolute(binary["path"].as_str().unwrap());
        }
    }
    for (_, dependency) in manifest["dependencies"].as_table_mut().unwrap().iter_mut() {
        if let Some(path) = dependency.get_mut("path") {
            *path = absolute(path.as_str().unwrap());
        }
    }
    std::fs::create_dir_all(staged_dir).unwrap();
    std::fs::write(staged_dir.join("Cargo.toml"), toml::to_string(&manifest).unwrap()).unwrap();
}

/// Build the cdylib fixture `<name>` of `<owner>` and stage a crate-shaped
/// directory a project manifest can point `[native_plugins]` at. Returns that
/// directory and the built library, which `stage_fixture_dylib` places once the
/// manifest declares the plugin.
///
/// Only a build that can load a plugin has any use for one.
#[cfg(feature = "native-play")]
fn build_dylib_fixture(project: &Path, owner: &str, name: &str) -> (std::path::PathBuf, std::path::PathBuf) {
    let shared_target = build_fixture(owner, name);
    acacia_project::cargo_workspace::write_default(project, &[&format!("plugins/{name}")]).unwrap();
    let staged_dir = project.join("plugins").join(name);
    stage_fixture_manifest(owner, name, &staged_dir);
    let built = shared_target.join("debug").join(acacia_dylib::dylib_filename(name));
    (staged_dir, built)
}

/// Copy a built fixture dylib to where Cargo would have built the declared
/// plugin. The project manifest must already declare the plugin.
#[cfg(feature = "native-play")]
fn stage_fixture_dylib(project: &Path, built: &Path) {
    let manifest = acacia_project::manifest::ProjectManifest::load(project).expect("load project manifest");
    let plugins =
        acacia_project::native_plugins::resolve_native_plugins(project, &manifest, None, &|| false).expect("resolve");
    let staged = plugins[0].dylib_path();
    std::fs::create_dir_all(staged.parent().expect("staged dylib has a parent")).expect("create staged fixture target");
    std::fs::copy(built, &staged).expect("stage fixture dylib");
}

fn write_unbuilt_script_plugin(project: &Path) -> std::path::PathBuf {
    let plugin_dir = project.join("plugins/ghost");
    acacia_project::cargo_workspace::write_default(project, &["plugins/ghost"]).unwrap();
    let name = plugin_dir.file_name().unwrap().to_str().unwrap();
    let scripts = plugin_dir.join("script-api");
    std::fs::create_dir_all(scripts.join("src")).unwrap();
    std::fs::create_dir_all(scripts.join("script-rs/src")).unwrap();
    std::fs::write(scripts.join("script-rs/src/lib.rs"), "").unwrap();
    std::fs::write(
        scripts.join("script-rs/Cargo.toml"),
        "[package]\nname = \"acacia-script-rs\"\nversion = \"0.0.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::create_dir_all(plugin_dir.join("src")).unwrap();
    std::fs::write(scripts.join("src/lib.rs"), "").unwrap();
    std::fs::write(plugin_dir.join("src/lib.rs"), "").unwrap();
    std::fs::write(
        scripts.join("Cargo.toml"),
        "[package]\nname = \"acacia\"\nversion = \"0.0.0\"\nedition = \"2021\"\n\
         [dependencies]\nacacia-script-rs = { path = \"script-rs\", optional = true }\n\
         [features]\nscript = [\"dep:acacia-script-rs\"]\n",
    )
    .unwrap();
    std::fs::write(plugin_dir.join("Cargo.toml"), format!("[package]\nname = {name:?}\nversion = \"0.1.0\"\nedition = \"2021\"\n[dependencies]\nacacia = {{ path = \"script-api\", features = [\"script\"] }}\n")).unwrap();
    plugin_dir
}
