//! Compile-time lock on the supported API: every root item is named here, and
//! the emitter controls are pinned to their exact signatures. A change that
//! breaks this file breaks scripts; it needs a deliberate API decision, not a
//! test fix.

use acacia_value::Value;
use acacia_vfx::{
    CAPABILITIES, Capability, Diagnostic, EffectReport, ParameterDecl, ParticleBackend, ParticleDimension,
    ParticleEffect, ParticleFinishedAction, ParticleParameter, ParticleParameterOverrides, ParticleParameters,
    ParticleParametersMut, ParticleSeedMode, ParticleStopBehavior, ValidationTarget, validate_effect,
    validate_effect_for,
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
    let _: fn(&str) -> ParticleParameter = ParticleParameter::from_name;
    let _: fn(&ParameterDecl) -> ParticleParameter = ParameterDecl::id;
    let _: fn(&mut ParticleParameterOverrides, &str, Value) = ParticleParameterOverrides::set;
    let _: fn(&ParticleParameterOverrides, ParticleParameter) -> Option<Value> = ParticleParameterOverrides::get;
    let _: fn(&mut ParticleParameterOverrides, ParticleParameter) -> bool = ParticleParameterOverrides::remove;
    let _: fn(&mut ParticleParameterOverrides) = ParticleParameterOverrides::clear;
    let _: fn(&ParticleParameters<'static>, &str) -> bool = ParticleParameters::has;
    let _: fn(&ParticleParameters<'static>, &str) -> Option<Value> = ParticleParameters::get;
    let _: fn(&ParticleParametersMut<'static>, &str) -> bool = ParticleParametersMut::has;
    let _: fn(&ParticleParametersMut<'static>, &str) -> Option<Value> = ParticleParametersMut::get;
    let _: fn(&mut ParticleParametersMut<'static>, &str, Value) = ParticleParametersMut::set;
    let _: fn(&mut ParticleParametersMut<'static>, &str) -> bool = ParticleParametersMut::reset;
    let _: fn(&mut ParticleParametersMut<'static>) = ParticleParametersMut::clear;
    let _: fn(&ParameterDecl) -> acacia_value::ValueShape = ParameterDecl::shape;
    assert_eq!(
        ParticleParameter::from_name("scale"),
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
