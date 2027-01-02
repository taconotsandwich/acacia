use acacia_app::App;
use acacia_core::AssetId;
use acacia_ecs::IncludeInactive;
use acacia_render::material::{MATERIAL_SHADER_SCHEMA, MaterialShaderDescriptor};
use acacia_render3d::{MaterialId, MeshRenderer};
use acacia_shader_test_support::material_authoring::load_material;
use serde_json::{Value, json};

/// Load a project material into `app`: the material shader `descriptor`
/// describes, drawn by `wgsl`, and the instance of it `instance` describes,
/// each without its schema or the asset it references. Returns the instance.
pub(super) fn load_project_material(app: &mut App, mut descriptor: Value, instance: Value, wgsl: String) -> MaterialId {
    descriptor["schema"] = json!(MATERIAL_SHADER_SCHEMA);
    descriptor["shader"] = json!(AssetId::new());
    let descriptor: MaterialShaderDescriptor = serde_json::from_value(descriptor).unwrap();
    MaterialId(load_material(app, &descriptor, instance, wgsl, &[]))
}

/// Point every renderer at `material`.
pub(super) fn retarget(app: &mut App, material: MaterialId) {
    app.world
        .for_each_component_mut::<MeshRenderer>(IncludeInactive, |_, mut renderer| {
            renderer.set_material(material.into());
        });
}
