use super::*;
use acacia_core::AssetId;
use acacia_vfx::{CURRENT_SCHEMA, RenderMode};

fn bake(source: &str) -> Vec<u8> {
    let value = toml::from_str::<acacia_binary::Value>(source).expect("particle fixture parses");
    acacia_binary::binary_value::encode(&value).unwrap()
}

fn load(source: &str) -> (Result<ParticleEffect, AssetError>, LoadContext) {
    let mut ctx = LoadContext::new(AssetId::new());
    let result = ParticleEffectLoader3D.load(&bake(source), &mut ctx);
    (result, ctx)
}

#[test]
fn registers_render_and_shape_meshes_as_dependencies() {
    let render_mesh = AssetId::new();
    let shape_mesh = AssetId::new();
    let (effect, ctx) = load(&format!(
        r#"
schema = {CURRENT_SCHEMA}

[shape]
type = "MeshSurface"
mesh = "{shape_mesh}"

[render]
mode = "Mesh"
mesh = "{render_mesh}"
"#,
    ));
    let effect = effect.expect("effect with meshes should load");
    assert_eq!(acacia_vfx::engine::effect::render(&effect).mode, RenderMode::Mesh);
    assert_eq!(acacia_vfx::engine::effect::render(&effect).mesh.id(), render_mesh);
    assert_eq!(ctx.dependencies, vec![render_mesh, shape_mesh]);
}

#[test]
fn omitted_mesh_is_not_a_dependency() {
    let (effect, ctx) = load(&format!("schema = {CURRENT_SCHEMA}\n[render]\nmode = \"Mesh\"\n"));
    let effect = effect.expect("effect without mesh should load");
    assert!(acacia_vfx::engine::effect::render(&effect).mesh.is_nil());
    assert!(ctx.dependencies.is_empty());
}
