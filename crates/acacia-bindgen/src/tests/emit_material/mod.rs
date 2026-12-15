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

#[test]
fn rust_parameters_emits_expected_field_types_for_group_slots() {
    let model = ApiModel::load_workspace(&workspace_root()).unwrap();
    let code = rust_parameters(&model);
    assert!(code.contains("    pub factor: f32,\n"), "{code}");
    assert!(code.contains("    pub color: [f32; 3],\n"), "{code}");
    assert!(
        code.contains("    pub texture_asset: Option<acacia_loader::Handle<acacia_image::Texture>>,\n"),
        "{code}"
    );
    assert!(
        code.contains("    pub profile: Option<acacia_loader::Handle<crate::DiffusionProfile>>,\n"),
        "{code}"
    );
}
