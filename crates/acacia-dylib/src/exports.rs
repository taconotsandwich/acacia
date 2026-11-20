//! A loaded plugin's exports by name, for Rust code linked into the engine.
//!
//! C# reaches a plugin through its import resolver. Rust code has no such thing, and
//! its crate may not link the plugin at all, so the engine keeps this table. A plugin
//! holds its own copy of this crate with an empty table, so plugins can't use this
//! to call each other.
//!
//! Each export keeps the signature its plugin's description gives, and a caller
//! names the one it was generated for, so a plugin and bindings built from
//! different API files fail the lookup instead of the call.

use alloc::collections::BTreeMap;
use alloc::string::String;
use core::fmt;
use std::sync::{OnceLock, RwLock};

static EXPORTS: RwLock<BTreeMap<String, BTreeMap<String, ExportedFunction>>> =
    RwLock::new(BTreeMap::new());
static SOURCE: OnceLock<FunctionSource> = OnceLock::new();

/// A function a loaded plugin exports.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExportedFunction {
    pub address: usize,
    /// How to call it, such as `i32(f32)`, if the plugin's description says.
    pub signature: Option<String>,
}

/// Finds a function in a table this copy of the crate does not hold.
pub type FunctionSource = fn(plugin: &str, function: &str) -> Option<ExportedFunction>;

/// Look in `source` for what this copy's table lacks. Editor code compiled into a
/// library of its own has a copy of this crate too, and the editor holds the plugins.
pub fn connect_function_source(source: FunctionSource) {
    let _ = SOURCE.set(source);
}

/// Why a plugin's function can't be called through bindings that expect a
/// signature.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PluginFunctionError {
    /// The plugin isn't loaded, or doesn't export the function.
    Missing { plugin: String, function: String },
    /// The plugin exports the function without saying how to call it.
    Unsigned { plugin: String, function: String },
    /// The plugin exports the function with another signature.
    Mismatch {
        plugin: String,
        function: String,
        expected: String,
        found: String,
    },
}

impl fmt::Display for PluginFunctionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing { plugin, function } => write!(
                formatter,
                "native plugin `{plugin}` is not loaded or does not export `{function}`"
            ),
            Self::Unsigned { plugin, function } => write!(
                formatter,
                "native plugin `{plugin}` exports `{function}` without a signature to check \
                 calls against; rebuild the plugin with the export table generated from its \
                 API file"
            ),
            Self::Mismatch {
                plugin,
                function,
                expected,
                found,
            } => write!(
                formatter,
                "native plugin `{plugin}` exports `{function}` as `{found}`, but its bindings \
                 call it as `{expected}`; rebuild the plugin or regenerate the bindings from \
                 the same API file"
            ),
        }
    }
}

impl core::error::Error for PluginFunctionError {}

/// What a loaded plugin exports under `function`, by the name its description
/// gives.
pub fn find_export(plugin: &str, function: &str) -> Option<ExportedFunction> {
    let published = EXPORTS
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(plugin)
        .and_then(|exports| exports.get(function))
        .cloned();
    published.or_else(|| SOURCE.get().and_then(|source| source(plugin, function)))
}

/// The address of a function a loaded plugin exports, if it exports it with
/// `signature`. Look it up for each call: a hot reload or unload retires the
/// address, and a reload can change the signature.
pub fn plugin_function(
    plugin: &str,
    function: &str,
    signature: &str,
) -> Result<*const (), PluginFunctionError> {
    let export = find_export(plugin, function).ok_or_else(|| PluginFunctionError::Missing {
        plugin: plugin.into(),
        function: function.into(),
    })?;
    match export.signature {
        Some(found) if found == signature => Ok(export.address as *const ()),
        Some(found) => Err(PluginFunctionError::Mismatch {
            plugin: plugin.into(),
            function: function.into(),
            expected: signature.into(),
            found,
        }),
        None => Err(PluginFunctionError::Unsigned {
            plugin: plugin.into(),
            function: function.into(),
        }),
    }
}

/// Publish an image's exports. During a hot reload they replace the old image's,
/// signatures included.
#[cfg(feature = "host")]
pub(crate) fn publish<'a>(
    plugin: &str,
    exports: impl Iterator<Item = (&'a str, &'a ExportedFunction)>,
) {
    let mut table = EXPORTS
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let published = table.entry(plugin.into()).or_default();
    for (name, export) in exports {
        published.insert(name.into(), export.clone());
    }
}

/// Remove an image's exports. During a hot reload the new image has already replaced
/// them, so only entries still holding this image's addresses go.
#[cfg(feature = "host")]
pub(crate) fn retire<'a>(
    plugin: &str,
    exports: impl Iterator<Item = (&'a str, &'a ExportedFunction)>,
) {
    let mut table = EXPORTS
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(published) = table.get_mut(plugin) else {
        return;
    };
    for (name, export) in exports {
        if published.get(name).map(|current| current.address) == Some(export.address) {
            published.remove(name);
        }
    }
    if published.is_empty() {
        table.remove(plugin);
    }
}

/// The engine's check that a loaded plugin exports `function` with `signature`, for
/// C# bindings: they bind to the plugin's library by name, so they never see its
/// description. Returns 0 if it does, and otherwise -1, with the reason in
/// [`acacia_plugin_last_error`](crate::acacia_plugin_last_error).
///
/// # Safety
/// Each pointer must address its length in readable bytes, unless the length is 0.
#[cfg(any(feature = "loader", feature = "host-symbol"))]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_plugin_check_export(
    plugin: *const u8,
    plugin_len: usize,
    function: *const u8,
    function_len: usize,
    signature: *const u8,
    signature_len: usize,
) -> i32 {
    // SAFETY: the caller passes each pointer with the length it addresses.
    let strings = unsafe {
        (
            utf8(plugin, plugin_len),
            utf8(function, function_len),
            utf8(signature, signature_len),
        )
    };
    let result = match strings {
        (Some(plugin), Some(function), Some(signature)) => {
            plugin_function(plugin, function, signature).map(|_| ())
        }
        _ => {
            crate::set_last_error("a native plugin signature check got a null or non-UTF-8 name");
            return -1;
        }
    };
    match result {
        Ok(()) => 0,
        Err(error) => {
            crate::set_last_error(error.to_string());
            -1
        }
    }
}

/// # Safety
/// `bytes` must address `len` readable bytes, unless `len` is 0.
#[cfg(any(feature = "loader", feature = "host-symbol"))]
unsafe fn utf8<'a>(bytes: *const u8, len: usize) -> Option<&'a str> {
    if len == 0 {
        return Some("");
    }
    if bytes.is_null() {
        return None;
    }
    // SAFETY: `bytes` is non-null and, by this function's contract, addresses `len`
    // readable bytes that outlive the check reading them.
    core::str::from_utf8(unsafe { core::slice::from_raw_parts(bytes, len) }).ok()
}

#[cfg(all(test, feature = "host"))]
#[path = "tests/exports/mod.rs"]
mod tests;
