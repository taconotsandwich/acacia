use super::*;
use acacia_core::AssetId;

use crate::effect::{EmitterShapeDesc, ModifierDesc, RenderMode, SubEmitterEventDesc};
use crate::value::ParticleValue;
use glam::Vec3;

fn bake(source: &str) -> Vec<u8> {
    let value = toml::from_str::<acacia_binary::Value>(source).expect("particle fixture parses");
    acacia_binary::binary_value::encode(&value)
}

fn load(source: &str) -> (Result<ParticleEffect, AssetError>, LoadContext) {
    let mut ctx = LoadContext::new(AssetId::new());
    let result = ParticleEffectLoader.load(&bake(source), &mut ctx);
    (result, ctx)
}

#[test]
fn loads_an_authored_effect_with_envelope_header() {
    // A realistic authored dust effect, including the `type = "..."`
    // envelope line that the document ignores.
    let (effect, ctx) = load(
        r#"
type = "acacia.vfx.particleeffect"
schema = 2

[lifecycle]
max_particles = 64

[emission]
rate_over_time = 0.0

[[emission.bursts]]
count = 24

[shape]
type = "Hemisphere"
radius = 0.35

[initial]
speed = { mode = "Range", min = 1.2, max = 3.0 }
lifetime = { mode = "Range", min = 0.55, max = 0.95 }

[[modifiers]]
type = "Gravity"
acceleration = [0.0, -9.81, 0.0]
"#,
    );
    let effect = effect.expect("authored dust effect should load");
    assert_eq!(effect.lifecycle.max_particles, 64);
    assert_eq!(effect.initial.speed, ParticleValue::range(1.2, 3.0));
    assert_eq!(effect.shape, EmitterShapeDesc::Hemisphere { radius: 0.35 });
    assert_eq!(effect.render.mode, RenderMode::Billboard);
    assert_eq!(effect.emission.bursts.len(), 1);
    assert_eq!(
        effect.emission.bursts[0].count,
        ParticleValue::Constant(24.0)
    );
    assert!(matches!(
        &effect.modifiers[0],
        ModifierDesc::Gravity(gravity)
            if gravity.acceleration == ParticleValue::Constant(Vec3::new(0.0, -9.81, 0.0))
    ));
    // No texture referenced -> no dependencies recorded.
    assert!(ctx.dependencies.is_empty());
    assert!(effect.render.texture.is_nil());
}

#[test]
fn loads_a_version_1_document_through_the_upgrade() {
    let (effect, _) = load(
        r#"
type = "acacia.vfx.particleeffect"
spawn_rate = 5.0
speed_range = [1.0, 2.0]
lifetime_range = [0.5, 0.5]
max_particles = 16
"#,
    );
    let effect = effect.expect("a version-1 effect still loads");
    assert_eq!(effect.emission.rate_over_time, ParticleValue::Constant(5.0));
    assert_eq!(effect.initial.lifetime, ParticleValue::Constant(0.5));
    assert_eq!(effect.lifecycle.max_particles, 16);
}

#[test]
fn refuses_an_effect_with_validation_errors() {
    let (effect, _) = load(
        r#"
schema = 2

[initial]
speed = { mode = "Binding", parameter = "undeclared" }
"#,
    );
    match effect {
        Err(AssetError::Deserialize(message)) => {
            assert!(message.contains("initial.speed"), "{message}");
        }
        other => panic!("expected a validation failure, got {other:?}"),
    }
}

#[test]
fn refuses_unknown_keys_in_a_current_document() {
    let (effect, _) = load("schema = 2\nspawn_rate = 1.0\n");
    assert!(matches!(effect, Err(AssetError::Deserialize(_))));
}

#[test]
fn registers_texture_as_dependency() {
    let texture_id = AssetId::new();
    let (effect, ctx) = load(&format!(
        r#"
schema = 2

[render]
texture = "{texture_id}"
"#,
    ));
    let effect = effect.expect("effect with texture should load");
    assert_eq!(effect.render.texture.id(), texture_id);
    assert_eq!(ctx.dependencies, vec![texture_id]);
}

#[cfg(feature = "particles3d")]
#[test]
fn registers_render_and_shape_meshes_as_dependencies() {
    let render_mesh = AssetId::new();
    let shape_mesh = AssetId::new();
    let (effect, ctx) = load(&format!(
        r#"
schema = 2

[shape]
type = "MeshSurface"
mesh = "{shape_mesh}"

[render]
mode = "Mesh"
mesh = "{render_mesh}"
"#,
    ));
    let effect = effect.expect("effect with meshes should load");
    assert_eq!(effect.render.mode, RenderMode::Mesh);
    assert_eq!(effect.render.mesh.id(), render_mesh);
    assert_eq!(ctx.dependencies, vec![render_mesh, shape_mesh]);
}

#[cfg(feature = "particles3d")]
#[test]
fn omitted_mesh_is_not_a_dependency() {
    let (effect, ctx) = load("schema = 2\n[render]\nmode = \"Mesh\"\n");
    let effect = effect.expect("effect without mesh should load");
    assert!(effect.render.mesh.is_nil());
    assert!(ctx.dependencies.is_empty());
}

#[test]
fn registers_sub_emitter_children_as_dependencies() {
    let texture_id = AssetId::new();
    let spark_id = AssetId::new();
    let smoke_id = AssetId::new();
    let (effect, ctx) = load(&format!(
        r#"
schema = 2

[render]
texture = "{texture_id}"

[[sub_emitters]]
event = "Collision"
effect = "{spark_id}"
count = 4

[[sub_emitters]]
event = "Death"
effect = "{smoke_id}"

[[sub_emitters]]
event = "Birth"
effect = "00000000-0000-0000-0000-000000000000"
"#,
    ));
    let effect = effect.expect("effect with sub-emitters should load");
    assert_eq!(effect.sub_emitters.len(), 3);
    assert_eq!(effect.sub_emitters[0].event, SubEmitterEventDesc::Collision);
    assert_eq!(effect.sub_emitters[0].effect.id(), spark_id);
    assert_eq!(effect.sub_emitters[0].count, 4);
    // An omitted count releases one particle per firing.
    assert_eq!(effect.sub_emitters[1].count, 1);
    // Texture and every non-nil child are dependencies; the nil child is an
    // authoring hole, not something to chase through the asset server.
    assert_eq!(ctx.dependencies, vec![texture_id, spark_id, smoke_id]);
}

#[test]
fn invalid_binary_yields_deserialize_error() {
    let mut ctx = LoadContext::new(AssetId::new());
    let result = ParticleEffectLoader.load(b"not an acacia binary value", &mut ctx);
    match result {
        Err(AssetError::Deserialize(_)) => {}
        other => panic!("expected Deserialize error, got: {other:?}"),
    }
}

#[test]
fn extensions_are_acaciadata() {
    assert_eq!(ParticleEffectLoader.extensions(), &["acaciadata"]);
}
