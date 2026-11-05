mod clock;
use super::*;
#[cfg(feature = "editor-package-acacia-rendering")]
use acacia_core::AssetId;
use acacia_ecs::LocalTransform3D;
#[cfg(feature = "editor-package-acacia-input")]
use acacia_input::InputResource;
#[cfg(feature = "editor-package-acacia-rendering")]
use acacia_material::MaterialStore;
use acacia_node::create_node;
use acacia_physics3d::{Collider3D, Rigidbody3D};
#[cfg(feature = "editor-package-acacia-rendering")]
use acacia_render3d::components::{MaterialId, MeshFilter3D, MeshRenderer3D};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use uuid::Uuid;

mod apply_authoring;
mod architecture;
mod backend_contract;
mod backend_equivalence;
mod cleanup;
mod configuration;
#[cfg(feature = "editor-package-acacia-window")]
mod cursor;
mod enter_hooks;
mod enter_hydration;
#[cfg(all(
    feature = "editor-package-acacia-audio",
    feature = "editor-package-acacia-input"
))]
mod haptics;
mod import_refresh;
mod inspection;
mod logs;
mod native_plugins;
#[cfg(any(
    feature = "editor-package-acacia-navigation2d",
    feature = "editor-package-acacia-navigation3d"
))]
mod navmesh;
mod package_parity;
#[cfg(feature = "editor-package-acacia-rendering")]
mod present;
mod preview_lifecycle;
#[cfg(feature = "editor-package-acacia-audio")]
mod reflect_document;
mod stepping;
#[cfg(feature = "editor-package-acacia-window")]
mod text_input;
#[cfg(all(
    feature = "editor-package-acacia-rendering",
    feature = "editor-package-acacia-ui"
))]
mod viewport;
mod world_diff;

/// Build a valid one-node world with a dynamic body dropped from `start_y`,
/// by spawning into a temp world and serializing it. Going through
/// `save_world_node` guarantees the `NodeFile` uses the exact on-disk schema
/// (component descriptor keys + payload wrapping) rather than hand-authored
/// TOML.
fn falling_body_world(start_y: f32) -> NodeFile {
    let mut app = RuntimePlayBackend::build_app();
    let entity = create_node(&mut app.world, acacia_node::NodeDimension::D3);
    app.world.assign_id(entity);
    app.world.add_component(entity, Rigidbody3D::default());
    app.world.add_component(entity, Collider3D::sphere(0.5));
    if let Some(transform) = app.world.get_component_mut::<LocalTransform3D>(entity) {
        transform.position.y = start_y;
    }
    save_world_node(&app.world, Uuid::new_v4(), "FallingWorld", &[entity])
        .expect("world should serialize")
}

pub(in crate::full) fn two_root_world() -> NodeFile {
    let mut app = RuntimePlayBackend::build_app();
    let root_a = create_node(&mut app.world, acacia_node::NodeDimension::D3);
    app.world.assign_id(root_a);
    let root_b = create_node(&mut app.world, acacia_node::NodeDimension::D3);
    app.world.assign_id(root_b);
    save_world_node(
        &app.world,
        Uuid::new_v4(),
        "TwoRootWorld",
        &[root_a, root_b],
    )
    .expect("world should serialize")
}

/// Author a 3D world the way the editor does: component tables keyed by type
/// name carrying the descriptor's own field table. The tables are produced by
/// the live render3d descriptors so the field names match exactly what the
/// Inspector writes.
#[cfg(feature = "editor-package-acacia-rendering3d")]
pub(in crate::full) fn render3d_authoring_world() -> NodeFile {
    use acacia_node::{NodeData, NodeDimension, NodeHeader, NodeSettings, TransformData3D};

    let mut app = App::new();
    app.add_plugin(acacia_node::NodePlugin);
    app.add_plugin(acacia_render3d::RenderPlugin3D);
    let entity = create_node(&mut app.world, NodeDimension::D3);
    app.world
        .add_component(entity, acacia_render3d::Camera3D::default());
    app.world.add_component(
        entity,
        acacia_light3d::DirectionalLight3D {
            color: glam::Vec3::new(1.0, 0.9, 0.8),
            intensity: 2.5,
            ..Default::default()
        },
    );

    let registry = app
        .world
        .remove_resource::<NodeComponentRegistry>()
        .unwrap();
    let mut components = acacia_binary::Table::new();
    for name in ["Camera3D", "DirectionalLight3D"] {
        let descriptor = registry
            .get_by_name(name)
            .expect("render3d descriptor is registered");
        let serialize = descriptor
            .serialize_fn
            .as_ref()
            .expect("render3d descriptor supports authoring");
        let value = serialize(&app.world, entity)
            .expect("component serializes")
            .expect("component is present");
        components.insert(name.to_string(), value);
    }

    NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: "Render3DWorld".to_string(),
            format_version: 1,
            settings: NodeSettings::default(),
        },
        nodes: vec![NodeData {
            id: Uuid::new_v4(),
            name: "Lit".into(),
            order: 0,
            parent: None,
            dimension: Some(NodeDimension::D3.as_serialized_key().into()),
            transform_3d: Some(TransformData3D::default()),
            transform_2d: None,
            components,
            scripts: acacia_binary::Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        }],
    }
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
            format_version: 1,
            settings: NodeSettings::default(),
        },
        nodes: vec![NodeData {
            id: Uuid::new_v4(),
            name: "Scripted".into(),
            order: 0,
            parent: None,
            dimension: Some(NodeDimension::D3.as_serialized_key().into()),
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

fn ui_canvas_world(document: AssetId) -> NodeFile {
    let mut app = RuntimePlayBackend::build_app();
    let entity = create_node(&mut app.world, acacia_node::NodeDimension::General);
    app.world.assign_id(entity);
    app.world.add_component(
        entity,
        acacia_ui::UICanvas {
            document: acacia_loader::Handle::<acacia_ui::CompiledUiDocument>::new(document),
            mode: acacia_ui::RenderMode::ScreenSpaceOverlay,
            scale_mode: acacia_ui::CanvasScaleMode::ConstantPixelSize,
            target_window: acacia_window::PRIMARY_WINDOW_ID,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution: [1280.0, 720.0],
            screen_match_mode: acacia_ui::CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: false,
            face_camera: false,
        },
    );
    save_world_node(&app.world, Uuid::new_v4(), "UiWorld", &[entity])
        .expect("world should serialize")
}

/// Play opens the process's one audio output, and a session that starts later
/// takes it over from the one before, so the tests that enter Play with the
/// audio package take turns.
#[cfg(feature = "editor-package-acacia-audio")]
fn audio_output_turn() -> std::sync::MutexGuard<'static, ()> {
    static AUDIO_OUTPUT: std::sync::Mutex<()> = std::sync::Mutex::new(());
    AUDIO_OUTPUT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub(in crate::full) fn write_test_manifest(project: &Path, packages: &[&str], extra: &str) {
    let packages = packages
        .iter()
        .map(|package| format!("\"{package}\""))
        .collect::<Vec<_>>()
        .join(", ");
    std::fs::write(
        project.join("acacia.toml"),
        format!("[engine.packages]\nenabled = [{packages}]\n{extra}"),
    )
    .unwrap();
}

fn physics_project() -> tempfile::TempDir {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-physics3d"], "");
    project
}

fn write_test_setting(project: &Path, relative: &str, content: &str) {
    let path = project.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

fn body_y(world: &NodeFile) -> f32 {
    world.nodes[0].transform_3d.as_ref().unwrap().position[1]
}

/// The sibling `acacia-dylib` fixture crate `<name>` lives here.
fn fixture_source_dir(name: &str) -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("acacia-dylib")
        .join("tests")
        .join("fixtures")
        .join(name)
}

/// Build fixture `<name>` and return the target directory its artifacts landed
/// in.
///
/// `CARGO_BUILD_TARGET` is cleared: the callers read the flat
/// `<shared target>/debug` layout, and a fixture library is dlopen'd - or a
/// fixture image run - by this very process, so the build must stay host-native.
fn build_fixture(name: &str) -> std::path::PathBuf {
    let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace = manifest_dir
        .parent()
        .and_then(std::path::Path::parent)
        .expect("editor-runtime must live under crates/");
    let workspace_target = match std::env::var_os("CARGO_TARGET_DIR") {
        Some(value) => {
            let path = std::path::PathBuf::from(value);
            if path.is_absolute() {
                path
            } else {
                workspace.join(path)
            }
        }
        None => workspace.join("target"),
    };
    let shared_target = workspace_target.join("fixture-plugins");
    let output = std::process::Command::new(env!("CARGO"))
        .args(["build", "--locked"])
        .current_dir(fixture_source_dir(name))
        .env("CARGO_TARGET_DIR", &shared_target)
        .env_remove("CARGO_BUILD_TARGET")
        .output()
        .unwrap_or_else(|err| panic!("failed to build fixture `{name}`: {err}"));
    assert!(
        output.status.success(),
        "cargo build failed for fixture `{name}`:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    shared_target
}

/// Build fixture `<name>` and return the host-native image `<bin>` it carries.
///
/// The image is run as a child process, never loaded, so nothing of the fixture
/// enters the test process through it.
fn build_fixture_binary(name: &str, bin: &str) -> std::path::PathBuf {
    let binary = build_fixture(name)
        .join("debug")
        .join(format!("{bin}{}", std::env::consts::EXE_SUFFIX));
    assert!(
        binary.is_file(),
        "fixture `{name}` must build the image `{bin}` at {}",
        binary.display()
    );
    binary
}

fn stage_fixture_manifest(name: &str, staged_dir: &Path) {
    let source = fixture_source_dir(name).canonicalize().unwrap();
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
    std::fs::write(
        staged_dir.join("Cargo.toml"),
        toml::to_string(&manifest).unwrap(),
    )
    .unwrap();
}

/// Build the sibling `acacia-dylib` cdylib fixture `<name>` and stage a
/// crate-shaped directory a project manifest can point `[native_plugins]` at.
///
/// Only a build that can load a plugin has any use for one.
#[cfg(feature = "native-play")]
fn build_dylib_fixture(project: &Path, name: &str) -> std::path::PathBuf {
    let shared_target = build_fixture(name);
    acacia_project::cargo_workspace::write_default(project, &[&format!("plugins/{name}")]).unwrap();
    let staged_dir = project.join("plugins").join(name);
    let staged_dylib = acacia_dylib::dylib_output_path(&staged_dir, name, "debug");
    std::fs::create_dir_all(staged_dylib.parent().expect("staged dylib has a parent"))
        .expect("create staged fixture target");
    stage_fixture_manifest(name, &staged_dir);
    std::fs::copy(
        shared_target
            .join("debug")
            .join(acacia_dylib::dylib_filename(name)),
        &staged_dylib,
    )
    .expect("stage fixture dylib");
    staged_dir
}

fn write_unbuilt_script_plugin(project: &Path) -> std::path::PathBuf {
    let plugin_dir = project.join("plugins/ghost");
    acacia_project::cargo_workspace::write_default(project, &["plugins/ghost"]).unwrap();
    let name = plugin_dir.file_name().unwrap().to_str().unwrap();
    let scripts = plugin_dir.join("script-api");
    std::fs::create_dir_all(scripts.join("src")).unwrap();
    std::fs::create_dir_all(plugin_dir.join("src")).unwrap();
    std::fs::write(scripts.join("src/lib.rs"), "").unwrap();
    std::fs::write(plugin_dir.join("src/lib.rs"), "").unwrap();
    std::fs::write(
        scripts.join("Cargo.toml"),
        "[package]\nname = \"acacia-script-rs\"\nversion = \"0.0.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::write(plugin_dir.join("Cargo.toml"), format!("[package]\nname = {name:?}\nversion = \"0.1.0\"\nedition = \"2021\"\n[dependencies]\nacacia-script-rs = {{ path = \"script-api\" }}\n")).unwrap();
    plugin_dir
}
