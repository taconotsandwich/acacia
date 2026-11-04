use std::path::PathBuf;

#[cfg(feature = "native-importer")]
use acacia_asset::Sha256Digest;

/// Render an error together with its full [`core::error::Error::source`] chain.
///
/// `libloading` 0.9 moved the underlying `dlerror` / OS-level detail out of an
/// error's top-level `Display` — which now prints only e.g. `"dlopen failed"` —
/// and into its `source()`. Formatting a bare `libloading::Error` therefore
/// silently drops the detail that makes a load failure diagnosable. Walking the
/// source chain and appending each link restores it.
pub fn format_error_chain(err: &dyn core::error::Error) -> String {
    use core::fmt::Write as _;
    let mut rendered = err.to_string();
    let mut source = err.source();
    while let Some(cause) = source {
        let _ = write!(rendered, ": {cause}");
        source = cause.source();
    }
    rendered
}

#[derive(Debug, thiserror::Error)]
pub enum DylibError {
    #[error(
        "native plugin import name '{name}' is reserved by the engine; choose a different project key"
    )]
    ReservedImportName { name: String },
    #[cfg(feature = "native-importer")]
    #[error(transparent)]
    ImporterDependencies(#[from] crate::importer_dependencies::ImporterDependencyError),
    #[error("ABI version mismatch: expected {expected}, got {got}")]
    AbiMismatch { expected: u32, got: u32 },

    #[error("library at {path} has no plugin entry symbol `{symbol}`")]
    EntryNotFound { path: PathBuf, symbol: String },

    #[error("symbol not found in library `{library}`: `{symbol}`")]
    SymbolNotFound { library: String, symbol: String },

    #[error(
        "failed to resolve symbol `{symbol}` in library `{library}`: {}",
        format_error_chain(source)
    )]
    SymbolLookupFailed {
        library: String,
        symbol: String,
        source: libloading::Error,
    },

    #[error("plugin `{library}` declares no exports, load or unload")]
    EmptyPlugin { library: String },

    #[error("plugin in library `{library}` is invalid: {reason}")]
    InvalidPlugin { library: String, reason: String },

    #[error("plugin `{library}` failed to load (status {status}): {message}")]
    PluginLoadFailed {
        library: String,
        status: i32,
        message: String,
    },

    #[error("failed to load library at {path}: {}", format_error_chain(source))]
    LoadFailed {
        path: PathBuf,
        source: libloading::Error,
    },

    #[error("I/O error for dynamic library at {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },

    #[error("library `{name}` is not loaded")]
    NotLoaded { name: String },

    #[error("library `{name}` is already loaded")]
    DuplicateName { name: String },

    #[cfg(feature = "native-importer")]
    #[error("dynamic library at {path} has SHA-256 digest {actual}, expected {expected}")]
    LibraryDigestMismatch {
        path: PathBuf,
        expected: Sha256Digest,
        actual: Sha256Digest,
    },

    #[cfg(feature = "native-importer")]
    #[error(
        "native importer library `{library}` at {path} was not loaded with a host-attested digest"
    )]
    UnverifiedNativeImporterLibrary { library: String, path: PathBuf },

    #[cfg(feature = "hot-reload")]
    #[error("reload for library `{expected}` returned plugin name `{got}`")]
    ReloadNameMismatch { expected: String, got: String },

    #[cfg(feature = "native-importer")]
    #[error("native importer ABI mismatch in library `{library}`: expected {expected}, got {got}")]
    NativeImporterAbiMismatch {
        library: String,
        expected: u64,
        got: u64,
    },

    #[cfg(feature = "native-importer")]
    #[error("invalid native importer capability in library `{library}`: {reason}")]
    InvalidNativeImporterCapability { library: String, reason: String },

    #[cfg(feature = "native-importer")]
    #[error("_acacia_importers() panicked in library `{library}`")]
    NativeImporterManifestPanic { library: String },

    #[cfg(feature = "native-importer")]
    #[error("native importer `{importer}` in library `{library}` panicked during `{operation}`")]
    NativeImporterCallbackPanic {
        library: String,
        importer: String,
        operation: &'static str,
    },

    #[cfg(feature = "native-importer")]
    #[error(
        "native importer `{importer}` in library `{library}` panicked while releasing `{operation}` response"
    )]
    NativeImporterReleasePanic {
        library: String,
        importer: String,
        operation: &'static str,
    },

    #[cfg(feature = "native-importer")]
    #[error(
        "invalid `{operation}` request for native importer `{importer}` in library `{library}`: {reason}"
    )]
    InvalidNativeImporterRequest {
        library: String,
        importer: String,
        operation: &'static str,
        reason: String,
    },

    #[cfg(feature = "native-importer")]
    #[error(
        "invalid `{operation}` response from native importer `{importer}` in library `{library}`: {reason}"
    )]
    InvalidNativeImporterResponse {
        library: String,
        importer: String,
        operation: &'static str,
        reason: String,
    },

    #[cfg(feature = "native-importer")]
    #[error(
        "native importer `{importer}` in library `{library}` failed during `{operation}`: {message}"
    )]
    NativeImporterCallFailed {
        library: String,
        importer: String,
        operation: &'static str,
        message: String,
    },
}

#[cfg(test)]
#[path = "tests/error/mod.rs"]
mod tests;
