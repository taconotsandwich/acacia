#![forbid(unsafe_code)]

mod importer;
mod obj_importer;

pub use importer::register;

pub use obj_importer::{
    OBJ_IMPORTER_ALGORITHM, ObjImporter, model_dependencies as obj_model_dependencies, model_import_capabilities,
    model_input_files as obj_model_input_files,
};
