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

pub use fbx_importer::{referenced_external_files, FbxImporter};
pub use obj_importer::ObjImporter;
pub use settings::{fbx_import_settings_path, obj_import_settings_path};
