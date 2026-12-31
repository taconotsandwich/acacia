use std::{
    collections::HashSet,
    io,
    path::{Path, PathBuf},
    process::Command,
    time::Instant,
};

use acacia_asset::RuntimeRole;
use acacia_engine_identity::{EngineBuildIdentity, capture};
use cargo_metadata::{DependencyKind, Metadata, Package, PackageId};
use serde::{Deserialize, Serialize};

use super::{
    ResolvedNativePlugin, apply_runtime_role,
    image_manifest::script_dependencies,
    play_image::{PlayImageBuildError, ProjectImageBuildOptions, refresh_cargo_lock},
};

#[derive(Debug, thiserror::Error)]
pub enum EngineSourceError {
    #[error("benchmark engine root: {source}")]
    BenchmarkRootCanonicalize {
        #[source]
        source: io::Error,
    },
    #[error("benchmark source already configured")]
    BenchmarkRootAlreadyConfigured,
    #[error("{0}")]
    IO(#[from] io::Error),
    #[error("{0}")]
    Capture(#[from] capture::CaptureError),
    #[error(
        "the editor was built from {compiled}, but its engine source at {} is now {actual}; \
         rebuild the editor before building or loading native scripts",
        editor_root.display()
    )]
    EditorSourceChanged {
        compiled: Box<EngineBuildIdentity>,
        editor_root: PathBuf,
        actual: Box<EngineBuildIdentity>,
    },
    #[error(
        "project scripts use engine {project_commit} at {} (dirty: {project_dirty}), \
         but the editor uses {editor_commit} at {} (dirty: {editor_dirty}). \
         Use an editor built from the project's pinned engine, or update the project's \
         Cargo dependencies explicitly; native scripts were not built",
        project_root.display(),
        editor_root.display()
    )]
    EngineMismatch {
        project_commit: String,
        project_root: PathBuf,
        project_dirty: bool,
        editor_commit: String,
        editor_root: PathBuf,
        editor_dirty: bool,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EngineSource {
    pub root: PathBuf,
    pub identity: EngineBuildIdentity,
}

#[cfg(any(test, feature = "benchmarks"))]
static BENCHMARK_ENGINE_ROOT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

impl EngineSource {
    #[cfg(any(test, feature = "benchmarks"))]
    pub(super) fn set_benchmark_root(root: &Path) -> Result<(), EngineSourceError> {
        let root = root
            .canonicalize()
            .map_err(|source| EngineSourceError::BenchmarkRootCanonicalize { source })?;
        BENCHMARK_ENGINE_ROOT
            .set(root)
            .map_err(|_| EngineSourceError::BenchmarkRootAlreadyConfigured)
    }
    /// The engine source this tool runs from (`acacia_paths::engine_source_root`):
    /// an installed engine's snapshot, or the checkout cargo built it in.
    pub(super) fn editor_root() -> Result<PathBuf, EngineSourceError> {
        #[cfg(any(test, feature = "benchmarks"))]
        if let Some(root) = BENCHMARK_ENGINE_ROOT.get() {
            return Ok(root.clone());
        }
        Ok(acacia_paths::engine_source_root().canonicalize()?)
    }

    pub(super) fn resolve(
        project_root: &Path,
        build_root: &Path,
        plugins: &[ResolvedNativePlugin],
        options: ProjectImageBuildOptions<'_>,
        deadline: Option<Instant>,
        should_cancel: &(dyn Fn() -> bool + Send + Sync),
    ) -> Result<Self, PlayImageBuildError> {
        let editor = Self::editor_root()?;
        let metadata = if plugins.is_empty() {
            None
        } else {
            Some(resolve_script_graph(
                build_root,
                &project_root.join("engine"),
                &editor.join("Cargo.lock"),
                plugins,
                options,
                deadline,
                should_cancel,
            )?)
        };
        let root = match &metadata {
            Some(metadata) => select_root(metadata, &editor)?,
            None => editor,
        };
        let source = Self {
            identity: capture::from_source(&root)?,
            root,
        };
        source.require_current()?;
        Ok(source)
    }

    pub(super) fn require_current(&self) -> Result<(), EngineSourceError> {
        self.require_editor(&Self::editor_root()?, &acacia_engine_identity::compiled())
    }

    fn require_editor(&self, editor_root: &Path, compiled: &EngineBuildIdentity) -> Result<(), EngineSourceError> {
        capture::require_unchanged(&self.root, &self.identity)?;
        let editor = capture::from_source(editor_root)?;
        if &editor != compiled {
            return Err(EngineSourceError::EditorSourceChanged {
                compiled: Box::new(compiled.clone()),
                editor_root: editor_root.to_path_buf(),
                actual: Box::new(editor),
            });
        }
        // A dirty checkout only identifies that one directory. Equal Git commit
        // IDs cannot establish that two independently edited trees are identical.
        let same_tree = self.root.canonicalize()? == editor_root.canonicalize()?;
        if self.identity != editor || (!same_tree && (self.identity.is_dirty() || editor.is_dirty())) {
            return Err(EngineSourceError::EngineMismatch {
                project_commit: self.identity.commit().to_owned(),
                project_root: self.root.clone(),
                project_dirty: self.identity.is_dirty(),
                editor_commit: editor.commit().to_owned(),
                editor_root: editor_root.to_path_buf(),
                editor_dirty: editor.is_dirty(),
            });
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/native_plugins/engine_source.rs"]
mod tests;

/// The root of the engine at `engine` as the path dependencies of `packages`
/// spell it, or `engine` as given when they name no crate of that engine.
///
/// Cargo keeps a path's spelling in a package's identity. A generated crate
/// that reaches the engine through another symlink than the project's crates
/// would link a second copy of every engine crate, which Cargo refuses as a
/// package collision.
pub(super) fn spelled_root(packages: &[Package], engine: &Path) -> PathBuf {
    let Ok(canonical) = engine.canonicalize() else {
        return engine.to_path_buf();
    };
    packages
        .iter()
        .flat_map(|package| &package.dependencies)
        .filter_map(|dependency| dependency.path.as_ref()?.parent()?.parent())
        .find(|root| root.canonicalize().is_ok_and(|root| root == canonical))
        .map_or_else(|| engine.to_path_buf(), |root| root.as_std_path().to_path_buf())
}

fn resolve_script_graph(
    build_root: &Path,
    engine_root: &Path,
    engine_lock: &Path,
    plugins: &[ResolvedNativePlugin],
    options: ProjectImageBuildOptions<'_>,
    deadline: Option<Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<Metadata, PlayImageBuildError> {
    // Resolve the exact host feature selection in its own workspace, before
    // adding engine crates. This avoids both mixed-engine lockfile collisions
    // and features activated by unrelated members of an authored workspace.
    let probe = build_root.join("engine-resolution");
    std::fs::create_dir_all(probe.join("src"))?;
    let manifest = toml::Table::from_iter([
        (
            "package".into(),
            toml::Table::from_iter([
                ("name".into(), "acacia-script-resolution".into()),
                ("version".into(), "0.0.0".into()),
                ("edition".into(), "2021".into()),
                ("publish".into(), false.into()),
            ])
            .into(),
        ),
        ("workspace".into(), toml::Table::new().into()),
        (
            "dependencies".into(),
            script_dependencies(plugins, options.role, options.tests)?.into(),
        ),
    ]);
    std::fs::write(probe.join("Cargo.toml"), toml::to_string(&manifest)?)?;
    std::fs::write(probe.join("src/lib.rs"), "")?;
    // Start from the engine's resolution, as the image build does. Without a
    // lockfile Cargo reselects every registry dependency and cannot select a
    // version the engine still locks after it was yanked.
    refresh_cargo_lock(engine_lock, &probe)?;
    let target = match options.target {
        Some(target) => target.to_owned(),
        None => super::rustc_host_target(deadline, should_cancel)?,
    };
    let mut command = metadata_command(engine_root, &probe, &target, options.role)?;
    let output = acacia_process_supervisor::run_captured(
        &mut command,
        "resolve project script engine",
        deadline,
        should_cancel,
        &[],
    )?;
    if !output.status.success() {
        return Err(PlayImageBuildError::ScriptGraphNonZeroExit {
            status: output.status,
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        });
    }
    serde_json::from_slice(&output.stdout).map_err(PlayImageBuildError::InvalidScriptMetadataJson)
}

fn select_root(metadata: &Metadata, editor: &Path) -> Result<PathBuf, PlayImageBuildError> {
    let graph = metadata
        .resolve
        .as_ref()
        .ok_or(PlayImageBuildError::MissingScriptDependencyGraph)?;
    let root = graph
        .root
        .clone()
        .ok_or(PlayImageBuildError::MissingScriptResolutionRoot)?;
    let mut reached = HashSet::<PackageId>::new();
    let mut pending = vec![root];
    while let Some(id) = pending.pop() {
        if !reached.insert(id.clone()) {
            continue;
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
    let packages = metadata
        .packages
        .iter()
        .filter(|package| reached.contains(&package.id))
        .collect::<Vec<_>>();
    let mut selected = None;
    for package in &packages {
        if package.name != "acacia-script-rs" {
            continue;
        }
        // Cargo's package identity preserves symlink spelling. The generated
        // host must use that same path, even when another spelling identifies
        // the same checkout. Physical identity is checked separately above.
        let path = package.manifest_path.as_std_path().to_path_buf();
        let root = path
            .parent()
            .and_then(Path::parent)
            .and_then(Path::parent)
            .ok_or(PlayImageBuildError::ScriptApiMissingEngineRoot)?
            .to_path_buf();
        if root.join("crates/acacia-script-rs/Cargo.toml") != path {
            return Err(PlayImageBuildError::ScriptApiIncompleteEngineTree { path });
        }
        if selected.as_ref().is_some_and(|previous| previous != &root) {
            return Err(PlayImageBuildError::MultipleEngineSources);
        }
        selected = Some(root);
    }
    let selected = selected.unwrap_or_else(|| editor.to_path_buf());
    for package in packages {
        let relative = PathBuf::from("crates").join(package.name.as_str()).join("Cargo.toml");
        if !editor.join(&relative).is_file() {
            continue;
        }
        let expected = selected.join(relative);
        let actual = package.manifest_path.as_std_path();
        if actual != expected {
            return Err(PlayImageBuildError::ScriptDependencyEngineMismatch {
                package: package.name.to_string(),
                actual: actual.to_path_buf(),
                expected,
            });
        }
    }
    Ok(selected)
}

fn metadata_command(
    engine_root: &Path,
    probe: &Path,
    target: &str,
    role: RuntimeRole,
) -> Result<Command, PlayImageBuildError> {
    let mut command = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    command
        .args(["metadata", "--format-version", "1", "--filter-platform", target])
        .arg("--manifest-path")
        .arg(probe.join("Cargo.toml"))
        .current_dir(probe)
        .env_remove("CARGO_BUILD_TARGET");
    apply_runtime_role(&mut command, role);
    acacia_engine_identity::toolchain::configure(&mut command, engine_root)?;
    Ok(command)
}

#[cfg(test)]
#[path = "../tests/native_plugins/engine_source/toolchain.rs"]
mod toolchain_tests;
