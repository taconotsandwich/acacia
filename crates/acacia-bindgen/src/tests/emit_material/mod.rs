use super::*;
use crate::api_sources::workspace_root;

#[test]
fn rust_parameters_emits_shading_enums_and_material_slot_structs() {
    let model = ApiModel::load_workspace(&workspace_root()).unwrap();
    let code = rust_parameters(&model);
    assert!(code.contains("pub enum ShadingPath"), "{code}");
    assert!(code.contains("pub enum ShadingModel"), "{code}");
    assert!(code.contains("impl Default for"), "{code}");
}
