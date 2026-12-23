use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use acacia_asset::{RuntimeRole, Sha256Digest, hash_bytes, hash_file};
use acacia_engine_identity::{EngineBuildIdentity, capture};
use serde::{Deserialize, Serialize};

pub use super::engine_source::{EngineSource, EngineSourceError};
use super::{
    NativePluginError, ResolvedNativePlugin, apply_runtime_role,
    image_manifest::{ImageFeatures, render_selected},
};
use crate::manifest::{BuildFeaturesSection, ManifestError, ProjectManifest};

#[cfg(test)]
use super::image_manifest::render;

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

/// Which project-test harness, if any, a generated Play image links.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
pub enum ProjectTestImage {
    #[default]
    None,
    App,
    Editor,
}

impl ProjectTestImage {
    pub(super) const fn is_enabled(self) -> bool {
        !matches!(self, Self::None)
    }

    pub(super) const fn child_backend_feature(self) -> &'static str {
        match self {
            Self::None => "play-backend",
            Self::App => "project-tests",
            Self::Editor => "editor-project-tests",
        }
    }

    pub(super) const fn cache_subdir(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::App => Some("tests"),
            Self::Editor => Some("editor-tests"),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum PlayImageBuildError {
    #[error(transparent)]
    Process(#[from] acacia_process_supervisor::ProcessRunError),
    #[error(transparent)]
    Capture(#[from] acacia_engine_identity::capture::CaptureError),
    #[error(transparent)]
    Toolchain(#[from] acacia_engine_identity::toolchain::ToolchainError),
    #[error("{0}")]
    EngineSource(#[source] Box<EngineSourceError>),
    #[error("{0}")]
    Manifest(#[from] ManifestError),
    #[error("{0}")]
    NativePlugin(#[source] Box<NativePluginError>),
    #[error("{0}")]
    PlayImage(#[source] Box<PlayImageError>),
    #[error("{0}")]
    CargoWorkspace(#[from] crate::cargo_workspace::ProjectWorkspaceError),
    #[error("{0}")]
    AsioToolchain(#[from] crate::toolchain::ToolchainError),
    #[error("{0}")]
    Paths(#[from] acacia_paths::AcaciaPathError),
    #[error("{0}")]
    IO(#[from] io::Error),
    #[error("read project Play metadata: {0}")]
    ReadMetadata(#[source] io::Error),
    #[error("read project editor declarations: {0}")]
    ReadEditorDeclarations(#[source] io::Error),
    #[error("create {}: {source}", path.display())]
    CreateSharedBuildDir {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("lock {}: {source}", path.display())]
    LockSharedBuildDir {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("mark {} used: {source}", path.display())]
    MarkSharedBuildDirUsed {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("open {}: {source}", path.display())]
    OpenSharedBuildLock {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{0}")]
    Json(#[from] serde_json::Error),
    #[error("invalid project Play metadata: {0}")]
    InvalidMetadataJson(#[source] serde_json::Error),
    #[error("invalid project script cargo metadata: {0}")]
    InvalidScriptMetadataJson(#[source] serde_json::Error),
    #[error("invalid project editor declarations: {0}")]
    EditorDeclarations(#[from] acacia_script_manifest::editor::DeclarationError),
    #[error("{0}")]
    TomlSerialize(#[from] toml::ser::Error),
    #[error("{0}")]
    ToolchainVersionUtf8(#[from] std::string::FromUtf8Error),
    #[error("native plugin '{plugin}' must include 'rlib' in [lib].crate-type to link its scripts")]
    PluginNotLinkable { plugin: String },
    #[error("project Play metadata changed without a new executable")]
    MetadataChangedWithoutNewExecutable,
    #[error("project Play image inputs changed during the build")]
    InputsChangedDuringBuild,
    #[error("project Play metadata failed ({status}): {stderr}")]
    MetadataNonZeroExit {
        status: std::process::ExitStatus,
        stderr: String,
    },
    #[error("published executable {} does not match its build", path.display())]
    PublishedExecutableDigestMismatch { path: PathBuf },
    #[error("could not resolve the project's Rust script dependencies before selecting its engine: {stderr}")]
    ScriptGraphNonZeroExit {
        status: std::process::ExitStatus,
        stderr: String,
    },
    #[error("Cargo returned no script dependency graph")]
    MissingScriptDependencyGraph,
    #[error("Cargo returned no script resolution root")]
    MissingScriptResolutionRoot,
    #[error("script API does not belong to an engine source tree")]
    ScriptApiMissingEngineRoot,
    #[error("script API {} is not part of a complete Acacia engine source tree", path.display())]
    ScriptApiIncompleteEngineTree { path: PathBuf },
    #[error(
        "project script dependencies resolve to multiple Acacia engine sources; \
         align their Cargo dependencies before building"
    )]
    MultipleEngineSources,
    #[error(
        "project script dependency '{package}' comes from {}, but its engine requires {}; \
         align the project's Cargo dependencies before building",
        actual.display(),
        expected.display()
    )]
    ScriptDependencyEngineMismatch {
        package: String,
        actual: PathBuf,
        expected: PathBuf,
    },
    #[error("identify {program} for shared native builds: {stderr}")]
    ToolchainVersionNonZeroExit {
        program: &'static str,
        status: std::process::ExitStatus,
        stderr: String,
    },
    #[error("Rust compiler did not report a host target")]
    MissingCompilerHostTarget,
}

impl From<EngineSourceError> for PlayImageBuildError {
    fn from(source: EngineSourceError) -> Self {
        Self::EngineSource(Box::new(source))
    }
}

impl From<NativePluginError> for PlayImageBuildError {
    fn from(source: NativePluginError) -> Self {
        Self::NativePlugin(Box::new(source))
    }
}

impl From<PlayImageError> for PlayImageBuildError {
    fn from(source: PlayImageError) -> Self {
        Self::PlayImage(Box::new(source))
    }
}

#[derive(Debug, thiserror::Error)]
pub enum PlayImageError {
    #[error("{0}")]
    Manifest(#[from] ManifestError),
    #[error("{0}")]
    NativePlugin(#[from] NativePluginError),
    #[error("{0}")]
    IO(#[from] io::Error),
    #[error("read project Play image {}: {source}", path.display())]
    ReadReceipt {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{0}")]
    Json(#[from] serde_json::Error),
    #[error("project Play {} image build features or packages changed; rebuild the Play image", role.as_str())]
    InputsChanged { role: RuntimeRole },
    #[error("{0}")]
    EngineSource(#[from] EngineSourceError),
    #[error(
        "project Play {} image was built against engine {built} at {}, which is now {current}; \
         rebuild the Play image",
        role.as_str(),
        root.display()
    )]
    EngineChanged {
        role: RuntimeRole,
        root: PathBuf,
        built: Box<EngineBuildIdentity>,
        current: Box<EngineBuildIdentity>,
    },
    #[error(
        "project Play {} image is missing or belongs to a different project; rebuild native scripts",
        role.as_str()
    )]
    MissingOrForeign { role: RuntimeRole },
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

#[derive(Serialize, Deserialize)]
struct PlayImageReceipt {
    #[serde(flatten)]
    image: ProjectPlayImage,
    input_fingerprint: Sha256Digest,
}

#[derive(Serialize)]
struct ImageInputs {
    target: String,
    mode: &'static str,
    tests: ProjectTestImage,
    release: bool,
    role: RuntimeRole,
    features: ImageFeatures,
}

impl ImageInputs {
    fn resolve(
        project: &ProjectManifest,
        target: String,
        options: ProjectImageBuildOptions<'_>,
        runtime: Vec<&'static str>,
    ) -> Result<Self, PlayImageError> {
        Ok(Self {
            target,
            mode: options.mode.name(),
            tests: options.tests,
            release: options.release,
            role: options.role,
            features: ImageFeatures::resolve(project, options.mode, options.tests, runtime, options.role)?,
        })
    }

    fn fingerprint(&self) -> Result<Sha256Digest, PlayImageError> {
        Ok(hash_bytes(&serde_json::to_vec(self)?))
    }
}

impl ProjectPlayImage {
    /// Read the client's published image for its script metadata.
    pub fn load(project_root: &Path) -> Result<Self, PlayImageError> {
        let manifest = ProjectManifest::load(project_root)?;
        let plugins = super::resolve_native_plugins(project_root, &manifest, None, &|| false)?;
        Self::read_receipt(project_root, &plugins, RuntimeRole::Client, None)
    }

    /// Keep this image from being pruned until the lease drops.
    pub fn lease(&self) -> Result<super::image_store::ImageLease, PlayImageError> {
        let directory = self.executable.parent().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("{} is in no image folder", self.executable.display()),
            )
        })?;
        Ok(super::image_store::ImageLease::acquire(directory)?)
    }

    /// Fingerprint of the current host's normal editor Play inputs for the
    /// client.
    pub fn fingerprint(manifest: &ProjectManifest) -> Result<Sha256Digest, PlayImageError> {
        editor_fingerprint(manifest, RuntimeRole::Client)
    }

    /// [`ProjectPlayImage::fingerprint`] for the server.
    pub fn server_fingerprint(manifest: &ProjectManifest) -> Result<Sha256Digest, PlayImageError> {
        editor_fingerprint(manifest, RuntimeRole::Server)
    }

    /// Load the matching client image for Play, or select the prebuilt child
    /// with `None`.
    pub fn load_for_play(
        project_root: &Path,
        manifest: &ProjectManifest,
        plugins: &[ResolvedNativePlugin],
    ) -> Result<Option<Self>, PlayImageError> {
        let runtime = manifest.build.features.play_cargo_features();
        if matches_prebuilt_child(&runtime) && !plugins.iter().any(|plugin| plugin.links_script_api) {
            return Ok(None);
        }
        Self::load_matching(project_root, manifest, plugins, RuntimeRole::Client).map(Some)
    }

    /// Load the matching server image for Play. The prebuilt child is linked as
    /// a client, so every project's server runs an image of its own, also one
    /// without a Rust script. The plugins are resolved for the server, whose
    /// features can link other scripts than the client's.
    pub fn load_server_for_play(project_root: &Path, manifest: &ProjectManifest) -> Result<Self, PlayImageError> {
        let plugins = super::resolve_host_native_plugins(project_root, manifest, RuntimeRole::Server, None, &|| false)?;
        Self::load_matching(project_root, manifest, &plugins, RuntimeRole::Server)
    }

    fn load_matching(
        project_root: &Path,
        manifest: &ProjectManifest,
        plugins: &[ResolvedNativePlugin],
        role: RuntimeRole,
    ) -> Result<Self, PlayImageError> {
        let fingerprint = editor_fingerprint(manifest, role)?;
        Self::read_receipt(project_root, plugins, role, Some(&fingerprint))
    }

    fn read_receipt(
        project_root: &Path,
        plugins: &[ResolvedNativePlugin],
        role: RuntimeRole,
        fingerprint: Option<&Sha256Digest>,
    ) -> Result<Self, PlayImageError> {
        let project_root = project_root.canonicalize()?;
        let root = role_image_root(&project_root, role);
        let path = root.join("current.json");
        let bytes = std::fs::read(&path).map_err(|source| PlayImageError::ReadReceipt { path, source })?;
        let PlayImageReceipt {
            mut image,
            input_fingerprint,
        } = serde_json::from_slice(&bytes)?;
        if fingerprint.is_some_and(|expected| expected != &input_fingerprint) {
            return Err(PlayImageError::InputsChanged { role });
        }
        image.engine_source.require_current().map_err(|error| match error {
            // The engine changed after this image was built, not while it
            // compiled: a new build of the image resolves it.
            EngineSourceError::Capture(capture::CaptureError::IdentityChanged { expected, actual }) => {
                PlayImageError::EngineChanged {
                    role,
                    root: image.engine_source.root.clone(),
                    built: Box::new(expected),
                    current: Box::new(actual),
                }
            }
            error => PlayImageError::EngineSource(error),
        })?;
        let expected = plugins
            .iter()
            .filter(|plugin| plugin.links_script_api)
            .map(|plugin| plugin.declared.crate_dir.clone())
            .collect::<Vec<_>>();
        let owned = root.join("images").canonicalize()?;
        image.executable = image.executable.canonicalize()?;
        image.manifest = image.manifest.canonicalize()?;
        image.editor_declarations = image.editor_declarations.canonicalize()?;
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
            return Err(PlayImageError::MissingOrForeign { role });
        }
        Ok(image)
    }
}

pub(super) fn matches_prebuilt_child(runtime: &[&str]) -> bool {
    runtime == BuildFeaturesSection::default().play_cargo_features()
}

fn editor_fingerprint(project: &ProjectManifest, role: RuntimeRole) -> Result<Sha256Digest, PlayImageError> {
    ImageInputs::resolve(
        project,
        super::TARGET_TRIPLE.to_owned(),
        ProjectImageBuildOptions {
            target: None,
            release: false,
            role,
            mode: ScriptImageMode::Play,
            tests: ProjectTestImage::None,
        },
        project.build.features.play_cargo_features(),
    )?
    .fingerprint()
}

#[derive(Clone, Copy, Debug)]
pub struct ProjectImageBuildOptions<'a> {
    pub target: Option<&'a str>,
    pub release: bool,
    pub role: RuntimeRole,
    pub mode: ScriptImageMode,
    pub tests: ProjectTestImage,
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
    role: RuntimeRole,
    inputs: ImageInputs,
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
            role,
            mode,
            tests,
        } = options;
        let project_root = project_root.canonicalize()?;
        let (root, lock) = lock_build(&project_root, role, mode, tests, deadline, should_cancel)?;
        let source = root.join("source/src");
        let project_manifest = crate::manifest::ProjectManifest::load(&project_root)?;
        let engine_source = EngineSource::resolve(&project_root, &root, plugins, options, deadline, should_cancel)?;
        let engine_root = engine_source.root.clone();
        let engine_identity = engine_source.identity.clone();
        let build_dir = super::shared_build::directory(&engine_source, &project_root, target, deadline, should_cancel)?;
        let build_target = match target {
            Some(target) => target.to_owned(),
            None => super::rustc_host_target(deadline, should_cancel)?,
        };
        let inputs = ImageInputs::resolve(
            &project_manifest,
            build_target,
            options,
            project_manifest.build.features.play_cargo_features(),
        )?;
        let (manifest, main) = render_selected(
            &project_root,
            &engine_root,
            plugins,
            role,
            mode,
            tests,
            &inputs.features,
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
            role,
            inputs,
            script_crates: plugins.iter().map(|plugin| plugin.declared.crate_dir.clone()).collect(),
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
            .env_remove("CARGO_BUILD_TARGET");
        apply_runtime_role(&mut command, self.role);
        if let Some(target) = &self.target {
            command.arg("--target").arg(target);
        }
        if self.release {
            command.arg("--release");
        }
        if self.inputs.features.runtime.contains(&"audio-asio")
            && self.mode == ScriptImageMode::Play
            && self.inputs.target.contains("-windows-")
        {
            crate::toolchain::configure_asio(&mut command, &self.inputs.target)?;
        }
        acacia_engine_identity::toolchain::configure(&mut command, &self.engine_root)?;
        Ok(command)
    }

    /// Publish only after both compilation and metadata emission succeed, then
    /// remove the older images nobody holds.
    pub fn publish(
        &self,
        deadline: Option<Instant>,
        should_cancel: &(dyn Fn() -> bool + Send + Sync),
    ) -> Result<ProjectPlayImage, PlayImageBuildError> {
        let image = self.publish_image(deadline, should_cancel)?;
        let current = std::fs::read(self.root.join("current.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<PlayImageReceipt>(&bytes).ok())
            .and_then(|receipt| receipt.image.executable.parent().map(Path::to_path_buf));
        if let Some(directory) = image.executable.parent() {
            super::image_store::publish(directory, current.as_deref());
        }
        Ok(image)
    }

    fn publish_image(
        &self,
        deadline: Option<Instant>,
        should_cancel: &(dyn Fn() -> bool + Send + Sync),
    ) -> Result<ProjectPlayImage, PlayImageBuildError> {
        let publishing = format!("publish project Play {} image", self.role.as_str());
        acacia_process_supervisor::check_cancellation(&publishing, deadline, should_cancel)?;
        capture::require_unchanged(&self.engine_root, &self.engine_identity)?;
        let digest = hash_file(&self.binary)?;
        let directory = self.root.join("images").join(digest.to_string());
        std::fs::create_dir_all(&directory)?;
        let executable = directory.join(format!("{}{}", self.mode.name(), std::env::consts::EXE_SUFFIX));
        publish_executable(&self.binary, &executable, &digest)?;
        let manifest = directory.join("scripts.json");
        let pending_manifest = directory.join("scripts.pending");
        self.emit_metadata(
            &executable,
            "--emit-script-manifests",
            &pending_manifest,
            deadline,
            should_cancel,
        )?;
        let bytes = std::fs::read(&pending_manifest).map_err(PlayImageBuildError::ReadMetadata)?;
        serde_json::from_slice::<acacia_script_manifest::ScriptManifestJson>(&bytes)
            .map_err(PlayImageBuildError::InvalidMetadataJson)?;
        let editor_declarations = directory.join("editor-declarations.json");
        let pending_declarations = directory.join("editor-declarations.pending");
        self.emit_metadata(
            &executable,
            "--emit-editor-declarations",
            &pending_declarations,
            deadline,
            should_cancel,
        )?;
        let json =
            std::fs::read_to_string(&pending_declarations).map_err(PlayImageBuildError::ReadEditorDeclarations)?;
        acacia_script_manifest::editor::parse_declarations(&json)?;
        for (pending, published) in [
            (&pending_manifest, &manifest),
            (&pending_declarations, &editor_declarations),
        ] {
            if published.exists() && std::fs::read(pending)? != std::fs::read(published)? {
                return Err(PlayImageBuildError::MetadataChangedWithoutNewExecutable);
            }
        }
        acacia_process_supervisor::check_cancellation(&publishing, deadline, should_cancel)?;
        std::fs::rename(pending_manifest, &manifest)?;
        std::fs::rename(pending_declarations, &editor_declarations)?;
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
        if self.mode == ScriptImageMode::Inspection {
            return Ok(image);
        }
        let input_fingerprint = self.inputs.fingerprint()?;
        let receipt = PlayImageReceipt {
            image,
            input_fingerprint,
        };
        let bytes = serde_json::to_vec(&receipt)?;
        let pending = self.root.join("current.pending");
        std::fs::write(&pending, bytes)?;
        capture::require_unchanged(&self.engine_root, &self.engine_identity)?;
        let project = ProjectManifest::load(&self.project_root)?;
        let current_inputs = ImageInputs::resolve(
            &project,
            self.inputs.target.clone(),
            ProjectImageBuildOptions {
                target: self.target.as_deref(),
                release: self.release,
                role: self.role,
                mode: self.mode,
                tests: self.inputs.tests,
            },
            project.build.features.play_cargo_features(),
        )?;
        if current_inputs.fingerprint()? != receipt.input_fingerprint {
            return Err(PlayImageBuildError::InputsChangedDuringBuild);
        }
        acacia_process_supervisor::check_cancellation(&publishing, deadline, should_cancel)?;
        std::fs::rename(pending, self.root.join("current.json"))?;
        Ok(receipt.image)
    }

    fn emit_metadata(
        &self,
        executable: &Path,
        option: &str,
        destination: &Path,
        deadline: Option<Instant>,
        should_cancel: &(dyn Fn() -> bool + Send + Sync),
    ) -> Result<(), PlayImageBuildError> {
        match std::fs::remove_file(destination) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        let mut command = Command::new(executable);
        command.arg(option).arg(destination);
        let limit = Instant::now() + Duration::from_secs(60);
        let output = acacia_process_supervisor::run_captured(
            &mut command,
            &format!("project Play {} metadata", self.role.as_str()),
            Some(deadline.map_or(limit, |end| end.min(limit))),
            should_cancel,
        )?;
        if !output.status.success() {
            return Err(PlayImageBuildError::MetadataNonZeroExit {
                status: output.status,
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            });
        }
        Ok(())
    }
}

fn lock_build(
    project_root: &Path,
    role: RuntimeRole,
    mode: ScriptImageMode,
    tests: ProjectTestImage,
    deadline: Option<Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<(PathBuf, acacia_file_lock::FileLock), PlayImageBuildError> {
    let mut root = match mode {
        ScriptImageMode::Play => role_image_root(project_root, role),
        ScriptImageMode::Inspection => acacia_paths::project_cache_dir(project_root).join("script-inspection"),
    };
    if let Some(subdir) = tests.cache_subdir() {
        root.push(subdir);
    }
    std::fs::create_dir_all(root.join("source/src"))?;
    let lock = super::open_build_lock(build_label(role), &root.join("build.lock"))?;
    let waiting = format!("lock project Play {} build", role.as_str());
    let lock = acacia_process_supervisor::lock_file(lock, &waiting, deadline, should_cancel)?;
    Ok((root, lock))
}

/// What the errors of one role's image build call it.
pub(super) const fn build_label(role: RuntimeRole) -> &'static str {
    match role {
        RuntimeRole::Client => "project-play-client",
        RuntimeRole::Server => "project-play-server",
    }
}

/// The folder of the client's Play image, its receipt and its build lock.
pub fn image_root(project_root: &Path) -> PathBuf {
    acacia_paths::project_cache_dir(project_root).join("play")
}

/// [`image_root`] of one role. The server's folder sits inside the client's,
/// with a receipt, images and a build lock of its own.
fn role_image_root(project_root: &Path, role: RuntimeRole) -> PathBuf {
    let root = image_root(project_root);
    match role {
        RuntimeRole::Client => root,
        RuntimeRole::Server => root.join("server"),
    }
}

fn publish_executable(source: &Path, destination: &Path, digest: &Sha256Digest) -> Result<(), PlayImageBuildError> {
    if !destination.is_file() {
        let pending = destination.with_extension("pending");
        std::fs::copy(source, &pending)?;
        std::fs::rename(&pending, destination)?;
    }
    if &hash_file(destination)? != digest {
        return Err(PlayImageBuildError::PublishedExecutableDigestMismatch {
            path: destination.to_path_buf(),
        });
    }
    Ok(())
}

pub(super) fn refresh_cargo_lock(engine_lock: &Path, source: &Path) -> Result<(), io::Error> {
    let bytes = std::fs::read(engine_lock)?;
    let digest = hash_bytes(&bytes);
    let receipt = source.join("engine-lock.sha256");
    let cargo_lock = source.join("Cargo.lock");
    // Cargo adds project dependencies and prunes unused engine packages. Keep
    // those resolutions until the engine lockfile used to seed them changes.
    if cargo_lock.is_file() && std::fs::read_to_string(&receipt).ok().as_deref() == Some(digest.as_str()) {
        return Ok(());
    }
    let pending = source.join("Cargo.lock.pending");
    std::fs::write(&pending, bytes)?;
    std::fs::rename(pending, cargo_lock)?;
    std::fs::write(receipt, digest.as_str())?;
    Ok(())
}

fn write_if_changed(path: &Path, bytes: &[u8]) -> Result<(), io::Error> {
    if std::fs::read(path).ok().as_deref() != Some(bytes) {
        std::fs::write(path, bytes)?;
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
