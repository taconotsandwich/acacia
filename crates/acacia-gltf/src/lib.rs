//! glTF 2.0 model import for Acacia.
//!
//! [`GltfImporter`] is a thin frontend that parses `.gltf`/`.glb` files with the
//! `gltf` crate, translates the document into the shared
//! [`ModelDocument`](acacia_model_import::ModelDocument), and emits assets
//! through the shared model emitter. The frontend and emitter are shared with
//! the FBX importer so both formats produce identical asset structures.

mod frontend;
mod gltf_importer;
mod settings;

pub use gltf_importer::{
    gltf_importer_version, model_input_files as gltf_model_input_files, GltfImporter,
    GLTF_IMPORTER_VERSION_ANIMATED, GLTF_IMPORTER_VERSION_STATIC,
};
pub use settings::gltf_import_settings_path;
