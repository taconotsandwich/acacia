use super::*;

use acacia_vfx::{CollisionMode, ParticleBackend};

const EFFECT_ID: &str = "30000000-0000-0000-0000-000000000001";

fn world(backend: &str) -> NodeFile {
    acacia_node::parse_node_file(&format!(
        r#"[node_file]
id = "10000000-0000-0000-0000-000000000001"
name = "sparks"
format_version = 1

[[node]]
id = "20000000-0000-0000-0000-000000000001"
name = "torch"
order = 0
dimension = "3d"

[node.components.ParticleSystem3D]
effect = "{EFFECT_ID}"
backend = "{backend}"
"#
    ))
    .expect("the fixture world parses")
}

fn emitters(backend: &str) -> Vec<ParticleEmitterUse> {
    let authoring = super::super::authoring_registry::authoring_components();
    particle_emitters(
        Path::new("assets/worlds/sparks.acacia"),
        &world(backend),
        &authoring.registry,
    )
}

fn world_collision_effect() -> ParticleEffects {
    let mut effect = ParticleEffect::default();
    effect.collision.mode = CollisionMode::World;
    effect.collision.response = true;
    let mut effects = ParticleEffects::default();
    effects
        .insert(
            EFFECT_ID.parse().unwrap(),
            "assets/effects/sparks.acaciadata".to_string(),
            effect,
        )
        .expect("the effect is valid on its own");
    effects
}

#[test]
fn packed_worlds_report_their_particle_emitters() {
    let uses = emitters("Gpu");
    assert_eq!(uses.len(), 1);
    assert_eq!(uses[0].node, "torch");
    assert_eq!(uses[0].effect, EFFECT_ID.parse::<AssetId>().unwrap());
    assert_eq!(
        uses[0].target,
        ValidationTarget::new(ParticleBackend::Gpu, ParticleDimension::D3)
    );
}

#[test]
fn an_emitter_whose_backend_lacks_a_feature_fails_the_build() {
    let error = validate_particle_emitters(&world_collision_effect(), &emitters("Gpu"))
        .expect_err("world collision does not run on the GPU backend");
    let message = error.to_string();
    assert!(message.contains("torch"), "{message}");
    assert!(message.contains("sparks.acacia"), "{message}");
    assert!(message.contains("collision.mode"), "{message}");
}

#[test]
fn an_emitter_on_a_capable_backend_passes() {
    validate_particle_emitters(&world_collision_effect(), &emitters("Cpu"))
        .expect("world collision runs on the CPU backend");
}

#[test]
fn an_invalid_effect_fails_on_its_own() {
    let mut effect = ParticleEffect::default();
    effect.initial.speed = acacia_vfx::ParticleValue::binding("missing");
    let error = ParticleEffects::default()
        .insert(
            AssetId::new(),
            "assets/effects/bad.acaciadata".to_string(),
            effect,
        )
        .expect_err("a binding to an undeclared parameter is an error");
    let message = error.to_string();
    assert!(message.contains("bad.acaciadata"), "{message}");
    assert!(message.contains("missing"), "{message}");
}

#[test]
fn emitters_of_unpacked_effects_are_skipped() {
    validate_particle_emitters(&ParticleEffects::default(), &emitters("Gpu"))
        .expect("an unknown effect is the asset reference check's to report");
}
