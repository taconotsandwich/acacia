use super::*;

use glam::{UVec2, Vec3, Vec4};

use crate::curve::Curve;
use crate::effect::{
    Burst, LimitVelocityModifier, NoiseModifier, SizeModifier, SubEmitterDesc, SubEmitterEventDesc,
    TextureSheetModifier,
};
use crate::parameters::ParameterValue;

fn paths(report: &EffectReport, severity: Severity) -> Vec<&str> {
    report
        .diagnostics()
        .iter()
        .filter(|diagnostic| diagnostic.severity == severity)
        .map(|diagnostic| diagnostic.path.as_str())
        .collect()
}

#[test]
fn the_default_effect_is_clean() {
    let report = validate_effect(&ParticleEffect::default());
    assert!(report.is_clean(), "{:?}", report.diagnostics());
}

#[test]
fn bindings_must_name_a_declared_parameter_of_a_fitting_type() {
    let mut effect = ParticleEffect {
        parameters: vec![ParameterDecl::new("tint", ParameterValue::Color(Vec4::ONE))],
        ..Default::default()
    };
    effect.initial.speed = ParticleValue::binding("missing");
    effect.initial.size = ParticleValue::binding("tint");
    effect.initial.color = ParticleColor::Binding {
        parameter: "tint".into(),
        intensity: 1.0,
    };
    let report = validate_effect(&effect);
    assert_eq!(
        paths(&report, Severity::Error),
        ["initial.speed", "initial.size"]
    );
    let message = &report.errors().next().unwrap().message;
    assert!(
        message.contains("undeclared parameter `missing`"),
        "{message}"
    );
}

#[test]
fn parameter_declarations_need_unique_names_and_finite_defaults() {
    let effect = ParticleEffect {
        parameters: vec![
            ParameterDecl::new("a", ParameterValue::Float(1.0)),
            ParameterDecl::new("a", ParameterValue::Float(2.0)),
            ParameterDecl::new("", ParameterValue::Vec3(Vec3::new(f32::NAN, 0.0, 0.0))),
        ],
        ..Default::default()
    };
    let report = validate_effect(&effect);
    assert_eq!(
        paths(&report, Severity::Error),
        [
            "parameters[1].name",
            "parameters[2].name",
            "parameters[2].default"
        ]
    );
}

#[test]
fn reserved_expressions_and_non_finite_numbers_are_errors() {
    let mut effect = ParticleEffect::default();
    effect.initial.lifetime = ParticleValue::Expression {
        source: "age * 2".into(),
    };
    effect.initial.rotation = ParticleValue::constant(f32::INFINITY);
    effect.lifecycle.duration = Some(-1.0);
    let report = validate_effect(&effect);
    assert_eq!(
        paths(&report, Severity::Error),
        ["lifecycle.duration", "initial.lifetime", "initial.rotation"]
    );
}

#[test]
fn empty_curves_are_errors() {
    let effect = ParticleEffect {
        modifiers: vec![ModifierDesc::SizeOverLifetime(SizeModifier::new(
            ParticleValue::curve(Curve::from_pairs(Vec::<(f32, f32)>::new())),
        ))],
        ..Default::default()
    };
    let report = validate_effect(&effect);
    assert_eq!(paths(&report, Severity::Error), ["modifiers[0].size"]);
}

#[test]
fn clamped_and_ignored_values_are_warnings_with_document_paths() {
    let mut effect = ParticleEffect::default();
    effect.emission.rate_over_time = ParticleValue::constant(-3.0);
    let mut burst = Burst::repeating(0.0, 4, 3, 0.0);
    burst.probability = 1.5;
    effect.emission.bursts = vec![burst];
    effect.lifecycle.prewarm = true;
    effect.lifecycle.max_particles = 0;
    let noise = NoiseModifier {
        octaves: 12,
        ..Default::default()
    };
    let limit = LimitVelocityModifier {
        damping: 2.0,
        ..Default::default()
    };
    effect.modifiers = vec![
        ModifierDesc::Noise(noise),
        ModifierDesc::LimitVelocity(limit),
    ];
    effect.sub_emitters = vec![SubEmitterDesc::new(
        SubEmitterEventDesc::Death,
        Default::default(),
        0,
    )];
    let report = validate_effect(&effect);
    assert!(!report.has_errors(), "{:?}", report.diagnostics());
    assert_eq!(
        paths(&report, Severity::Warning),
        [
            "lifecycle.prewarm",
            "lifecycle.max_particles",
            "emission.rate_over_time",
            "emission.bursts[0].probability",
            "emission.bursts[0].interval",
            "modifiers[0].octaves",
            "modifiers[1].damping",
            "sub_emitters[0].count",
        ]
    );
}

#[test]
fn a_sprite_sheet_needs_cells() {
    let effect = ParticleEffect {
        modifiers: vec![ModifierDesc::TextureSheetAnimation(
            TextureSheetModifier::new(UVec2::new(0, 4)),
        )],
        ..Default::default()
    };
    let report = validate_effect(&effect);
    assert_eq!(paths(&report, Severity::Error), ["modifiers[0].grid"]);
}

#[test]
fn diagnostics_display_their_severity_and_path() {
    let mut effect = ParticleEffect::default();
    effect.lifecycle.duration = Some(0.0);
    let report = validate_effect(&effect);
    let text = report.errors().next().unwrap().to_string();
    assert!(
        text.starts_with("error at `lifecycle.duration`: "),
        "{text}"
    );
}
