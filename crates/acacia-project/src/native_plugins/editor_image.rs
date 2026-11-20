use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    process::Command,
};

use cargo_metadata::{DependencyKind, Metadata};
use serde::{Deserialize, Serialize};

use crate::manifest::ProjectManifest;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditorImage {
    pub library: PathBuf,
    pub declarations: PathBuf,
    project: PathBuf,
    plugins: Vec<(
        String,
        PathBuf,
        crate::native_plugin_features::NativePluginFeatures,
    )>,
    games: Vec<PathBuf>,
}

pub fn image_root(project: &Path) -> PathBuf {
    acacia_paths::project_cache_dir(project).join("editor-plugins")
}

impl EditorImage {
    pub fn load(project: &Path) -> Result<Option<Self>, String> {
        let manifest = ProjectManifest::load(project).map_err(|error| error.to_string())?;
        let pointer = image_root(project).join("current.json");
        if manifest.editor_plugins.is_empty() || !pointer.exists() {
            return Ok(None);
        }
        let image: Self =
            serde_json::from_slice(&std::fs::read(pointer).map_err(|error| error.to_string())?)
                .map_err(|error| error.to_string())?;
        if image.project != project.canonicalize().map_err(|error| error.to_string())?
            || image.plugins != plugin_identities(project, &manifest)?
            || image.games != game_identities(project, &manifest)?
        {
            return Err("The Rust editor image belongs to a different editor plugin graph; rebuild the project's plugins".into());
        }
        let root = image_root(project)
            .canonicalize()
            .map_err(|error| error.to_string())?;
        for path in [&image.library, &image.declarations] {
            if !path
                .canonicalize()
                .map_err(|error| error.to_string())?
                .starts_with(&root)
            {
                return Err(
                    "The editor image is outside this project's editor build directory".into(),
                );
            }
        }
        Ok(Some(image))
    }
}

pub fn build(
    project: &Path,
    manifest: &ProjectManifest,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<Option<EditorImage>, String> {
    if manifest.editor_plugins.is_empty() {
        return Ok(None);
    }
    let project = project.canonicalize().map_err(|error| error.to_string())?;
    let root = image_root(&project);
    std::fs::create_dir_all(&root).map_err(|error| error.to_string())?;
    let lock = super::open_build_lock("editor-plugins", &root.join("build.lock"))
        .map_err(|error| error.to_string())?;
    let _lock =
        acacia_process_supervisor::lock_file(lock, "build editor plugins", None, should_cancel)
            .map_err(|error| error.to_string())?;
    let engine = super::EngineSource::editor_root()?;
    validate_project_members(&project, &engine, manifest, should_cancel)?;
    let generation = root.join(uuid::Uuid::new_v4().to_string());
    let source = generation.join("source");
    std::fs::create_dir_all(source.join("src/bin")).map_err(|error| error.to_string())?;
    let (cargo, library) = sources(&project, &engine, manifest)?;
    std::fs::write(source.join("Cargo.toml"), cargo).map_err(|error| error.to_string())?;
    std::fs::write(source.join("src/lib.rs"), library).map_err(|error| error.to_string())?;
    std::fs::write(source.join("src/bin/declarations.rs"),
        "fn main() { std::fs::write(std::env::args_os().nth(1).unwrap(), acacia_project_editor_image::declarations().unwrap()).unwrap(); }\n")
        .map_err(|error| error.to_string())?;
    std::fs::copy(engine.join("Cargo.lock"), source.join("Cargo.lock"))
        .map_err(|error| error.to_string())?;
    let mut metadata = command(&source, &engine)?;
    metadata.args(["metadata", "--format-version", "1"]);
    let output = run(&mut metadata, should_cancel)?;
    let graph: Metadata = serde_json::from_slice(&output).map_err(|error| error.to_string())?;
    reject_game_dependencies(&project, manifest, &graph)?;
    let engine_source = super::EngineSource {
        root: engine.clone(),
        identity: acacia_engine_identity::capture::from_source(&engine)?,
    };
    let build_dir =
        super::shared_build::directory(&engine_source, &source, None, None, should_cancel)
            .map_err(|error| error.to_string())?;
    let mut cargo = command(&source, &engine)?;
    acacia_engine_identity::capture::configure(&mut cargo, &engine_source.identity)?;
    cargo
        .env("CARGO_BUILD_BUILD_DIR", build_dir.path())
        .arg("build")
        .arg("--target-dir")
        .arg(root.join("target"));
    run(&mut cargo, should_cancel)?;
    let image = EditorImage {
        library: generation.join(acacia_dylib::dylib_filename("acacia_project_editor_image")),
        declarations: generation.join("declarations.json"),
        project: project.clone(),
        plugins: plugin_identities(&project, manifest)?,
        games: game_identities(&project, manifest)?,
    };
    let output = root.join("target/debug");
    std::fs::copy(
        output.join(acacia_dylib::dylib_filename("acacia_project_editor_image")),
        &image.library,
    )
    .map_err(|error| error.to_string())?;
    let mut emit =
        Command::new(output.join(format!("declarations{}", std::env::consts::EXE_SUFFIX)));
    emit.arg(&image.declarations);
    run(&mut emit, should_cancel)?;
    let document =
        std::fs::read_to_string(&image.declarations).map_err(|error| error.to_string())?;
    acacia_script_manifest::editor::parse_declarations(&document)
        .map_err(|error| error.to_string())?;
    if should_cancel() {
        return Err("Editor plugin build cancelled".into());
    }
    let pointer = root.join("next.json");
    std::fs::write(
        &pointer,
        serde_json::to_vec(&image).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    std::fs::rename(pointer, root.join("current.json")).map_err(|error| error.to_string())?;
    Ok(Some(image))
}

fn validate_project_members(
    project: &Path,
    engine: &Path,
    manifest: &ProjectManifest,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<(), String> {
    crate::cargo_workspace::load(project)?;
    let mut metadata = command(project, engine)?;
    metadata.args(["metadata", "--format-version", "1", "--no-deps"]);
    let graph: Metadata = serde_json::from_slice(&run(&mut metadata, should_cancel)?)
        .map_err(|error| error.to_string())?;
    for (key, path, _) in plugin_identities(project, manifest)? {
        if !graph.packages.iter().any(|package| {
            graph.workspace_members.contains(&package.id)
                && package
                    .manifest_path
                    .parent()
                    .and_then(|parent| parent.canonicalize().ok())
                    .as_ref()
                    == Some(&path)
        }) {
            return Err(format!(
                "editor plugin '{key}' must be a member of the project workspace {}",
                project.join("Cargo.toml").display()
            ));
        }
    }
    Ok(())
}

fn plugin_identities(
    project: &Path,
    manifest: &ProjectManifest,
) -> Result<
    Vec<(
        String,
        PathBuf,
        crate::native_plugin_features::NativePluginFeatures,
    )>,
    String,
> {
    let mut plugins = manifest
        .editor_plugins
        .iter()
        .map(|(name, entry)| {
            Ok((
                name.clone(),
                project
                    .join(&entry.path)
                    .canonicalize()
                    .map_err(|error| error.to_string())?,
                entry.cargo.selected(false, false),
            ))
        })
        .collect::<Result<Vec<_>, String>>()?;
    plugins.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(plugins)
}

fn game_identities(project: &Path, manifest: &ProjectManifest) -> Result<Vec<PathBuf>, String> {
    let mut games = manifest
        .native_plugins
        .values()
        .filter_map(|entry| entry.crate_path())
        .map(|path| {
            project
                .join(path)
                .canonicalize()
                .map_err(|error| error.to_string())
        })
        .collect::<Result<Vec<_>, _>>()?;
    games.sort();
    games.dedup();
    Ok(games)
}

fn command(source: &Path, engine: &Path) -> Result<Command, String> {
    let mut command = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    command
        .current_dir(source)
        .env_remove("CARGO_BUILD_TARGET")
        .env_remove("ACACIA_SERVER");
    acacia_engine_identity::toolchain::configure(&mut command, engine)?;
    Ok(command)
}

fn run(
    command: &mut Command,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<Vec<u8>, String> {
    let output = acacia_process_supervisor::run_captured(
        command,
        "build Rust editor code",
        None,
        should_cancel,
    )
    .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    Ok(output.stdout)
}

fn sources(
    project: &Path,
    engine: &Path,
    manifest: &ProjectManifest,
) -> Result<(String, String), String> {
    let mut dependencies = toml::Table::new();
    dependencies.insert(
        "acacia-editor-rs".into(),
        toml::Table::from_iter([(
            "path".into(),
            engine
                .join("crates/acacia-editor-rs")
                .display()
                .to_string()
                .into(),
        )])
        .into(),
    );
    let mut entries: Vec<_> = manifest.editor_plugins.iter().collect();
    entries.sort_by_key(|(key, _)| *key);
    let mut library = String::new();
    for (index, (_, entry)) in entries.into_iter().enumerate() {
        let directory = project
            .join(&entry.path)
            .canonicalize()
            .map_err(|error| error.to_string())?;
        let cargo: toml::Value = toml::from_str(
            &std::fs::read_to_string(directory.join("Cargo.toml"))
                .map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?;
        let name = cargo
            .get("package")
            .and_then(|package| package.get("name"))
            .and_then(toml::Value::as_str)
            .ok_or("Editor plugin Cargo.toml has no package name")?;
        let mut dependency = entry.cargo.dependency_fields();
        dependency.insert("path".into(), directory.display().to_string().into());
        dependency.insert("package".into(), name.into());
        dependencies.insert(format!("editor_plugin_{index}"), dependency.into());
        library.push_str(&format!("extern crate editor_plugin_{index};\n"));
    }
    library.push_str("acacia_editor_rs::export_editor_plugin!();\npub fn declarations() -> Result<String, String> { acacia_editor_rs::declarations() }\n");
    let mut cargo = toml::Table::from_iter([
        (
            "package".into(),
            toml::Table::from_iter([
                ("name".into(), "acacia-project-editor-image".into()),
                ("version".into(), "0.0.0".into()),
                ("edition".into(), "2021".into()),
            ])
            .into(),
        ),
        ("workspace".into(), toml::Table::new().into()),
        (
            "lib".into(),
            toml::Table::from_iter([(
                "crate-type".into(),
                toml::Value::Array(vec!["rlib".into(), "cdylib".into()]),
            )])
            .into(),
        ),
        ("dependencies".into(), dependencies.into()),
    ]);
    cargo.insert(
        "profile".into(),
        crate::cargo_workspace::profiles(project)?.into(),
    );
    Ok((
        toml::to_string(&cargo).map_err(|error| error.to_string())?,
        library,
    ))
}

fn reject_game_dependencies(
    project: &Path,
    manifest: &ProjectManifest,
    metadata: &Metadata,
) -> Result<(), String> {
    let games: HashSet<_> = manifest
        .native_plugins
        .values()
        .filter_map(|entry| {
            project
                .join(entry.crate_path()?)
                .join("Cargo.toml")
                .canonicalize()
                .ok()
        })
        .collect();
    let graph = metadata
        .resolve
        .as_ref()
        .ok_or("Cargo returned no editor dependency graph")?;
    let mut pending = vec![
        graph
            .root
            .clone()
            .ok_or("Cargo returned no editor image root")?,
    ];
    let mut reached = HashSet::new();
    while let Some(id) = pending.pop() {
        if !reached.insert(id.clone()) {
            continue;
        }
        if let Some(package) = metadata.packages.iter().find(|package| package.id == id) {
            let path = package
                .manifest_path
                .as_std_path()
                .canonicalize()
                .map_err(|error| error.to_string())?;
            if games.contains(&path) {
                return Err(format!(
                    "Editor code depends on game crate '{}'; move its editor code into a separate editor plugin",
                    package.name
                ));
            }
        }
        if let Some(node) = graph.nodes.iter().find(|node| node.id == id) {
            pending.extend(
                node.deps
                    .iter()
                    .filter(|edge| {
                        edge.dep_kinds
                            .iter()
                            .any(|kind| kind.kind == DependencyKind::Normal)
                    })
                    .map(|edge| edge.pkg.clone()),
            );
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/native_plugins/editor_image/toolchain.rs"]
mod toolchain_tests;

#[cfg(all(test, unix))]
#[path = "../tests/native_plugins/editor_image/shared_build.rs"]
mod shared_build_tests;

#[cfg(test)]
#[path = "../tests/native_plugins/editor_image/membership.rs"]
mod membership_tests;
