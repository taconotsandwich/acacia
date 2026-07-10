//! FBX and OBJ model import for Acacia.
//!
//! [`FbxImporter`] and [`ObjImporter`] are thin frontends that parse `.fbx` and
//! Wavefront `.obj` files with ufbx, translate the scene into the shared
//! [`ModelDocument`](acacia_model_import::ModelDocument), and emit assets
//! through the shared model emitter. The scene -> document mapping in
//! [`frontend`] is shared across both formats and the glTF importer, so all
//! three produce identical asset structures.

mod fbx_importer;
mod frontend;
mod obj_importer;
mod settings;

pub use fbx_importer::{
    model_input_files as fbx_model_input_files, referenced_external_files, FbxImporter,
    FBX_IMPORTER_VERSION,
};
pub use obj_importer::{
    model_input_files as obj_model_input_files, ObjImporter, OBJ_IMPORTER_VERSION,
};
pub use settings::{fbx_import_settings_path, obj_import_settings_path};
