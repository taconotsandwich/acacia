//! FBX model import for Acacia.
//!
//! [`FbxImporter`] is a thin frontend that parses `.fbx` files with ufbx,
//! translates the scene into the shared
//! [`ModelDocument`](acacia_model_import::ModelDocument), and emits assets
//! through the shared model emitter. The frontend and emitter are shared with
//! the glTF importer so both formats produce identical asset structures.

mod fbx_importer;
mod frontend;
mod settings;

pub use fbx_importer::{referenced_external_files, FbxImporter};
pub use settings::fbx_import_settings_path;
