//! Compile-time lock on the supported API: every root item is named here, and
//! the emitter controls are pinned to their exact signatures. A change that
//! breaks this file breaks scripts; it needs a deliberate API decision, not a
//! test fix.

use acacia_value::Value;
use acacia_vfx::{
    CAPABILITIES, Capability, Diagnostic, EffectReport, ParameterDecl, ParameterId, ParameterOverrides,
    ParticleBackend, ParticleDimension, ParticleEffect, ParticleFinishedAction, ParticleSeedMode, ParticleStopBehavior,
    ValidationTarget, validate_effect, validate_effect_for,
};

#[test]
fn the_lifecycle_enums_keep_their_defaults() {
    assert_eq!(ParticleStopBehavior::default(), ParticleStopBehavior::StopEmitting);
    assert_eq!(ParticleSeedMode::default(), ParticleSeedMode::Fixed);
    assert_eq!(ParticleFinishedAction::default(), ParticleFinishedAction::None);
    assert_eq!(ParticleBackend::default(), ParticleBackend::Cpu);
}

#[test]
fn parameters_are_addressed_by_name_or_id() {
    let _: fn(&str) -> ParameterId = ParameterId::from_name;
    let _: fn(&ParameterDecl) -> ParameterId = ParameterDecl::id;
    let _: fn(&mut ParameterOverrides, &str, Value) = ParameterOverrides::set;
    let _: fn(&ParameterOverrides, ParameterId) -> Option<Value> = ParameterOverrides::get;
    let _: fn(&mut ParameterOverrides, ParameterId) -> bool = ParameterOverrides::remove;
    let _: fn(&ParameterDecl) -> acacia_value::ValueShape = ParameterDecl::shape;
    assert_eq!(
        ParameterId::from_name("scale"),
        ParameterDecl::new("scale", Value::from_f32(1.0)).id()
    );
}

#[test]
fn effects_decode_and_validate_through_the_root() {
    let _: fn(&ParticleEffect) -> EffectReport = validate_effect;
    let report = validate_effect(&ParticleEffect::default());
    let _: &[Diagnostic] = report.diagnostics();
    let _: bool = report.has_errors();
}

#[test]
fn effects_validate_against_a_backend_through_the_root() {
    let _: fn(&ParticleEffect, ValidationTarget) -> EffectReport = validate_effect_for;
    let _: fn(ParticleBackend, ParticleDimension) -> ValidationTarget = ValidationTarget::new;
    let _: &[Capability] = CAPABILITIES;
    for dimension in [ParticleDimension::D2, ParticleDimension::D3] {
        for backend in [ParticleBackend::Cpu, ParticleBackend::Gpu] {
            let target = ValidationTarget::new(backend, dimension);
            assert_eq!((target.backend, target.dimension), (backend, dimension));
        }
    }
}
