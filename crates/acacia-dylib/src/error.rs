use std::path::PathBuf;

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
    #[error("native plugin import name '{name}' is reserved by the engine; choose a different project key")]
    ReservedImportName { name: String },
    #[error(transparent)]
    Plugin(#[from] crate::description::PluginFault),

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

    #[error("failed to load library at {path}: {}", format_error_chain(source))]
    LoadFailed { path: PathBuf, source: libloading::Error },

    #[error("I/O error for dynamic library at {path}: {source}")]
    IO { path: PathBuf, source: std::io::Error },

    #[error("library `{name}` is not loaded")]
    NotLoaded { name: String },

    #[error("library `{name}` is already loaded")]
    DuplicateName { name: String },

    #[cfg(feature = "hot-reload")]
    #[error("reload for library `{expected}` returned plugin name `{got}`")]
    ReloadNameMismatch { expected: String, got: String },
}

#[cfg(test)]
#[path = "tests/error/mod.rs"]
mod tests;
