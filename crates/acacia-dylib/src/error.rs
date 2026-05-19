use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum DylibError {
    #[error("ABI version mismatch: expected {expected}, got {got}")]
    AbiMismatch { expected: u64, got: u64 },

    #[error("symbol not found in library `{library}`: `{symbol}`")]
    SymbolNotFound { library: String, symbol: String },

    #[error("library `{library}` declares zero exports")]
    EmptyManifest { library: String },

    #[error("_acacia_manifest() panicked in library `{library}`")]
    ManifestPanic { library: String },

    #[error("failed to load library at {path}: {source}")]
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

    #[error("reload for library `{expected}` returned manifest name `{got}`")]
    ReloadNameMismatch { expected: String, got: String },
}
