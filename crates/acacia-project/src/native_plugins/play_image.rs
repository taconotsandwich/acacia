use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use acacia_asset::{hash_bytes, hash_file, Sha256Digest};
use acacia_engine_identity::{capture, EngineBuildIdentity};
use serde::{Deserialize, Serialize};

use super::ResolvedNativePlugin;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScriptImageMode {
    Play,
    Inspection,
}

impl ScriptImageMode {
    fn name(self) -> &'static str {
        match self {
            Self::Play => "acacia-project-play",
            Self::Inspection => "acacia-project-inspect",
        }
    }
}

const IMPORT_WORKER_NAME: &str = "acacia-import-worker";

#[derive(Debug, thiserror::Error)]
pub enum PlayImageBuildError {
    #[error(transparent)]
    Process(#[from] acacia_process_supervisor::ProcessRunError),
    #[error("{0}")]
    Other(String),
}

impl From<String> for PlayImageBuildError {
    fn from(message: String) -> Self {
        Self::Other(message)
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ProjectPlayImage {
    pub executable: PathBuf,
    pub manifest: PathBuf,
    pub editor_declarations: PathBuf,
    pub project_root: PathBuf,
    pub script_crates: Vec<PathBuf>,
}

impl ProjectPlayImage {
    pub fn load(project_root: &Path) -> Result<Self, String> {
        let project_root = project_root
            .canonicalize()
            .map_err(|error| error.to_string())?;
        let path = image_root(&project_root).join("current.json");
        let bytes = std::fs::read(&path)
            .map_err(|error| format!("read project Play image {}: {error}", path.display()))?;
        let mut image: Self = serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
        let manifest = crate::manifest::ProjectManifest::load(&project_root)
            .map_err(|error| error.to_string())?;
        let expected = super::resolve_native_plugins(&project_root, &manifest, None, &|| false)
            .map_err(|error| error.to_string())?
            .into_iter()
            .filter(|plugin| plugin.carries_rust_scripts)
            .map(|plugin| plugin.crate_dir)
            .collect::<Vec<_>>();
        let owned = image_root(&project_root)
            .join("images")
            .canonicalize()
            .map_err(|error| error.to_string())?;
        image.executable = image
            .executable
            .canonicalize()
            .map_err(|error| error.to_string())?;
        image.manifest = image
            .manifest
            .canonicalize()
            .map_err(|error| error.to_string())?;
        image.editor_declarations = image
            .editor_declarations
            .canonicalize()
            .map_err(|error| error.to_string())?;
        if image.project_root != project_root
            || image.script_crates != expected
            || !image.executable.starts_with(&owned)
            || !image.manifest.starts_with(&owned)
            || !image.editor_declarations.starts_with(&owned)
            || image.executable.parent() != image.manifest.parent()
            || image.executable.parent() != image.editor_declarations.parent()
            || !image.executable.is_file()
            || !image.manifest.is_file()
            || !image.editor_declarations.is_file()
        {
            return Err("project Play image is missing or belongs to a different project; rebuild native scripts".to_owned());
        }
        Ok(image)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ProjectImageBuildOptions<'a> {
    pub target: Option<&'a str>,
    pub release: bool,
    pub server: bool,
    pub mode: ScriptImageMode,
    pub tests: bool,
}

/// The generated crate and output paths shared by editor and build commands.
pub struct ProjectImageBuild {
    _lock: acacia_file_lock::FileLock,
    mode: ScriptImageMode,
    engine_root: PathBuf,
    engine_identity: EngineBuildIdentity,
    root: PathBuf,
    project_root: PathBuf,
    binary: PathBuf,
    target: Option<String>,
    release: bool,
    server: bool,
    tests: bool,
    script_crates: Vec<PathBuf>,
}

impl ProjectImageBuild {
    pub fn generate(
        project_root: &Path,
        plugins: &[ResolvedNativePlugin],
        options: ProjectImageBuildOptions<'_>,
        deadline: Option<Instant>,
        should_cancel: &(dyn Fn() -> bool + Send + Sync),
    ) -> Result<Self, PlayImageBuildError> {
        let ProjectImageBuildOptions {
            target,
            release,
            server,
            mode,
            tests,
        } = options;
        let project_root = project_root
            .canonicalize()
            .map_err(|error| error.to_string())?;
        let mut root = match mode {
            ScriptImageMode::Play => image_root(&project_root),
            ScriptImageMode::Inspection => {
                acacia_paths::project_cache_dir(&project_root).join("script-inspection")
            }
        };
        if tests {
            root.push("tests");
        }
        let source = root.join("source/src");
        std::fs::create_dir_all(&source).map_err(|error| error.to_string())?;
        let lock = super::open_build_lock("project-play", &root.join("build.lock"))
            .map_err(|error| error.to_string())?;
        let lock = acacia_process_supervisor::lock_file(
            lock,
            "lock project Play build",
            deadline,
            should_cancel,
        )?;
        let engine_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .ok_or_else(|| "engine workspace directory is missing".to_owned())?
            .to_path_buf();
        let engine_identity = capture::from_source(&engine_root)?;
        let (manifest, main) = render(plugins, server, mode, tests)?;
        write_if_changed(&root.join("source/Cargo.toml"), manifest.as_bytes())?;
        write_if_changed(&source.join("main.rs"), main.as_bytes())?;
        refresh_cargo_lock(&engine_root.join("Cargo.lock"), &root.join("source"))?;
        let mut binary = root.join("target");
        if let Some(target) = target {
            binary.push(target);
        }
        binary.push(if release { "release" } else { "debug" });
        binary.push(format!("{}{}", mode.name(), std::env::consts::EXE_SUFFIX));
        Ok(Self {
            _lock: lock,
            mode,
            engine_root,
            engine_identity,
            root,
            project_root,
            binary,
            target: target.map(str::to_owned),
            release,
            server,
            tests,
            script_crates: plugins
                .iter()
                .map(|plugin| plugin.crate_dir.clone())
                .collect(),
        })
    }

    pub fn command(&self) -> Result<Command, PlayImageBuildError> {
        capture::require_unchanged(&self.engine_root, &self.engine_identity)?;
        let mut command = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
        capture::configure(&mut command, &self.engine_identity)?;
        command
            .args(["build", "--manifest-path"])
            .arg(self.root.join("source/Cargo.toml"))
            .arg("--target-dir")
            .arg(self.root.join("target"))
            .arg("--bin")
            .arg(self.mode.name())
            .current_dir(&self.project_root)
            .env_remove("CARGO_BUILD_TARGET")
            .env_remove("ACACIA_SERVER");
        if let Some(target) = &self.target {
            command.arg("--target").arg(target);
        }
        if self.release {
            command.arg("--release");
        }
        if self.tests && self.mode == ScriptImageMode::Play {
            command.arg("--bin").arg(IMPORT_WORKER_NAME);
        }
        if self.server {
            command.env("ACACIA_SERVER", "1");
        }
        Ok(command)
    }

    /// Publish only after both compilation and metadata emission succeed.
    pub fn publish(
        &self,
        deadline: Option<Instant>,
        should_cancel: &(dyn Fn() -> bool + Send + Sync),
    ) -> Result<ProjectPlayImage, PlayImageBuildError> {
        acacia_process_supervisor::check_cancellation(
            "publish project Play image",
            deadline,
            should_cancel,
        )?;
        capture::require_unchanged(&self.engine_root, &self.engine_identity)?;
        let digest = hash_file(&self.binary).map_err(|error| error.to_string())?;
        let worker = (self.tests && self.mode == ScriptImageMode::Play).then(|| {
            self.binary.with_file_name(format!(
                "{IMPORT_WORKER_NAME}{}",
                std::env::consts::EXE_SUFFIX
            ))
        });
        let worker_digest = worker
            .as_deref()
            .map(hash_file)
            .transpose()
            .map_err(|error| format!("read project test import worker: {error}"))?;
        let image_key = match &worker_digest {
            Some(worker_digest) => format!("{digest}-{worker_digest}"),
            None => digest.to_string(),
        };
        let directory = self.root.join("images").join(image_key);
        std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
        let executable = directory.join(format!(
            "{}{}",
            self.mode.name(),
            std::env::consts::EXE_SUFFIX
        ));
        publish_executable(&self.binary, &executable, &digest)?;
        if let (Some(worker), Some(worker_digest)) = (worker, worker_digest) {
            let destination = directory.join(format!(
                "{IMPORT_WORKER_NAME}{}",
                std::env::consts::EXE_SUFFIX
            ));
            publish_executable(&worker, &destination, &worker_digest)?;
        }
        let manifest = directory.join("scripts.json");
        let pending_manifest = directory.join("scripts.pending");
        Self::emit_metadata(
            &executable,
            "--emit-script-manifests",
            &pending_manifest,
            deadline,
            should_cancel,
        )?;
        let bytes = std::fs::read(&pending_manifest)
            .map_err(|error| format!("read project Play metadata: {error}"))?;
        serde_json::from_slice::<acacia_script_manifest::ScriptManifestJson>(&bytes)
            .map_err(|error| format!("invalid project Play metadata: {error}"))?;
        let editor_declarations = directory.join("editor-declarations.json");
        let pending_declarations = directory.join("editor-declarations.pending");
        Self::emit_metadata(
            &executable,
            "--emit-editor-declarations",
            &pending_declarations,
            deadline,
            should_cancel,
        )?;
        let json = std::fs::read_to_string(&pending_declarations)
            .map_err(|error| format!("read project editor declarations: {error}"))?;
        acacia_script_manifest::editor::parse_declarations(&json)
            .map_err(|error| format!("invalid project editor declarations: {error}"))?;
        for (pending, published) in [
            (&pending_manifest, &manifest),
            (&pending_declarations, &editor_declarations),
        ] {
            if published.exists()
                && std::fs::read(pending).map_err(|error| error.to_string())?
                    != std::fs::read(published).map_err(|error| error.to_string())?
            {
                return Err("project Play metadata changed without a new executable"
                    .to_owned()
                    .into());
            }
        }
        acacia_process_supervisor::check_cancellation(
            "publish project Play metadata",
            deadline,
            should_cancel,
        )?;
        std::fs::rename(pending_manifest, &manifest).map_err(|error| error.to_string())?;
        std::fs::rename(pending_declarations, &editor_declarations)
            .map_err(|error| error.to_string())?;
        let image = ProjectPlayImage {
            executable,
            manifest,
            editor_declarations,
            project_root: self.project_root.clone(),
            script_crates: self.script_crates.clone(),
        };
        if self.server || self.mode == ScriptImageMode::Inspection {
            return Ok(image);
        }
        let bytes = serde_json::to_vec(&image).map_err(|error| error.to_string())?;
        let pending = self.root.join("current.pending");
        std::fs::write(&pending, bytes).map_err(|error| error.to_string())?;
        std::fs::rename(pending, self.root.join("current.json"))
            .map_err(|error| error.to_string())?;
        Ok(image)
    }

    fn emit_metadata(
        executable: &Path,
        option: &str,
        destination: &Path,
        deadline: Option<Instant>,
        should_cancel: &(dyn Fn() -> bool + Send + Sync),
    ) -> Result<(), PlayImageBuildError> {
        match std::fs::remove_file(destination) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.to_string().into()),
        }
        let mut command = Command::new(executable);
        command.arg(option).arg(destination);
        let limit = Instant::now() + Duration::from_secs(60);
        let output = acacia_process_supervisor::run_captured(
            &mut command,
            "project Play metadata",
            Some(deadline.map_or(limit, |end| end.min(limit))),
            should_cancel,
        )?;
        if !output.status.success() {
            return Err(format!(
                "project Play metadata failed: {}",
                String::from_utf8_lossy(&output.stderr)
            )
            .into());
        }
        Ok(())
    }
}

pub fn image_root(project_root: &Path) -> PathBuf {
    acacia_paths::project_cache_dir(project_root).join("play")
}

fn publish_executable(
    source: &Path,
    destination: &Path,
    digest: &Sha256Digest,
) -> Result<(), String> {
    if !destination.is_file() {
        let pending = destination.with_extension("pending");
        std::fs::copy(source, &pending).map_err(|error| error.to_string())?;
        std::fs::rename(&pending, destination).map_err(|error| error.to_string())?;
    }
    if &hash_file(destination).map_err(|error| error.to_string())? != digest {
        return Err(format!(
            "published executable {} does not match its build",
            destination.display()
        ));
    }
    Ok(())
}

fn refresh_cargo_lock(engine_lock: &Path, source: &Path) -> Result<(), String> {
    let bytes = std::fs::read(engine_lock).map_err(|error| error.to_string())?;
    let digest = hash_bytes(&bytes);
    let receipt = source.join("engine-lock.sha256");
    let cargo_lock = source.join("Cargo.lock");
    // Cargo adds project dependencies and prunes unused engine packages. Keep
    // those resolutions until the engine lockfile used to seed them changes.
    if cargo_lock.is_file()
        && std::fs::read_to_string(&receipt).ok().as_deref() == Some(digest.as_str())
    {
        return Ok(());
    }
    let pending = source.join("Cargo.lock.pending");
    std::fs::write(&pending, bytes).map_err(|error| error.to_string())?;
    std::fs::rename(pending, cargo_lock).map_err(|error| error.to_string())?;
    std::fs::write(receipt, digest.as_str()).map_err(|error| error.to_string())?;
    Ok(())
}

fn write_if_changed(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if std::fs::read(path).ok().as_deref() != Some(bytes) {
        std::fs::write(path, bytes).map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn render(
    plugins: &[ResolvedNativePlugin],
    server: bool,
    mode: ScriptImageMode,
    tests: bool,
) -> Result<(String, String), String> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .ok_or("engine crates directory is missing")?;
    let mut manifest = toml::Table::new();
    let mut package = toml::Table::from_iter([
        ("name".into(), mode.name().into()),
        ("version".into(), "0.0.0".into()),
        ("edition".into(), "2021".into()),
        ("publish".into(), false.into()),
    ]);
    if mode == ScriptImageMode::Play {
        package.insert(
            "build".into(),
            crates
                .join("acacia-play-child/build.rs")
                .display()
                .to_string()
                .into(),
        );
    }
    manifest.insert("package".into(), toml::Value::Table(package));
    manifest.insert("workspace".into(), toml::Value::Table(toml::Table::new()));
    let workspace = crates
        .parent()
        .ok_or("engine workspace directory is missing")?;
    let workspace_manifest =
        std::fs::read_to_string(workspace.join("Cargo.toml")).map_err(|error| error.to_string())?;
    let workspace_manifest: toml::Table =
        toml::from_str(&workspace_manifest).map_err(|error| error.to_string())?;
    inherit_profiles(&mut manifest, &workspace_manifest, mode);
    let mut dependencies = toml::Table::new();
    dependencies.insert(
        "acacia-play-child".into(),
        toml::Value::Table(toml::Table::from_iter([
            (
                "path".into(),
                crates
                    .join("acacia-play-child")
                    .display()
                    .to_string()
                    .into(),
            ),
            ("default-features".into(), false.into()),
            (
                "features".into(),
                toml::Value::Array(if mode == ScriptImageMode::Play {
                    vec!["play-backend".into()]
                } else {
                    vec![]
                }),
            ),
        ])),
    );
    let mut main = String::new();
    if tests && mode == ScriptImageMode::Play {
        dependencies
            .get_mut("acacia-play-child")
            .and_then(toml::Value::as_table_mut)
            .expect("play child dependency is a table")
            .insert(
                "features".into(),
                toml::Value::Array(vec!["project-tests".into()]),
            );
        dependencies.insert(
            "acacia-import".into(),
            toml::Value::Table(toml::Table::from_iter([
                (
                    "path".into(),
                    crates.join("acacia-import").display().to_string().into(),
                ),
                (
                    "features".into(),
                    toml::Value::Array(vec!["import-worker".into()]),
                ),
            ])),
        );
        manifest.insert(
            "bin".into(),
            toml::Value::Array(vec![toml::Value::Table(toml::Table::from_iter([
                ("name".into(), IMPORT_WORKER_NAME.into()),
                (
                    "path".into(),
                    crates
                        .join("acacia-import/src/bin/acacia-import-worker.rs")
                        .display()
                        .to_string()
                        .into(),
                ),
            ]))]),
        );
    }
    for (index, plugin) in plugins.iter().enumerate() {
        let linkable = plugin
            .cargo_manifest
            .get("lib")
            .and_then(|lib| lib.get("crate-type"))
            .is_none_or(|kinds| {
                kinds.as_array().is_some_and(|kinds| {
                    kinds
                        .iter()
                        .any(|kind| matches!(kind.as_str(), Some("lib" | "rlib")))
                })
            });
        if !linkable {
            return Err(format!(
                "native plugin '{}' must include 'rlib' in [lib].crate-type to link its scripts",
                plugin.key
            ));
        }
        let alias = format!("project_script_{index}");
        let mut dependency = toml::Table::from_iter([
            ("path".into(), plugin.crate_dir.display().to_string().into()),
            ("package".into(), plugin.package_name.clone().into()),
        ]);
        if server
            && plugin
                .cargo_manifest
                .get("features")
                .and_then(|features| features.get("server"))
                .is_some()
        {
            dependency.insert("default-features".into(), false.into());
            dependency.insert("features".into(), toml::Value::Array(vec!["server".into()]));
        }
        if tests && plugin.declares_test_feature() {
            let features = dependency
                .entry("features")
                .or_insert_with(|| toml::Value::Array(Vec::new()));
            features
                .as_array_mut()
                .expect("dependency features are an array")
                .push("acacia-tests".into());
        }
        dependencies.insert(alias.clone(), toml::Value::Table(dependency));
        main.push_str(&format!("extern crate {alias};\n"));
    }
    manifest.insert("dependencies".into(), toml::Value::Table(dependencies));
    main.push_str("fn main() -> std::process::ExitCode { acacia_play_child::main() }\n");
    Ok((
        toml::to_string(&manifest).map_err(|error| error.to_string())?,
        main,
    ))
}

fn inherit_profiles(
    manifest: &mut toml::Table,
    workspace_manifest: &toml::Table,
    mode: ScriptImageMode,
) {
    if let Some(profiles) = workspace_manifest.get("profile") {
        let mut profiles = profiles.clone();
        if mode == ScriptImageMode::Inspection {
            for (_, profile) in profiles
                .as_table_mut()
                .into_iter()
                .flat_map(|table| table.iter_mut())
            {
                if let Some(packages) = profile
                    .get_mut("package")
                    .and_then(toml::Value::as_table_mut)
                {
                    packages.retain(|name, _| name == "*");
                }
            }
        }
        manifest.insert("profile".into(), profiles);
    }
}

#[cfg(test)]
#[path = "../tests/native_plugins/play_image_profiles.rs"]
mod profile_tests;

#[cfg(all(test, unix))]
#[path = "../tests/native_plugins/play_image.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/native_plugins/play_image_lockfile.rs"]
mod lockfile_tests;
