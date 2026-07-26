use std::path::PathBuf;

#[cfg(feature = "native-importer")]
use acacia_asset::Sha256Digest;

/// Render an error together with its full [`std::error::Error::source`] chain.
///
/// `libloading` 0.9 moved the underlying `dlerror` / OS-level detail out of an
/// error's top-level `Display` — which now prints only e.g. `"dlopen failed"` —
/// and into its `source()`. Formatting a bare `libloading::Error` therefore
/// silently drops the detail that makes a load failure diagnosable. Walking the
/// source chain and appending each link restores it.
pub fn format_error_chain(err: &dyn std::error::Error) -> String {
    use std::fmt::Write as _;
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
    #[error("ABI version mismatch: expected {expected}, got {got}")]
    AbiMismatch { expected: u64, got: u64 },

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

    #[error("library `{library}` declares zero exports")]
    EmptyManifest { library: String },

    #[error("_acacia_manifest() panicked in library `{library}`")]
    ManifestPanic { library: String },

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
    #[error("reload for library `{expected}` returned manifest name `{got}`")]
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
mod tests {
    use super::*;
    use crate::dynamic::DynamicLibrary;

    /// libloading 0.9's `Error::Display` prints only e.g. `"dlopen failed"`,
    /// keeping the OS-level `dlerror` text in `source()`. This pins that our
    /// `LoadFailed` diagnostic still surfaces that OS detail via the
    /// `source()`-walk in `format_error_chain`.
    #[test]
    fn load_failed_display_surfaces_os_level_detail() {
        let missing = PathBuf::from("/nonexistent/acacia-does-not-exist.dylib");

        // A real dlopen failure. The OS-level detail lives in the source.
        // (`DynamicLibrary` is not `Debug`, so unwrap via `.err()`.)
        let dl_error = unsafe { DynamicLibrary::load(&missing) }
            .err()
            .expect("loading a nonexistent library must fail");
        let os_detail = std::error::Error::source(&dl_error)
            .map(|s| s.to_string())
            .expect("a reported dlopen failure must carry the OS detail in its source");
        assert!(
            !os_detail.is_empty(),
            "expected a non-empty OS-level dlerror detail"
        );

        let rendered = DylibError::LoadFailed {
            path: missing,
            source: dl_error,
        }
        .to_string();

        assert!(
            rendered.contains(&os_detail),
            "diagnostic must surface the OS-level dlerror detail that \
             libloading 0.9's Display drops; got: {rendered}"
        );
    }
}
