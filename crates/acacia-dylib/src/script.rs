//! Script-facing API: what a game crate needs to export C functions beside
//! its scripts and run code when the engine loads it, the editor service an
//! editor plugin asks its host for, and, with `native-importer`,
//! `#[asset_importer]`, which makes an importer plugin of an `Importer`.

pub use crate::EDITOR_SERVICE;
pub use crate::EDITOR_SERVICE_VERSION;
pub use crate::EditorCommandFn;
pub use crate::EditorEventFn;
pub use crate::EditorService;
pub use crate::PLUGIN_OK;
pub use crate::PluginExport;
pub use crate::PluginHost;
pub use crate::export_plugin;
pub use crate::set_last_error;
#[cfg(feature = "native-importer")]
pub use acacia_script_rs_derive::asset_importer;
