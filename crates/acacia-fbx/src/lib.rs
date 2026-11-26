#![forbid(unsafe_code)]

mod fbx_importer;
mod importer;

pub use importer::register;

pub use fbx_importer::{
    FBX_IMPORTER_ANIMATED_ALGORITHM, FBX_IMPORTER_STATIC_ALGORITHM, FbxImporter,
    model_dependencies as fbx_model_dependencies, model_import_capabilities,
    model_input_files as fbx_model_input_files,
};
