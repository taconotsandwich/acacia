use std::path::PathBuf;
use std::process::ExitStatus;

/// Why inspecting a compiled WebAssembly binary's export table failed.
#[derive(Debug, thiserror::Error)]
pub enum WasmInspectError {
    #[error("invalid WebAssembly magic")]
    InvalidMagic,
    #[error("unsupported WebAssembly version")]
    UnsupportedVersion,
    #[error("duplicate WebAssembly export section")]
    DuplicateExportSection,
    #[error("WebAssembly export name is not UTF-8")]
    NonUtf8ExportName(#[source] std::str::Utf8Error),
    #[error("duplicate WebAssembly function export `{name}`")]
    DuplicateFunctionExport { name: String },
    #[error("WebAssembly export section has trailing bytes")]
    ExportSectionTrailingBytes,
    #[error("truncated WebAssembly binary")]
    TruncatedBinary,
    #[error("WebAssembly varuint32 overflows")]
    VarU32Overflow,
    #[error("WebAssembly varuint32 is too long")]
    VarU32TooLong,
}

/// WebAssembly, browser-wasm managed publish, wasm-bindgen, and web bundle packaging failures.
#[derive(Debug, thiserror::Error)]
pub enum WebBuildError {
    #[error(
        "browser-wasm publish did not produce exactly one relinked dotnet.native.wasm for {configuration}; \
         found {}{}",
        candidates.len(),
        format_candidates(candidates)
    )]
    BrowserWasmRelinkCountMismatch {
        configuration: String,
        candidates: Vec<PathBuf>,
    },

    #[error("relinked browser native asset has no parent")]
    RelinkedNativeAssetMissingParent,

    #[error("browser-wasm publish did not produce required relinked native asset {}", path.display())]
    MissingRelinkedNativeAsset { path: PathBuf },

    #[error("browser-wasm Release publish did not produce required runtime asset {name}")]
    MissingBrowserRuntimeAsset { name: String },

    #[error("dotnet publish browser-wasm failed: stdout: {stdout}\nstderr: {stderr}")]
    BrowserWasmPublishNonZeroExit {
        status: ExitStatus,
        stdout: String,
        stderr: String,
    },

    #[error("compile web bridge object {} failed ({status}): {stderr}", path.display())]
    CompileWebBridgeNonZeroExit {
        path: PathBuf,
        status: ExitStatus,
        stderr: String,
    },

    #[error("inspect web bridge rustc version failed ({status}): {stderr}")]
    InspectWebBridgeRustcNonZeroExit { status: ExitStatus, stderr: String },

    #[error("serialize browser publish receipt: {0}")]
    SerializeBrowserPublishReceipt(#[source] toml::ser::Error),

    #[error("browser-wasm publish output in {} is missing one or more required .NET runtime assets", dir.display())]
    BrowserWasmMissingDotnetAssets { dir: PathBuf },

    #[error("wasm-bindgen glue does not expose the expected audio thread lifecycle")]
    AudioThreadGlueMismatch,

    #[error("{} failed:\n{stderr}", binary.display())]
    WasmBindgenNonZeroExit {
        binary: PathBuf,
        status: ExitStatus,
        stderr: String,
    },

    #[error("failed to read web artifact {}: {source}", path.display())]
    ReadWebArtifact {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("failed to inspect web artifact {}: {source}", path.display())]
    InspectWebArtifact {
        path: PathBuf,
        #[source]
        source: WasmInspectError,
    },

    #[error(
        "web artifact {} does not export `{export}`; \
         include `acacia-window` in the project dependencies so the browser runtime entry point is linked",
        path.display()
    )]
    MissingWebEntryExport { path: PathBuf, export: &'static str },

    #[error("cargo install wasm-bindgen-cli {version} failed ({status}): {stderr}")]
    InstallWasmBindgenNonZeroExit {
        version: String,
        status: ExitStatus,
        stderr: String,
    },

    #[error("installed wasm-bindgen-cli at {} does not report version {expected}", binary.display())]
    WasmBindgenVersionMismatch { binary: PathBuf, expected: String },

    #[error("failed to read workspace Cargo.lock at {}: {source}", path.display())]
    ReadWorkspaceCargoLock {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("failed to parse workspace Cargo.lock: {0}")]
    ParseWorkspaceCargoLock(#[source] toml::de::Error),

    #[error("workspace Cargo.lock has no wasm-bindgen package")]
    MissingWasmBindgenInCargoLock,

    #[error("failed to walk Web bundle {}: {source}", dir.display())]
    WalkWebBundle {
        dir: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("failed to make Web bundle path {} relative to {}: {source}", path.display(), dir.display())]
    WebBundleRelativePath {
        path: PathBuf,
        dir: PathBuf,
        #[source]
        source: std::path::StripPrefixError,
    },

    #[error("failed to encode Web bundle relative path {}", path.display())]
    EncodeWebBundleRelativePath { path: PathBuf },

    #[error("failed to encode non-UTF-8 Web bundle path {}", path.display())]
    NonUtf8WebBundlePath { path: PathBuf },

    #[error("failed to read Web bundle file metadata {}: {source}", path.display())]
    ReadWebBundleMetadata {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("failed to hash Web bundle file {}: {source}", path.display())]
    HashWebBundleFile {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("failed to encode Web asset manifest: {0}")]
    EncodeWebAssetManifest(#[source] serde_json::Error),

    #[error("failed to write Web asset manifest {}: {source}", path.display())]
    WriteWebAssetManifest {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("failed to encode {field}: {source}")]
    EncodeWebIndexJson {
        field: &'static str,
        #[source]
        source: serde_json::Error,
    },

    #[error("failed to parse player settings {}: {source}", path.display())]
    ParsePlayerSettings {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },

    #[error("failed to load player settings {}: {source}", path.display())]
    LoadPlayerSettings {
        path: PathBuf,
        #[source]
        source: acacia_app::settings::SettingsError,
    },
}

fn format_candidates(candidates: &[PathBuf]) -> String {
    if candidates.is_empty() {
        String::new()
    } else {
        let joined = candidates
            .iter()
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>()
            .join("\n  ");
        format!(":\n  {joined}")
    }
}
