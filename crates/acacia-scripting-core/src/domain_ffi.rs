//! The registration contract a domain FFI crate implements.
//!
//! A domain crate owns the `#[unsafe(no_mangle)] extern "C"` exports of one engine
//! package. The managed side imports those symbols from `acacia_ffi`, which
//! resolves against the host *program image*, so every export must survive
//! dead-code elimination in the final binary. `acacia-runtime` is the single
//! place that guarantees that, through the `retain!` list in its
//! `ffi_exports` module.
//!
//! Retention today has two halves. The bulk is generated from the API
//! descriptors into `bindings/output/ffi_retain.rs` and is keyed on the C
//! symbol name, so it never moves when an export changes crates. The
//! remainder is a hand-written `retain!(path)` line per symbol, which is what
//! grows unmanageably once exports live in many domain crates.
//!
//! This module replaces that per-symbol line with a per-domain one. A domain
//! crate declares its table once with [`domain_ffi_exports!`]; the macro emits
//! a `DOMAIN_FFI_EXPORTS` table and a `retain_domain_ffi_exports()` entry point
//! under fixed names, so `acacia-runtime` retains any domain uniformly with
//! either
//!
//! ```text
//! retain!(acacia_tween::ffi::retain_domain_ffi_exports);
//! ```
//!
//! which keeps the entry point -- and with it every address its body
//! references -- or, when the runtime prefers to drive its own sink,
//!
//! ```text
//! for address in acacia_tween::ffi::DOMAIN_FFI_EXPORTS.addresses() {
//!     retain_ffi_symbol(address);
//! }
//! ```
//!
//! Neither form weakens the guarantee, because the table is complete by
//! construction: [`unregistered_domain_ffi_exports`] reads the domain crate's
//! own sources and reports every `#[unsafe(no_mangle)]` item the table omits, so a
//! domain crate can fail its own test the moment an export is added without
//! being registered.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// One `#[unsafe(no_mangle)] extern "C"` export owned by a domain crate.
///
/// The address is held as a thunk rather than a raw pointer because a table of
/// exports lives in a `static`: a function pointer is a legal constant, while
/// the `as *const () as usize` cast that produces a retention address is not
/// const-evaluable.
pub struct DomainFfiSymbol {
    name: &'static str,
    address: fn() -> usize,
}

impl DomainFfiSymbol {
    pub const fn new(name: &'static str, address: fn() -> usize) -> Self {
        Self { name, address }
    }

    /// The exported C symbol name. `#[unsafe(no_mangle)]` makes it the Rust item name.
    pub const fn name(&self) -> &'static str {
        self.name
    }

    /// The export's address, in the form the runtime's retention sink takes.
    pub fn address(&self) -> usize {
        (self.address)()
    }
}

impl fmt::Debug for DomainFfiSymbol {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("DomainFfiSymbol")
            .field("name", &self.name)
            .field("address", &self.address())
            .finish()
    }
}

/// Every `#[unsafe(no_mangle)] extern "C"` export one domain crate owns.
#[derive(Debug)]
pub struct DomainFfiExports {
    domain: &'static str,
    symbols: &'static [DomainFfiSymbol],
}

impl DomainFfiExports {
    pub const fn new(domain: &'static str, symbols: &'static [DomainFfiSymbol]) -> Self {
        Self { domain, symbols }
    }

    /// The domain name, for diagnostics that name the offending crate.
    pub const fn domain(&self) -> &'static str {
        self.domain
    }

    pub const fn symbols(&self) -> &'static [DomainFfiSymbol] {
        self.symbols
    }

    pub const fn len(&self) -> usize {
        self.symbols.len()
    }

    pub const fn is_empty(&self) -> bool {
        self.symbols.is_empty()
    }

    pub fn names(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.symbols.iter().map(DomainFfiSymbol::name)
    }

    pub fn addresses(&self) -> impl Iterator<Item = usize> + '_ {
        self.symbols.iter().map(DomainFfiSymbol::address)
    }

    pub fn contains(&self, name: &str) -> bool {
        self.symbols.iter().any(|symbol| symbol.name == name)
    }

    /// Reference every export's address so the linker keeps the symbols in the
    /// program image. Equivalent to one `retain!` line per symbol.
    pub fn retain(&self) {
        for address in self.addresses() {
            std::hint::black_box(address);
        }
    }
}

/// Declare the calling crate's domain FFI symbol table.
///
/// Expands to two items at the invocation site, both under fixed names so
/// `acacia-runtime` retains every domain with one uniform line:
///
/// - `pub static DOMAIN_FFI_EXPORTS: DomainFfiExports`
/// - `pub fn retain_domain_ffi_exports()`
///
/// ```text
/// acacia_scripting_core::domain_ffi_exports! {
///     domain: "tween",
///     exports: [acacia_tween_init, acacia_tween_complete],
/// }
/// ```
///
/// Exports are named by identifier rather than by path: `#[unsafe(no_mangle)]` makes
/// the Rust item name the C symbol name, so the identifier is exactly the
/// symbol the managed side imports and the two can never drift. Bring the
/// items into scope with `use` at the invocation site.
///
/// An export may carry attributes, which the expansion applies to its table
/// entry. That is what a domain whose exports are not all compiled at once
/// needs -- terrain's `acacia_terrain_editor_*` entry points exist only under
/// the crate's `authoring` feature:
///
/// ```text
/// exports: [
///     acacia_terrain_raycast,
///     #[cfg(feature = "authoring")]
///     acacia_terrain_editor_paint,
/// ],
/// ```
///
/// The completeness scan is textual and therefore cfg-blind, so the crate's
/// own test must select the configuration in which every export exists.
///
/// One invocation per crate: a second one collides on the fixed item names.
#[macro_export]
macro_rules! domain_ffi_exports {
    (domain: $domain:literal, exports: [$($(#[$attribute:meta])* $symbol:ident),+ $(,)?] $(,)?) => {
        /// Every `#[unsafe(no_mangle)] extern "C"` export this crate owns.
        pub static DOMAIN_FFI_EXPORTS: $crate::domain_ffi::DomainFfiExports = {
            const SYMBOLS: &[$crate::domain_ffi::DomainFfiSymbol] = &[$(
                $(#[$attribute])*
                $crate::domain_ffi::DomainFfiSymbol::new(
                    stringify!($symbol),
                    || $symbol as *const () as usize,
                ),
            )+];
            $crate::domain_ffi::DomainFfiExports::new($domain, SYMBOLS)
        };

        /// Reference every export of this crate so the linker keeps it in the
        /// program image. Retained by `acacia-runtime`.
        pub fn retain_domain_ffi_exports() {
            DOMAIN_FFI_EXPORTS.retain();
        }
    };
}

/// Item keywords a `#[unsafe(no_mangle)]` attribute can precede.
const ITEM_KEYWORDS: [&str; 3] = ["fn", "static", "const"];

/// Names of the `#[unsafe(no_mangle)]` items one Rust source file declares.
///
/// The scan is line-oriented, which is all the engine's export style needs:
/// the attribute stands on its own line, and blank lines, comments and further
/// attributes may separate it from the item it applies to.
pub fn no_mangle_exports_in_source(source: &str) -> Vec<&str> {
    let mut names = Vec::new();
    let mut lines = source.lines().map(str::trim);
    while let Some(line) = lines.next() {
        let Some(remainder) = line.strip_prefix("#[unsafe(no_mangle)]") else {
            continue;
        };
        if let Some(name) = declared_item_name(remainder) {
            names.push(name);
            continue;
        }
        for line in lines.by_ref() {
            if line.is_empty() || line.starts_with("//") || line.starts_with("#[") {
                continue;
            }
            if let Some(name) = declared_item_name(line) {
                names.push(name);
            }
            break;
        }
    }
    names
}

fn declared_item_name(line: &str) -> Option<&str> {
    let mut tokens = line
        .split(|character: char| !character.is_alphanumeric() && character != '_')
        .filter(|token| !token.is_empty());
    while let Some(token) = tokens.next() {
        if ITEM_KEYWORDS.contains(&token) {
            return tokens.find(|token| *token != "mut");
        }
    }
    None
}

/// Names declared under `source_root` that `exports` does not register.
///
/// A domain crate asserts this is empty against its own `src` directory, which
/// is what makes the table a complete stand-in for a per-symbol `retain!` list.
pub fn unregistered_domain_ffi_exports(
    source_root: &Path,
    exports: &DomainFfiExports,
) -> Result<Vec<String>, DomainFfiScanError> {
    unregistered_domain_ffi_exports_excluding(source_root, &[], exports)
}

/// Names declared below `source_root`, excluding explicit test-only source trees,
/// that `exports` does not register.
pub fn unregistered_domain_ffi_exports_excluding(
    source_root: &Path,
    excluded_source_roots: &[&Path],
    exports: &DomainFfiExports,
) -> Result<Vec<String>, DomainFfiScanError> {
    let mut unregistered: Vec<String> = Vec::new();
    for path in rust_sources(source_root)? {
        if excluded_source_roots
            .iter()
            .any(|excluded| path.starts_with(excluded))
        {
            continue;
        }
        let source =
            fs::read_to_string(&path).map_err(|error| DomainFfiScanError::new(&path, error))?;
        for name in no_mangle_exports_in_source(&source) {
            if !exports.contains(name) && !unregistered.iter().any(|found| found == name) {
                unregistered.push(name.to_string());
            }
        }
    }
    unregistered.sort();
    Ok(unregistered)
}

fn rust_sources(root: &Path) -> Result<Vec<PathBuf>, DomainFfiScanError> {
    let mut sources = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        let entries =
            fs::read_dir(&directory).map_err(|error| DomainFfiScanError::new(&directory, error))?;
        for entry in entries {
            let entry = entry.map_err(|error| DomainFfiScanError::new(&directory, error))?;
            let path = entry.path();
            let file_type = entry
                .file_type()
                .map_err(|error| DomainFfiScanError::new(&path, error))?;
            if file_type.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                sources.push(path);
            }
        }
    }
    sources.sort();
    Ok(sources)
}

/// A source path the export scan could not read.
#[derive(Debug)]
pub struct DomainFfiScanError {
    path: PathBuf,
    error: io::Error,
}

impl DomainFfiScanError {
    fn new(path: &Path, error: io::Error) -> Self {
        Self {
            path: path.to_path_buf(),
            error,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl fmt::Display for DomainFfiScanError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "could not scan {} for FFI exports: {}",
            self.path.display(),
            self.error
        )
    }
}

impl std::error::Error for DomainFfiScanError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.error)
    }
}

#[cfg(test)]
#[path = "tests/domain_ffi/mod.rs"]
mod tests;
