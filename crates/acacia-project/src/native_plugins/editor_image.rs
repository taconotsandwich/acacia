use std::{
    collections::HashSet,
    ffi::OsStr,
    io,
    path::{Path, PathBuf},
    process::Command,
};

use acacia_asset::RuntimeRole;
use cargo_metadata::{DependencyKind, Metadata, Package};
use serde::{Deserialize, Serialize};

use super::apply_runtime_role;
use crate::{
    cargo_workspace::ProjectWorkspaceError,
    manifest::{ManifestError, ProjectKind, ProjectManifest},
};

#[derive(Debug, thiserror::Error)]
pub enum EditorImageError {
    #[error("{0}")]
    Manifest(#[from] ManifestError),
    #[error("{0}")]
    Workspace(#[from] ProjectWorkspaceError),
    #[error("{0}")]
    IO(#[from] io::Error),
    #[error("{0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    TomlDeserialize(#[from] toml::de::Error),
    #[error("{0}")]
    TomlSerialize(#[from] toml::ser::Error),
    #[error("{0}")]
    Process(#[from] acacia_process_supervisor::ProcessRunError),
    #[error("{0}")]
    Capture(#[from] acacia_engine_identity::capture::CaptureError),
    #[error("{0}")]
    Toolchain(#[from] acacia_engine_identity::toolchain::ToolchainError),
    #[error("{0}")]
    Declarations(#[from] acacia_script_manifest::editor::DeclarationError),
    #[error("{0}")]
    NativePlugin(#[from] super::NativePluginError),
    #[error("{0}")]
    EngineSource(#[from] super::EngineSourceError),
    #[error("{0}")]
    SharedBuild(#[source] Box<super::play_image::PlayImageBuildError>),
    #[error("The Rust editor image belongs to a different editor plugin graph; rebuild the project's plugins")]
    GraphMismatch,
    #[error("The editor image is outside this project's editor build directory")]
    OutsideBuildDir { path: PathBuf },
    #[error("Editor plugin build cancelled")]
    Cancelled,
    #[error("editor plugin '{key}' must be a member of the project workspace {}", workspace_manifest.display())]
    PluginNotWorkspaceMember { key: String, workspace_manifest: PathBuf },
    #[error("build Rust editor code exited with {status}\n{stderr}")]
    CargoBuildNonZeroExit {
        status: std::process::ExitStatus,
        stderr: String,
    },
    #[error("Editor plugin Cargo.toml has no package name")]
    MissingPluginPackageName { path: PathBuf },
    #[error("Cargo returned no editor dependency graph")]
    MissingDependencyGraph,
    #[error("Cargo returned no editor image root")]
    MissingImageRoot,
    #[error("Editor code depends on game crate '{crate_name}'; move its editor code into a separate editor plugin")]
    GameCrateDependency { crate_name: String },
}

impl From<super::play_image::PlayImageBuildError> for EditorImageError {
    fn from(source: super::play_image::PlayImageBuildError) -> Self {
        Self::SharedBuild(Box::new(source))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditorImage {
    pub library: PathBuf,
    pub declarations: PathBuf,
    project: PathBuf,
    plugins: Vec<(String, PathBuf, crate::native_plugin_features::NativePluginFeatures)>,
    games: Vec<PathBuf>,
}

pub fn image_root(project: &Path) -> PathBuf {
    acacia_paths::project_cache_dir(project).join("editor-plugins")
}

impl EditorImage {
    pub fn load(project: &Path) -> Result<Option<Self>, EditorImageError> {
        let manifest = ProjectManifest::load(project)?;
        let pointer = image_root(project).join("current.json");
        if manifest.editor_plugins.is_empty() || !pointer.exists() {
            return Ok(None);
        }
        let image: Self = serde_json::from_slice(&std::fs::read(pointer)?)?;
        if image.project != project.canonicalize()?
            || image.plugins != plugin_identities(project, &manifest)?
            || image.games != game_identities(project, &manifest)?
        {
            return Err(EditorImageError::GraphMismatch);
        }
        let root = image_root(project).canonicalize()?;
        for path in [&image.library, &image.declarations] {
            if !path.canonicalize()?.starts_with(&root) {
                return Err(EditorImageError::OutsideBuildDir { path: path.clone() });
            }
        }
        Ok(Some(image))
    }
}

pub fn build(
    project: &Path,
    manifest: &ProjectManifest,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<Option<EditorImage>, EditorImageError> {
    if manifest.editor_plugins.is_empty() {
        return Ok(None);
    }
    let project = project.canonicalize()?;
    let root = image_root(&project);
    std::fs::create_dir_all(&root)?;
    let lock = super::open_build_lock("editor-plugins", &root.join("build.lock"))?;
    let _lock = acacia_process_supervisor::lock_file(lock, "build editor plugins", None, should_cancel)?;
    let engine = super::EngineSource::editor_root()?;
    check_editor_plugin_dependencies(&project, &engine, manifest)?;
    let members = project_members(&project, &engine, manifest, should_cancel)?;
    let generation = root.join(uuid::Uuid::new_v4().to_string());
    let source = generation.join("source");
    std::fs::create_dir_all(source.join("src/bin"))?;
    let spelled_engine = super::engine_source::spelled_root(&members, &engine);
    let (cargo, library) = sources(&project, &spelled_engine, manifest)?;
    std::fs::write(source.join("Cargo.toml"), cargo)?;
    std::fs::write(source.join("src/lib.rs"), library)?;
    std::fs::write(
        source.join("src/bin/declarations.rs"),
        concat!(
            "fn main() {\n",
            "    let text = match acacia_project_editor_image::declarations() {\n",
            "        Ok(text) => text,\n",
            "        Err(error) => {\n",
            "            eprintln!(\"{error}\");\n",
            "            std::process::exit(1);\n",
            "        }\n",
            "    };\n",
            "    std::fs::write(std::env::args_os().nth(1).unwrap(), text).unwrap();\n",
            "}\n",
        ),
    )?;
    seed_cargo_lock(&engine, &source)?;
    let mut metadata = command(&source, &engine, ["metadata", "--format-version", "1"])?;
    let output = run(&mut metadata, should_cancel)?;
    let graph: Metadata = serde_json::from_slice(&output)?;
    reject_game_dependencies(&project, manifest, &graph)?;
    let engine_source = super::EngineSource {
        root: engine.clone(),
        identity: acacia_engine_identity::capture::from_source(&engine)?,
    };
    let build_dir = super::shared_build::directory(&engine_source, &source, None, None, should_cancel)?;
    let target = root.join("target");
    let mut cargo = command(
        &source,
        &engine,
        [OsStr::new("build"), OsStr::new("--target-dir"), target.as_os_str()],
    )?;
    acacia_engine_identity::capture::configure(&mut cargo, &engine_source.identity)?;
    cargo.env("CARGO_BUILD_BUILD_DIR", build_dir.path());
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
    )?;
    let mut emit = Command::new(output.join(format!("declarations{}", std::env::consts::EXE_SUFFIX)));
    emit.arg(&image.declarations);
    run(&mut emit, should_cancel)?;
    let document = std::fs::read_to_string(&image.declarations)?;
    acacia_script_manifest::editor::parse_declarations(&document)?;
    if should_cancel() {
        return Err(EditorImageError::Cancelled);
    }
    let pointer = root.join("next.json");
    std::fs::write(&pointer, serde_json::to_vec(&image)?)?;
    std::fs::rename(pointer, root.join("current.json"))?;
    Ok(Some(image))
}

pub(super) fn check_editor_plugin_dependencies(
    project: &Path,
    engine: &Path,
    manifest: &ProjectManifest,
) -> Result<(), EditorImageError> {
    if manifest.project.kind == ProjectKind::Tool {
        return Ok(());
    }
    let mut entries: Vec<_> = manifest.editor_plugins.iter().collect();
    entries.sort_by_key(|&(key, _)| key);
    for (key, entry) in entries {
        let crate_dir_path = project.join(&entry.path);
        let crate_dir = std::fs::canonicalize(&crate_dir_path).map_err(|source| {
            super::NativePluginError::ResolvePluginDirectory {
                plugin: key.clone(),
                path: crate_dir_path,
                source,
            }
        })?;
        let manifest_path = crate_dir.join("Cargo.toml");
        let manifest_text =
            std::fs::read_to_string(&manifest_path).map_err(|source| super::NativePluginError::ReadManifest {
                plugin: key.clone(),
                path: manifest_path.clone(),
                source,
            })?;
        let cargo_manifest = toml::from_str::<toml::Value>(&manifest_text).map_err(|source| {
            super::NativePluginError::ParseManifest {
                plugin: key.clone(),
                path: manifest_path,
                source: Box::new(source),
            }
        })?;
        super::engine_dependencies::check(
            &super::engine_dependencies::PluginCrate {
                key,
                crate_dir: &crate_dir,
                cargo_manifest: &cargo_manifest,
                features: &entry.cargo.features,
            },
            engine,
        )?;
    }
    Ok(())
}

/// The crates of the project's workspace, once every editor plugin is one of
/// them.
fn project_members(
    project: &Path,
    engine: &Path,
    manifest: &ProjectManifest,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<Vec<Package>, EditorImageError> {
    crate::cargo_workspace::load(project)?;
    let mut metadata = command(project, engine, ["metadata", "--format-version", "1", "--no-deps"])?;
    let graph: Metadata = serde_json::from_slice(&run(&mut metadata, should_cancel)?)?;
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
            return Err(EditorImageError::PluginNotWorkspaceMember {
                key,
                workspace_manifest: project.join("Cargo.toml"),
            });
        }
    }
    Ok(graph.packages)
}

fn plugin_identities(
    project: &Path,
    manifest: &ProjectManifest,
) -> Result<Vec<(String, PathBuf, crate::native_plugin_features::NativePluginFeatures)>, EditorImageError> {
    let mut plugins = manifest
        .editor_plugins
        .iter()
        .map(|(name, entry)| {
            Ok((
                name.clone(),
                project.join(&entry.path).canonicalize()?,
                entry.cargo.selected(false, false),
            ))
        })
        .collect::<Result<Vec<_>, EditorImageError>>()?;
    plugins.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(plugins)
}

fn game_identities(project: &Path, manifest: &ProjectManifest) -> Result<Vec<PathBuf>, EditorImageError> {
    let mut games = manifest
        .native_plugins
        .values()
        .filter_map(|entry| entry.crate_path())
        .map(|path| project.join(path).canonicalize().map_err(EditorImageError::from))
        .collect::<Result<Vec<_>, _>>()?;
    games.sort();
    games.dedup();
    Ok(games)
}

fn command(
    source: &Path,
    engine: &Path,
    arguments: impl IntoIterator<Item = impl AsRef<OsStr>>,
) -> Result<Command, EditorImageError> {
    let mut command = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    command
        .args(arguments)
        .current_dir(source)
        .env_remove("CARGO_BUILD_TARGET");
    apply_runtime_role(&mut command, RuntimeRole::Client);
    acacia_engine_identity::toolchain::configure(&mut command, engine)?;
    Ok(command)
}

fn run(command: &mut Command, should_cancel: &(dyn Fn() -> bool + Send + Sync)) -> Result<Vec<u8>, EditorImageError> {
    let output = acacia_process_supervisor::run_captured(command, "build Rust editor code", None, should_cancel)?;
    if !output.status.success() {
        return Err(EditorImageError::CargoBuildNonZeroExit {
            status: output.status,
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        });
    }
    Ok(output.stdout)
}

fn sources(project: &Path, engine: &Path, manifest: &ProjectManifest) -> Result<(String, String), EditorImageError> {
    let mut dependencies = toml::Table::new();
    dependencies.insert(
        "acacia-editor-rs".into(),
        toml::Table::from_iter([(
            "path".into(),
            engine.join("crates/acacia-editor-rs").display().to_string().into(),
        )])
        .into(),
    );
    let mut entries: Vec<_> = manifest.editor_plugins.iter().collect();
    entries.sort_by_key(|(key, _)| *key);
    let mut library = String::new();
    for (index, (_, entry)) in entries.into_iter().enumerate() {
        let directory = project.join(&entry.path).canonicalize()?;
        let manifest_path = directory.join("Cargo.toml");
        let cargo: toml::Value = toml::from_str(&std::fs::read_to_string(&manifest_path)?)?;
        let name = cargo
            .get("package")
            .and_then(|package| package.get("name"))
            .and_then(toml::Value::as_str)
            .ok_or(EditorImageError::MissingPluginPackageName { path: manifest_path })?;
        let mut dependency = entry.cargo.dependency_fields();
        dependency.insert("path".into(), directory.display().to_string().into());
        dependency.insert("package".into(), name.into());
        dependencies.insert(format!("editor_plugin_{index}"), dependency.into());
        library.push_str(&format!("extern crate editor_plugin_{index};\n"));
    }
    library.push_str(concat!(
        "acacia_editor_rs::export_editor_plugin!();\n",
        "pub fn declarations() -> Result<String, acacia_editor_rs::EditorDeclarationsError> {\n",
        "    acacia_editor_rs::declarations()\n",
        "}\n",
    ));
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
    cargo.insert("profile".into(), crate::cargo_workspace::profiles(project)?.into());
    Ok((toml::to_string(&cargo)?, library))
}

fn reject_game_dependencies(
    project: &Path,
    manifest: &ProjectManifest,
    metadata: &Metadata,
) -> Result<(), EditorImageError> {
    let games: HashSet<_> = manifest
        .native_plugins
        .values()
        .filter_map(|entry| project.join(entry.crate_path()?).join("Cargo.toml").canonicalize().ok())
        .collect();
    let graph = metadata
        .resolve
        .as_ref()
        .ok_or(EditorImageError::MissingDependencyGraph)?;
    let mut pending = vec![graph.root.clone().ok_or(EditorImageError::MissingImageRoot)?];
    let mut reached = HashSet::new();
    while let Some(id) = pending.pop() {
        if !reached.insert(id.clone()) {
            continue;
        }
        if let Some(package) = metadata.packages.iter().find(|package| package.id == id) {
            let path = package.manifest_path.as_std_path().canonicalize()?;
            if games.contains(&path) {
                return Err(EditorImageError::GameCrateDependency {
                    crate_name: package.name.to_string(),
                });
            }
        }
        if let Some(node) = graph.nodes.iter().find(|node| node.id == id) {
            pending.extend(
                node.deps
                    .iter()
                    .filter(|edge| edge.dep_kinds.iter().any(|kind| kind.kind == DependencyKind::Normal))
                    .map(|edge| edge.pkg.clone()),
            );
        }
    }
    Ok(())
}

/// Seeds the generated crate's lockfile with the engine source's, written as
/// a fresh file Cargo may update even when the engine source is read-only, as
/// in an installed engine.
fn seed_cargo_lock(engine: &Path, source: &Path) -> Result<(), io::Error> {
    std::fs::write(source.join("Cargo.lock"), std::fs::read(engine.join("Cargo.lock"))?)
}

#[cfg(test)]
#[path = "../tests/native_plugins/editor_image/toolchain.rs"]
mod toolchain_tests;

#[cfg(all(test, unix))]
#[path = "../tests/native_plugins/editor_image/lockfile.rs"]
mod lockfile_tests;

#[cfg(all(test, unix))]
#[path = "../tests/native_plugins/editor_image/shared_build.rs"]
mod shared_build_tests;

#[cfg(test)]
#[path = "../tests/native_plugins/editor_image/membership.rs"]
mod membership_tests;
