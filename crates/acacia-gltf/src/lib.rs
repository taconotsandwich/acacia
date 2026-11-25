//! glTF 2.0 model import for Acacia.
//!
//! [`GltfImporter`] is a thin frontend that parses `.gltf`/`.glb` files with the
//! `gltf` crate, translates the document into the shared
//! [`ModelDocument`](acacia_model_import::ModelDocument), and emits assets
//! through the shared model emitter. The frontend and emitter are shared with
//! the FBX importer so both formats produce identical asset structures.

#![forbid(unsafe_code)]

mod frontend;
mod gltf_importer;
mod importer;
mod local_inputs;

pub use importer::register;

pub use gltf_importer::{
    GLTF_IMPORTER_ANIMATED_ALGORITHM, GLTF_IMPORTER_STATIC_ALGORITHM, GltfImporter,
    model_dependencies as gltf_model_dependencies, model_import_capabilities,
    model_input_files as gltf_model_input_files,
};
