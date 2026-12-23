use super::super::play_image::{ProjectTestImage, ScriptImageMode};
use super::*;
use crate::native_plugins::DeclaredNativePlugin;

fn package(path: &Path, name: &str, rest: &str) {
    std::fs::create_dir_all(path.join("src")).unwrap();
    std::fs::write(path.join("src/lib.rs"), "").unwrap();
    std::fs::write(
        path.join("Cargo.toml"),
        format!("[package]\nname = {name:?}\nversion = \"0.1.0\"\nedition = \"2021\"\n{rest}"),
    )
    .unwrap();
}

fn engine(root: &Path, commit: char, dirty: bool) -> EngineSource {
    for name in ["acacia-script-rs", "acacia-ecs"] {
        package(&root.join("crates").join(name), name, "");
    }
    std::fs::write(
        root.join("Cargo.toml"),
        "[workspace]\nmembers = [\"crates/*\"]\nresolver = \"2\"\n",
    )
    .unwrap();
    std::fs::write(root.join("Cargo.lock"), "version = 3\n").unwrap();
    let identity = EngineBuildIdentity::new("0.1.0".into(), commit.to_string().repeat(40), dirty).unwrap();
    capture::write(&root.join("engine-build.json"), &identity).unwrap();
    EngineSource {
        root: root.canonicalize().unwrap(),
        identity,
    }
}

fn plugin(root: &Path, rest: &str) -> ResolvedNativePlugin {
    package(root, "game", rest);
    let cargo_manifest = toml::from_str(&std::fs::read_to_string(root.join("Cargo.toml")).unwrap()).unwrap();
    ResolvedNativePlugin {
        declared: DeclaredNativePlugin {
            key: "game".into(),
            package_name: "game".into(),
            library_name: "game".into(),
            crate_dir: root.canonicalize().unwrap(),
            cargo_manifest,
            features: Default::default(),
        },
        workspace_root: root.canonicalize().unwrap(),
        target_directory: root.canonicalize().unwrap().join("target"),
        role: RuntimeRole::Client,
        links_script_api: true,
        engine_root: acacia_paths::engine_source_root(),
    }
}

fn graph(
    root: &Path,
    engine: &EngineSource,
    plugin: &ResolvedNativePlugin,
    target: &str,
    role: RuntimeRole,
    tests: ProjectTestImage,
) -> Metadata {
    resolve_script_graph(
        root,
        &engine.root,
        &engine.root.join("Cargo.lock"),
        std::slice::from_ref(plugin),
        ProjectImageBuildOptions {
            target: Some(target),
            release: false,
            role,
            mode: ScriptImageMode::Play,
            tests,
        },
        None,
        &|| false,
    )
    .unwrap()
}

#[test]
fn source_identity_allows_matching_clean_trees_and_rejects_divergent_or_dirty_trees() {
    let temp = tempfile::tempdir().unwrap();
    let editor = engine(&temp.path().join("editor"), 'a', false);
    let matching = engine(&temp.path().join("matching"), 'a', false);
    matching.require_editor(&editor.root, &editor.identity).unwrap();
    let incompatible = engine(&temp.path().join("incompatible"), 'b', false);
    assert!(matches!(
        incompatible.require_editor(&editor.root, &editor.identity),
        Err(EngineSourceError::EngineMismatch { .. })
    ));
    let dirty = engine(&temp.path().join("dirty"), 'a', true);
    assert!(matches!(
        dirty.require_editor(&editor.root, &editor.identity),
        Err(EngineSourceError::EngineMismatch { .. })
    ));
    dirty.require_editor(&dirty.root, &dirty.identity).unwrap();
    assert!(matches!(
        matching.require_editor(&editor.root, &incompatible.identity),
        Err(EngineSourceError::EditorSourceChanged { .. })
    ));
    engine(&matching.root, 'b', false);
    assert!(matches!(
        matching.require_editor(&editor.root, &editor.identity),
        Err(EngineSourceError::Capture(_))
    ));
}

#[test]
fn source_selection_respects_workspace_aliases_features_and_target_edges() {
    let temp = tempfile::tempdir().unwrap();
    let source = engine(&temp.path().join("engine"), 'a', false);
    let editor = engine(&temp.path().join("editor"), 'a', false);
    let workspace = temp.path().join("project");
    let game = plugin(
        &workspace.join("game"),
        "[dependencies]\nscript-api = { workspace = true, optional = true }\n[features]\nserver = [\"dep:script-api\"]\nacacia-tests = [\"dep:script-api\"]\n",
    );
    package(
        &workspace.join("unrelated"),
        "unrelated",
        "[dependencies]\ngame = { path = \"../game\", features = [\"server\"] }\n",
    );
    let api = source.root.join("crates/acacia-script-rs");
    std::fs::write(workspace.join("Cargo.toml"), format!(
        "[workspace]\nmembers = [\"game\", \"unrelated\"]\nresolver = \"2\"\n[workspace.dependencies]\nscript-api = {{ package = \"acacia-script-rs\", path = {} }}\n",
        toml::Value::String(api.display().to_string())
    )).unwrap();
    for (role, tests) in [
        (RuntimeRole::Client, ProjectTestImage::None),
        (RuntimeRole::Server, ProjectTestImage::None),
        (RuntimeRole::Client, ProjectTestImage::App),
        (RuntimeRole::Client, ProjectTestImage::Editor),
    ] {
        let metadata = graph(
            &temp.path().join(format!("probe-{}-{tests:?}", role.as_str())),
            &editor,
            &game,
            "x86_64-unknown-linux-gnu",
            role,
            tests,
        );
        assert_eq!(
            select_root(&metadata, &editor.root).unwrap().canonicalize().unwrap(),
            if role.is_server() || tests != ProjectTestImage::None {
                &source.root
            } else {
                &editor.root
            }
            .to_path_buf()
        );
    }
    let target_game = plugin(
        &temp.path().join("target-game"),
        &format!(
            "[target.'cfg(target_os = \"macos\")'.dependencies]\nscript-api = {{ package = \"acacia-script-rs\", path = {} }}\n",
            toml::Value::String(api.display().to_string())
        ),
    );
    for (target, expected) in [
        ("aarch64-apple-darwin", &source.root),
        ("x86_64-unknown-linux-gnu", &editor.root),
    ] {
        let metadata = graph(
            &temp.path().join(target),
            &editor,
            &target_game,
            target,
            RuntimeRole::Client,
            ProjectTestImage::None,
        );
        assert_eq!(
            &select_root(&metadata, &editor.root).unwrap().canonicalize().unwrap(),
            expected
        );
    }
}

#[test]
fn mixed_engine_packages_are_rejected_before_host_generation() {
    let temp = tempfile::tempdir().unwrap();
    let first = engine(&temp.path().join("first"), 'a', false);
    let second = engine(&temp.path().join("second"), 'a', false);
    let game = plugin(
        &temp.path().join("game"),
        &format!(
            "[dependencies]\nacacia-script-rs = {{ path = {} }}\nacacia-ecs = {{ path = {} }}\n",
            toml::Value::String(first.root.join("crates/acacia-script-rs").display().to_string()),
            toml::Value::String(second.root.join("crates/acacia-ecs").display().to_string()),
        ),
    );
    let metadata = graph(
        &temp.path().join("probe"),
        &first,
        &game,
        "x86_64-unknown-linux-gnu",
        RuntimeRole::Client,
        ProjectTestImage::None,
    );
    let error = select_root(&metadata, &first.root).unwrap_err();
    assert!(
        matches!(&error, PlayImageBuildError::ScriptDependencyEngineMismatch { package, .. } if package == "acacia-ecs")
    );
    assert!(error.to_string().contains("align the project's Cargo dependencies"));
}

#[cfg(unix)]
#[test]
fn generated_host_preserves_the_scripts_cargo_engine_path_through_a_symlink() {
    let temp = tempfile::tempdir().unwrap();
    let source = engine(&temp.path().join("engine"), 'a', true);
    let link = temp.path().canonicalize().unwrap().join("linked-engine");
    std::os::unix::fs::symlink(&source.root, &link).unwrap();
    let game = plugin(
        &temp.path().join("game"),
        &format!(
            "[dependencies]\nacacia-script-rs = {{ path = {} }}\nacacia-ecs = {{ path = {} }}\n",
            toml::Value::String(link.join("crates/acacia-script-rs").display().to_string()),
            toml::Value::String(link.join("crates/acacia-ecs").display().to_string()),
        ),
    );
    let metadata = graph(
        &temp.path().join("probe"),
        &source,
        &game,
        "x86_64-unknown-linux-gnu",
        RuntimeRole::Client,
        ProjectTestImage::None,
    );
    let selected = select_root(&metadata, &source.root).unwrap();
    assert_eq!(selected, link);
    EngineSource {
        root: selected.clone(),
        identity: source.identity.clone(),
    }
    .require_editor(&source.root, &source.identity)
    .unwrap();

    // The host adds engine packages alongside the authored script crate.
    // Canonicalizing only its edge makes Cargo reject this graph as a collision.
    let host = temp.path().join("host");
    package(
        &host,
        "host",
        &format!(
            "[dependencies]\ngame = {{ path = {} }}\nacacia-ecs = {{ path = {} }}\n",
            toml::Value::String(game.declared.crate_dir.display().to_string()),
            toml::Value::String(selected.join("crates/acacia-ecs").display().to_string()),
        ),
    );
    cargo_metadata::MetadataCommand::new()
        .manifest_path(host.join("Cargo.toml"))
        .exec()
        .expect("the host and script must resolve the same engine packages");
}

#[cfg(unix)]
#[test]
fn the_engine_root_is_spelled_as_the_workspace_crates_spell_it() {
    let temp = tempfile::tempdir().unwrap();
    let source = engine(&temp.path().join("engine"), 'a', true);
    let other = engine(&temp.path().join("other"), 'a', true);
    let link = temp.path().canonicalize().unwrap().join("linked-engine");
    std::os::unix::fs::symlink(&source.root, &link).unwrap();
    let spelled = |name: &str, engine_root: &Path| {
        let game = plugin(
            &temp.path().join(name),
            &format!(
                "[dependencies]\nacacia-ecs = {{ path = {} }}\n[workspace]\n",
                toml::Value::String(engine_root.join("crates/acacia-ecs").display().to_string()),
            ),
        );
        let metadata = cargo_metadata::MetadataCommand::new()
            .manifest_path(game.declared.crate_dir.join("Cargo.toml"))
            .no_deps()
            .exec()
            .unwrap();
        spelled_root(&metadata.packages, &source.root)
    };
    assert_eq!(spelled("linked", &link), link);
    assert_eq!(spelled("direct", &source.root), source.root);
    assert_eq!(
        spelled("foreign", &other.root),
        source.root,
        "a crate on another engine does not choose this engine's spelling"
    );
}
