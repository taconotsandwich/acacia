pub mod prepared;
pub mod snapshot;

use super::*;
use std::{
    ffi::OsString,
    io::{BufRead, BufReader},
    process::Stdio,
};

use crate::{manifest::ProjectManifest, native_plugins::resolve_native_plugins};

#[derive(Debug, thiserror::Error)]
pub enum PlayImageBenchmarkError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("create retained source {}: {source}", path.display())]
    CreateRetainedSource {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Capture(#[from] capture::CaptureError),
    #[error(transparent)]
    Toolchain(#[from] acacia_engine_identity::toolchain::ToolchainError),
    #[error(transparent)]
    Utf8(#[from] std::str::Utf8Error),
    #[error("{0}")]
    EngineSource(String),
    #[error("invalid Play image benchmark manifest")]
    InvalidManifest,
    #[error("missing prepared project file")]
    MissingPreparedFile { path: PathBuf },
    #[error("prepared project changed: {}", path.display())]
    PreparedProjectChanged { path: PathBuf },
    #[error("the prepared Play image source changed; rebuild its benchmark fixture")]
    PreparedSourceChanged,
    #[error("retained benchmark source must live outside the checkout")]
    DestinationInsideCheckout,
    #[error("retained benchmark host build failed: {status}\n{stderr}")]
    HostBuildFailed { status: String, stderr: String },
    #[error("building the retained host changed its engine source")]
    BuildChangedSource,
    #[error("source changed while retaining {}", path.display())]
    SourceChangedWhileRetaining { path: PathBuf },
    #[error("engine source changed while preparing its retained benchmark")]
    SourceChangedDuringPrepare,
    #[error("retained benchmark host or engine source changed")]
    RetainedHostChanged,
    #[error("{stderr}")]
    GitLsFilesFailed { stderr: String },
    #[error("engine source symlink escapes checkout: {}", path.display())]
    SymlinkEscapesCheckout { path: PathBuf },
    #[error("engine source contains a symlink cycle")]
    SymlinkCycle,
    #[error("unsupported engine source entry: {}", path.display())]
    UnsupportedSourceEntry { path: PathBuf },
    #[error("engine source inventory escaped the checkout")]
    InventoryEscapedCheckout,
}

pub fn use_source(root: &Path) -> Result<(), PlayImageBenchmarkError> {
    EngineSource::set_benchmark_root(root).map_err(PlayImageBenchmarkError::EngineSource)
}

pub fn source() -> Result<EngineSource, PlayImageBenchmarkError> {
    let root = EngineSource::editor_root().map_err(PlayImageBenchmarkError::EngineSource)?;
    let source = EngineSource {
        identity: capture::from_source(&root)?,
        root,
    };
    source
        .require_current()
        .map_err(PlayImageBenchmarkError::EngineSource)?;
    Ok(source)
}

pub fn assert_reuse(first: &Build, second: &Build) {
    assert!(
        first.engine > 0,
        "the first project must use a cold engine build directory"
    );
    assert_eq!(
        (second.engine, second.third_party),
        (0, 0),
        "the second project must reuse every engine and third-party unit"
    );
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Build {
    pub engine: usize,
    pub third_party: usize,
    pub project: usize,
    pub scripts: usize,
    pub nanoseconds: Option<u128>,
}

pub fn isolate(command: &mut Command, home: &Path) {
    let user_home = std::env::var_os("HOME").map(PathBuf::from);
    let tool_home = |variable: &str, default: &str| -> Option<OsString> {
        std::env::var_os(variable).or_else(|| Some(user_home.as_ref()?.join(default).into()))
    };
    command
        .env("HOME", home)
        .env("ACACIA_HOME", home.join("acacia"))
        .env("CARGO_NET_OFFLINE", "true")
        .env("CARGO_INCREMENTAL", "0");
    for variable in ["XDG_CACHE_HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_STATE_HOME"] {
        command.env_remove(variable);
    }
    for (variable, default) in [("CARGO_HOME", ".cargo"), ("RUSTUP_HOME", ".rustup")] {
        if let Some(path) = tool_home(variable, default) {
            command.env(variable, path);
        }
    }
}

/// A project with one Rust script crate on the engine's script API; `step`
/// keeps each project's script its own.
pub fn project(home: &Path, name: &str, step: u32) -> PathBuf {
    let root = home.join(name);
    let scripts = root.join("scripts");
    std::fs::create_dir_all(scripts.join("src")).unwrap();
    crate::cargo_workspace::write_default(&root, &["scripts"]).unwrap();
    let api = EngineSource::editor_root().unwrap().join("crates/acacia-script-rs");
    std::fs::write(
        scripts.join("Cargo.toml"),
        format!(
            "[package]\nname = \"scripts-{name}\"\nversion = \"0.0.0\"\nedition = \"2021\"\n\
             [dependencies]\nacacia-script-rs = {{ path = {:?} }}\n",
            api.to_str().unwrap()
        ),
    )
    .unwrap();
    std::fs::write(
        scripts.join("src/lib.rs"),
        format!(
            "use acacia_script_rs::{{script, ScriptCtx, Update}};\n\
             #[script]\n#[derive(Clone, Default)]\npub struct Counter {{\n    \
             #[field]\n    pub ticks: u32,\n}}\n\
             impl Update for Counter {{\n    \
             fn update(&mut self, _cx: &mut ScriptCtx) {{\n        \
             self.ticks += {step};\n    }}\n}}\n"
        ),
    )
    .unwrap();
    std::fs::write(
        root.join("acacia.toml"),
        format!(
            "[project]\nname = \"{name}\"\n[engine]\nversion = \"0.1.0\"\n\
             [engine.packages]\nenabled = [\"acacia-script-rs\"]\n\
             [native_plugins]\nscripts = {{ path = \"scripts\", importers = false }}\n"
        ),
    )
    .unwrap();
    root
}

/// Build and publish `project`'s editor Play image as the editor does, and
/// count the units Cargo compiled rather than found fresh. The project and its
/// generated image crate may sit below the engine checkout, as the generated
/// projects do, so they are told apart from it first.
pub fn build(project: &Path, timed: bool) -> Build {
    let project = project.canonicalize().unwrap();
    let manifest = ProjectManifest::load(&project).unwrap();
    let scripts = resolve_native_plugins(&project, &manifest, None, &|| false)
        .unwrap()
        .into_iter()
        .filter(|plugin| plugin.links_script_api)
        .collect::<Vec<_>>();
    let image = ProjectImageBuild::generate(
        &project,
        &scripts,
        ProjectImageBuildOptions {
            target: None,
            release: false,
            server: false,
            mode: ScriptImageMode::Play,
            tests: ProjectTestImage::None,
        },
        None,
        &|| false,
    )
    .unwrap();
    let engine = image.engine_root.canonicalize().unwrap();
    let image_root = image.root.canonicalize().unwrap();
    let owned = |path: &Path| path.starts_with(&project) || path.starts_with(&image_root);
    let mut command = image.command().unwrap();
    command
        .arg("--message-format=json-render-diagnostics")
        .stdout(Stdio::piped());
    let started = timed.then(Instant::now);
    let mut child = command.spawn().unwrap();
    let mut result = Build::default();
    for line in BufReader::new(child.stdout.take().unwrap()).lines() {
        let message: serde_json::Value = serde_json::from_str(&line.unwrap()).unwrap();
        if message["reason"] != "compiler-artifact" || message["fresh"] != false {
            continue;
        }
        let package = message["package_id"].as_str().unwrap();
        match package
            .strip_prefix("path+file://")
            .and_then(|rest| rest.split('#').next())
        {
            Some(path) if !owned(Path::new(path)) && Path::new(path).starts_with(&engine) => result.engine += 1,
            Some(_) => result.project += 1,
            None => result.third_party += 1,
        }
    }
    assert!(child.wait().unwrap().success());
    result.nanoseconds = started.map(|start| start.elapsed().as_nanos());
    image.publish(None, &|| false).unwrap();
    let loaded = ProjectPlayImage::load(&project).unwrap();
    let manifest: acacia_script_manifest::ScriptManifestJson =
        serde_json::from_slice(&std::fs::read(&loaded.manifest).unwrap()).unwrap();
    result.scripts = manifest.scripts.len();
    assert!(result.scripts > 0, "the project's scripts must load");
    result
}
