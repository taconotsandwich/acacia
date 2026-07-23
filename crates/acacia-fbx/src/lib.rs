mod fbx_importer;

pub use fbx_importer::{
    model_dependencies as fbx_model_dependencies, model_import_capabilities,
    model_input_files as fbx_model_input_files, FbxImporter, FBX_IMPORTER_ANIMATED_V1,
    FBX_IMPORTER_STATIC_V1,
};
