//! Script-facing API: what a game crate needs to export C functions beside
//! its scripts and run code when the engine loads it. The editor's typed API
//! is C#; the raw editor service table stays in `acacia_plugin.h` for C and
//! C++ plugins.

pub use crate::PLUGIN_OK;
pub use crate::PluginExport;
pub use crate::PluginHost;
pub use crate::export_plugin;
pub use crate::set_last_error;
