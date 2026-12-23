//! Script-facing API: what a game crate needs to export C functions beside
//! its scripts and run code when the engine loads it, the editor service an
//! editor plugin asks its host for, and, with `native-importer`,
//! `#[asset_importer]`, the native importer ABI and the request codec an
//! importer plugin answers through.

pub use crate::EDITOR_SERVICE;
pub use crate::EDITOR_SERVICE_VERSION;
pub use crate::EditorCommandFn;
pub use crate::EditorEventFn;
pub use crate::EditorService;
#[cfg(feature = "native-importer")]
pub use crate::NATIVE_IMPORTER_ABI;
#[cfg(feature = "native-importer")]
pub use crate::NativeBytes;
#[cfg(feature = "native-importer")]
pub use crate::NativeImporterCallback;
#[cfg(feature = "native-importer")]
pub use crate::NativeImporterDeclaration;
#[cfg(feature = "native-importer")]
pub use crate::NativeImporterManifest;
#[cfg(feature = "native-importer")]
pub use crate::NativeImporterReleaseCallback;
#[cfg(feature = "native-importer")]
pub use crate::NativeImporterResponse;
pub use crate::PLUGIN_OK;
pub use crate::PluginExport;
pub use crate::PluginHost;
pub use crate::export_plugin;
#[cfg(feature = "native-importer")]
pub use crate::release_owned_native_importer_response;
pub use crate::set_last_error;
#[cfg(feature = "native-importer")]
pub use acacia_import_protocol::decode_importer_request;
#[cfg(feature = "native-importer")]
pub use acacia_import_protocol::encode_importer_response;
#[cfg(feature = "native-importer")]
pub use acacia_script_rs_derive::asset_importer;
