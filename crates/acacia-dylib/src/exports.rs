//! A loaded plugin's exports by name, for Rust code linked into the engine.
//!
//! C# reaches a plugin through its import resolver. Rust code has no such thing, and
//! its crate may not link the plugin at all, so the engine keeps this table. A plugin
//! holds its own copy of this crate with an empty table, so plugins can't use this
//! to call each other.

use alloc::collections::BTreeMap;
use alloc::string::String;
use core::fmt;
use std::sync::{OnceLock, RwLock};

static EXPORTS: RwLock<BTreeMap<String, BTreeMap<String, usize>>> = RwLock::new(BTreeMap::new());
static SOURCE: OnceLock<FunctionSource> = OnceLock::new();

/// Finds a function in a table this copy of the crate does not hold.
pub type FunctionSource = fn(plugin: &str, function: &str) -> Option<*const ()>;

/// Look in `source` for what this copy's table lacks. Editor code compiled into a
/// library of its own has a copy of this crate too, and the editor holds the plugins.
pub fn connect_function_source(source: FunctionSource) {
    let _ = SOURCE.set(source);
}

/// A plugin isn't loaded, or doesn't export the function asked for.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PluginFunctionMissing {
    pub plugin: String,
    pub function: String,
}

impl fmt::Display for PluginFunctionMissing {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "native plugin `{}` is not loaded or does not export `{}`",
            self.plugin, self.function
        )
    }
}

impl core::error::Error for PluginFunctionMissing {}

/// The address of a function a loaded plugin exports, under the name its description
/// gives. Look it up for each call: a hot reload or unload retires the address.
pub fn plugin_function(plugin: &str, function: &str) -> Result<*const (), PluginFunctionMissing> {
    let published = EXPORTS
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(plugin)
        .and_then(|exports| exports.get(function))
        .map(|address| *address as *const ());
    published
        .or_else(|| SOURCE.get().and_then(|source| source(plugin, function)))
        .ok_or_else(|| PluginFunctionMissing {
            plugin: plugin.into(),
            function: function.into(),
        })
}

#[cfg(feature = "host")]
pub(crate) fn publish<'a>(plugin: &str, exports: impl Iterator<Item = (&'a str, usize)>) {
    let mut table = EXPORTS
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let published = table.entry(plugin.into()).or_default();
    for (name, address) in exports {
        published.insert(name.into(), address);
    }
}

/// Remove an image's exports. During a hot reload the new image has already replaced
/// them, so only entries still holding this image's addresses go.
#[cfg(feature = "host")]
pub(crate) fn retire<'a>(plugin: &str, exports: impl Iterator<Item = (&'a str, usize)>) {
    let mut table = EXPORTS
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(published) = table.get_mut(plugin) else {
        return;
    };
    for (name, address) in exports {
        if published.get(name) == Some(&address) {
            published.remove(name);
        }
    }
    if published.is_empty() {
        table.remove(plugin);
    }
}
