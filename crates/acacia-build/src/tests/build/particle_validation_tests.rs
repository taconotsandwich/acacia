use acacia_node::NODE_FILE_FORMAT as NODE_FORMAT;

use super::*;

#[cfg(feature = "acacia-particles3d")]
use acacia_vfx::{CollisionMode, ParticleBackend};

#[cfg(feature = "acacia-particles3d")]
const EFFECT_ID: &str = "30000000-0000-0000-0000-000000000001";

/// A world whose node `torch` carries each of `systems`, all playing the
/// effect.
#[cfg(feature = "acacia-particles3d")]
fn world(systems: &[&str]) -> NodeFile {
    let components: String = systems
        .iter()
        .map(|system| format!("\n[node.components.{system}]\neffect = \"{EFFECT_ID}\"\n"))
        .collect();
    acacia_node::parse_node_file(&format!(
        r#"[node_file]
id = "10000000-0000-0000-0000-000000000001"
name = "sparks"
format_version = {NODE_FORMAT}

[[node]]
id = "20000000-0000-0000-0000-000000000001"
name = "torch"
order = 0
dimension = "3d"
{components}"#
    ))
    .expect("the fixture world parses")
}

#[cfg(feature = "acacia-particles3d")]
fn emitters(systems: &[&str]) -> Vec<ParticleEmitterUse> {
    let authoring = acacia_import::authoring_components();
    particle_emitters(
        Path::new("assets/worlds/sparks.acacia"),
        &world(systems),
        authoring.registry(),
    )
}

#[cfg(feature = "acacia-particles3d")]
const CPU_3D: &[&str] = &["CpuParticleSystem3D"];
#[cfg(feature = "acacia-particles3d")]
const GPU_3D: &[&str] = &["GpuParticleSystem3D"];

#[cfg(feature = "acacia-particles3d")]
fn world_collision_effect() -> ParticleEffects {
    let mut effect = ParticleEffect::default();
    acacia_vfx::engine::effect::collision_mut(&mut effect).mode = CollisionMode::World;
    acacia_vfx::engine::effect::collision_mut(&mut effect).response = true;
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

#[cfg(feature = "acacia-particles3d")]
#[test]
fn packed_worlds_report_their_particle_emitters() {
    let uses = emitters(GPU_3D);
    assert_eq!(uses.len(), 1);
    assert_eq!(uses[0].node, "torch");
    assert_eq!(uses[0].effect, EFFECT_ID.parse::<AssetId>().unwrap());
    assert_eq!(
        uses[0].target,
        ValidationTarget::new(ParticleBackend::Gpu, ParticleDimension::D3)
    );
}

#[cfg(feature = "acacia-particles3d")]
#[test]
fn an_emitter_whose_backend_lacks_a_feature_fails_the_build() {
    let error = validate_particle_emitters(&world_collision_effect(), &emitters(GPU_3D))
        .expect_err("world collision does not run on the GPU backend");
    let BuildError::ContentGroups(inner) = error else {
        panic!("expected ContentGroups error, got: {error:?}");
    };
    let crate::error::ContentGroupBuildError::InvalidParticleSystems { problems } = *inner else {
        panic!("expected InvalidParticleSystems, got: {inner:?}");
    };
    assert!(
        problems.iter().any(|problem| {
            problem.contains("torch") && problem.contains("sparks.acacia") && problem.contains("collision.mode")
        }),
        "expected torch/sparks.acacia/collision.mode in problems: {problems:?}"
    );
}

#[cfg(feature = "acacia-particles3d")]
#[test]
fn an_emitter_on_a_capable_backend_passes() {
    validate_particle_emitters(&world_collision_effect(), &emitters(CPU_3D))
        .expect("world collision runs on the CPU backend");
}

#[test]
fn an_invalid_effect_fails_on_its_own() {
    let mut effect = ParticleEffect::default();
    acacia_vfx::engine::effect::initial_mut(&mut effect).speed = acacia_vfx::ParticleValue::binding("missing");
    let error = ParticleEffects::default()
        .insert(AssetId::new(), "assets/effects/bad.acaciadata".to_string(), effect)
        .expect_err("a binding to an undeclared parameter is an error");
    let BuildError::ContentGroups(inner) = error else {
        panic!("expected ContentGroups error, got: {error:?}");
    };
    let crate::error::ContentGroupBuildError::InvalidParticleEffect { path, errors, .. } = *inner else {
        panic!("expected InvalidParticleEffect, got: {inner:?}");
    };
    assert_eq!(path, "assets/effects/bad.acaciadata");
    assert!(
        errors.iter().any(|entry| entry.contains("missing")),
        "expected missing parameter in errors: {errors:?}"
    );
}

#[cfg(feature = "acacia-particles3d")]
#[test]
fn emitters_of_unpacked_effects_are_skipped() {
    validate_particle_emitters(&ParticleEffects::default(), &emitters(GPU_3D))
        .expect("an unknown effect is the asset reference check's to report");
}

#[cfg(feature = "acacia-particles3d")]
#[test]
fn a_node_with_a_cpu_and_a_gpu_system_of_one_dimension_fails_the_build() {
    let both = emitters(&["CpuParticleSystem3D", "GpuParticleSystem3D"]);
    assert_eq!(both.len(), 2);
    let error = validate_particle_emitters(&ParticleEffects::default(), &both)
        .expect_err("a node plays one particle system per dimension");
    let BuildError::ContentGroups(inner) = error else {
        panic!("expected ContentGroups error, got: {error:?}");
    };
    let crate::error::ContentGroupBuildError::InvalidParticleSystems { problems } = *inner else {
        panic!("expected InvalidParticleSystems, got: {inner:?}");
    };
    assert!(
        problems
            .iter()
            .any(|problem| problem.contains("torch") && problem.contains("CpuParticleSystem3D")),
        "expected torch/CpuParticleSystem3D in problems: {problems:?}"
    );
}
