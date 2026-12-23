//! Script-facing API: what a game crate needs to export C functions beside
//! its scripts and run code when the engine loads it, and, with
//! `native-importer`, `#[asset_importer]`, which makes an importer plugin of
//! an `Importer`. A Rust editor plugin reaches the editor through the typed
//! `acacia::editor` API; the raw editor service table stays in
//! `acacia_plugin.h` for C and C++ plugins.

pub use crate::PLUGIN_OK;
pub use crate::PluginExport;
pub use crate::PluginHost;
pub use crate::export_plugin;
pub use crate::set_last_error;
#[cfg(feature = "native-importer")]
pub use acacia_script_rs_derive::asset_importer;
