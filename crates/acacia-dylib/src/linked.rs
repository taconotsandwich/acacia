//! Plugins linked into the executable, which have no library file to open.
//!
//! `export_plugin!` adds each one's entry to a linker section, the way `#[script]`
//! records its scripts. That also keeps its exports in the executable, however
//! aggressively the link drops unreferenced code, because the entry reaches them.

use crate::abi::PluginInfo;

/// The entry of every plugin in this executable.
#[linkme::distributed_slice]
pub static LINKED_PLUGINS: [extern "C" fn() -> *const PluginInfo];

/// The plugins linked into this executable, loaded. Dropping this unloads them,
/// last loaded first.
#[cfg(feature = "host")]
pub struct LinkedPlugins {
    plugins: Vec<crate::description::DescribedPlugin>,
}

#[cfg(feature = "host")]
impl LinkedPlugins {
    /// Run `load` for each linked plugin. If one fails, the ones before it unload.
    ///
    /// # Safety
    ///
    /// This runs every linked plugin's `load`, and dropping the result its
    /// `unload`. Each entry in [`LINKED_PLUGINS`] must be a trusted acacia plugin's,
    /// as `export_plugin!` records it, whose `load` and `unload` are sound to run.
    pub unsafe fn load() -> Result<Self, crate::PluginFault> {
        let mut loaded = Self {
            plugins: Vec::with_capacity(LINKED_PLUGINS.len()),
        };
        for entry in LINKED_PLUGINS.iter() {
            // SAFETY: the caller vouched for every linked plugin, and a linked
            // plugin's description and code live as long as the executable.
            let plugin = unsafe { crate::description::read_description(entry(), "linked") }?;
            if loaded.names().any(|name| name == plugin.meta.name) {
                return Err(crate::PluginFault::InvalidPlugin {
                    library: plugin.meta.name,
                    reason: "another linked plugin has the same name".to_owned(),
                });
            }
            plugin.run_load()?;
            loaded.plugins.push(plugin);
        }
        Ok(loaded)
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.plugins.iter().map(|plugin| plugin.meta.name.as_str())
    }
}

#[cfg(feature = "host")]
impl Drop for LinkedPlugins {
    fn drop(&mut self) {
        for plugin in self.plugins.iter().rev() {
            crate::exports::retire(
                &plugin.meta.name,
                plugin
                    .exports
                    .iter()
                    .map(String::as_str)
                    .zip(plugin.addresses.iter().copied()),
            );
            if let Some(unload) = plugin.unload {
                // SAFETY: its `load` succeeded, and this is the only `unload` call.
                unsafe { unload() };
            }
        }
    }
}
