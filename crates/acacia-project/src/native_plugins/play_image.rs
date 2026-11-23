use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use acacia_asset::{Sha256Digest, hash_bytes, hash_file};
use acacia_engine_identity::{EngineBuildIdentity, capture};
use serde::{Deserialize, Serialize};

pub use super::engine_source::EngineSource;
use super::{ResolvedNativePlugin, image_manifest::render};

#[cfg(any(test, feature = "benchmarks"))]
pub mod benchmarks;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScriptImageMode {
    Play,
    Inspection,
}

impl ScriptImageMode {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Play => "acacia-project-play",
            Self::Inspection => "acacia-project-inspect",
        }
    }
}

pub(super) const IMPORT_WORKER_NAME: &str = "acacia-import-worker";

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
    pub engine_source: EngineSource,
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
        image.engine_source.require_current()?;
        let manifest = crate::manifest::ProjectManifest::load(&project_root)
            .map_err(|error| error.to_string())?;
        let expected = super::resolve_native_plugins(&project_root, &manifest, None, &|| false)
            .map_err(|error| error.to_string())?
            .into_iter()
            .filter(|plugin| plugin.links_script_api)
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
    build_dir: super::shared_build::SharedBuildDir,
    root: PathBuf,
    project_root: PathBuf,
    binary: PathBuf,
    target: Option<String>,
    release: bool,
    server: bool,
    tests: bool,
    audio_asio: bool,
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
        let (root, lock) = lock_build(&project_root, mode, tests, deadline, should_cancel)?;
        let source = root.join("source/src");
        let engine_source = EngineSource::resolve(
            &project_root,
            &root,
            plugins,
            options,
            deadline,
            should_cancel,
        )?;
        let engine_root = engine_source.root.clone();
        let engine_identity = engine_source.identity.clone();
        let build_dir = super::shared_build::directory(
            &engine_source,
            &project_root,
            target,
            deadline,
            should_cancel,
        )?;
        let project_manifest = crate::manifest::ProjectManifest::load(&project_root)
            .map_err(|error| error.to_string())?;
        let (manifest, main) = render(
            &project_root,
            &engine_root,
            plugins,
            server,
            mode,
            tests,
            &project_manifest,
        )?;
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
            build_dir,
            root,
            project_root,
            binary,
            target: target.map(str::to_owned),
            release,
            server,
            tests,
            audio_asio: project_manifest.build.features.audio_asio,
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
            .env("CARGO_BUILD_BUILD_DIR", self.build_dir.path())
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
        if self.audio_asio && !self.server && self.mode == ScriptImageMode::Play {
            let host;
            let target = if let Some(target) = &self.target {
                target.as_str()
            } else {
                host = super::rustc_host_target(None, &|| false)
                    .map_err(|error| PlayImageBuildError::Other(error.to_string()))?;
                host.as_str()
            };
            if target.contains("-windows-") {
                crate::toolchain::configure_asio(&mut command, target)
                    .map_err(|error| PlayImageBuildError::Other(error.to_string()))?;
            }
        }
        acacia_engine_identity::toolchain::configure(&mut command, &self.engine_root)?;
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
            engine_source: EngineSource {
                root: self.engine_root.clone(),
                identity: self.engine_identity.clone(),
            },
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

fn lock_build(
    project_root: &Path,
    mode: ScriptImageMode,
    tests: bool,
    deadline: Option<Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<(PathBuf, acacia_file_lock::FileLock), PlayImageBuildError> {
    let mut root = match mode {
        ScriptImageMode::Play => image_root(project_root),
        ScriptImageMode::Inspection => {
            acacia_paths::project_cache_dir(project_root).join("script-inspection")
        }
    };
    if tests {
        root.push("tests");
    }
    std::fs::create_dir_all(root.join("source/src")).map_err(|error| error.to_string())?;
    let lock = super::open_build_lock("project-play", &root.join("build.lock"))
        .map_err(|error| error.to_string())?;
    let lock = acacia_process_supervisor::lock_file(
        lock,
        "lock project Play build",
        deadline,
        should_cancel,
    )?;
    Ok((root, lock))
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

pub(super) fn refresh_cargo_lock(engine_lock: &Path, source: &Path) -> Result<(), String> {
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

#[cfg(test)]
#[path = "../tests/native_plugins/play_image_profiles.rs"]
mod profile_tests;

#[cfg(test)]
#[path = "../tests/native_plugins/play_image_backends.rs"]
mod backend_tests;

#[cfg(test)]
#[path = "../tests/native_plugins/play_image_audio.rs"]
mod audio_tests;

#[cfg(test)]
#[path = "../tests/native_plugins/play_image_packages.rs"]
mod package_tests;

#[cfg(all(test, unix))]
#[path = "../tests/native_plugins/play_image.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/native_plugins/play_image_lockfile.rs"]
mod lockfile_tests;

#[cfg(test)]
#[path = "../tests/native_plugins/play_image/toolchain.rs"]
mod toolchain_tests;

#[cfg(test)]
#[path = "../tests/native_plugins/play_image_shared_build.rs"]
mod shared_build_tests;
