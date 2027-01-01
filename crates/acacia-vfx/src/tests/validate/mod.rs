use crate::parameters::{ParameterDecl, ParameterValue};
use acacia_core::{Vector2Int, Vector3, Vector4};
use acacia_curve::Curve;

use crate::effect::{
    Burst, ColorModifier, EmitterShapeDesc, LimitVelocityModifier, NoiseModifier, SizeModifier, SubEmitterDesc,
    SubEmitterEventDesc, TextureSheetModifier,
};
use crate::emitter::ParticleBackend;
use crate::events::ParticleDimension;

use super::capability::{ValidationTarget, validate_effect_for};
use super::*;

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
        parameters: vec![ParameterDecl::new("tint", ParameterValue::Color(Vector4::ONE))],
        ..Default::default()
    };
    effect.initial.speed = ParticleValue::binding("missing");
    effect.initial.size = ParticleValue::binding("tint");
    effect.initial.color = ParticleColor::Binding {
        parameter: "tint".into(),
        intensity: 1.0,
    };
    let report = validate_effect(&effect);
    assert_eq!(paths(&report, Severity::Error), ["initial.speed", "initial.size"]);
    let message = &report.errors().next().unwrap().message;
    assert!(message.contains("undeclared parameter `missing`"), "{message}");
}

#[test]
fn a_color_binding_must_name_a_declared_color_parameter() {
    let mut effect = ParticleEffect {
        parameters: vec![ParameterDecl::new("power", ParameterValue::Float(2.0))],
        ..Default::default()
    };
    effect.initial.color = ParticleColor::Binding {
        parameter: "missing".into(),
        intensity: 1.0,
    };
    effect.modifiers = vec![ModifierDesc::ColorOverLifetime(ColorModifier::new(
        ParticleColor::Binding {
            parameter: "power".into(),
            intensity: 1.0,
        },
    ))];
    let report = validate_effect(&effect);
    assert_eq!(paths(&report, Severity::Error), ["initial.color", "modifiers[0].color"]);
    let messages: Vec<&str> = report.errors().map(|error| error.message.as_str()).collect();
    assert!(messages[0].contains("undeclared parameter `missing`"), "{messages:?}");
    assert!(
        messages[1].contains("cannot drive a value with 4 component(s)"),
        "{messages:?}"
    );
}

#[test]
fn only_negative_shape_extents_are_mirrored() {
    let shapes = |extent: f32| {
        [
            EmitterShapeDesc::Sphere { radius: extent },
            EmitterShapeDesc::Hemisphere { radius: extent },
            EmitterShapeDesc::Circle { radius: extent },
            EmitterShapeDesc::Cone {
                angle: 0.5,
                radius: extent,
            },
            EmitterShapeDesc::Edge { length: extent },
            EmitterShapeDesc::Box {
                half_extents: Vector3::new(1.0, extent, 1.0),
            },
            EmitterShapeDesc::Rectangle {
                half_extents: acacia_core::Vector2::new(extent, 1.0),
            },
        ]
    };
    for (zero, negative) in shapes(0.0).into_iter().zip(shapes(-0.5)) {
        let flat = validate_effect(&ParticleEffect {
            shape: zero.clone(),
            ..Default::default()
        });
        assert!(flat.is_clean(), "{zero:?}: {:?}", flat.diagnostics());
        let mirrored = validate_effect(&ParticleEffect {
            shape: negative.clone(),
            ..Default::default()
        });
        assert!(!mirrored.has_errors(), "{negative:?}: {:?}", mirrored.diagnostics());
        assert_eq!(paths(&mirrored, Severity::Warning), ["shape"], "{negative:?}");
    }
}

#[test]
fn non_finite_shape_numbers_are_errors() {
    for shape in [
        EmitterShapeDesc::Sphere { radius: f32::NAN },
        EmitterShapeDesc::Hemisphere { radius: f32::INFINITY },
        EmitterShapeDesc::Circle { radius: f32::NAN },
        EmitterShapeDesc::Cone {
            angle: f32::NAN,
            radius: 1.0,
        },
        EmitterShapeDesc::Cone {
            angle: 0.5,
            radius: f32::NEG_INFINITY,
        },
        EmitterShapeDesc::Edge { length: f32::NAN },
        EmitterShapeDesc::Box {
            half_extents: Vector3::new(1.0, 1.0, f32::NAN),
        },
        EmitterShapeDesc::Rectangle {
            half_extents: acacia_core::Vector2::new(f32::INFINITY, 1.0),
        },
    ] {
        let report = validate_effect(&ParticleEffect {
            shape: shape.clone(),
            ..Default::default()
        });
        assert_eq!(paths(&report, Severity::Error), ["shape"], "{shape:?}");
    }
}

#[test]
fn parameter_declarations_need_unique_names_and_finite_defaults() {
    let effect = ParticleEffect {
        parameters: vec![
            ParameterDecl::new("a", ParameterValue::Float(1.0)),
            ParameterDecl::new("a", ParameterValue::Float(2.0)),
            ParameterDecl::new("", ParameterValue::Vector3(Vector3::new(f32::NAN, 0.0, 0.0))),
        ],
        ..Default::default()
    };
    let report = validate_effect(&effect);
    assert_eq!(
        paths(&report, Severity::Error),
        ["parameters[1].name", "parameters[2].name", "parameters[2].default"]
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
        modifiers: vec![ModifierDesc::SizeOverLifetime(SizeModifier::new(ParticleValue::curve(
            Curve::from_pairs(Vec::<(f32, f32)>::new()).unwrap(),
        )))],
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
    effect.modifiers = vec![ModifierDesc::Noise(noise), ModifierDesc::LimitVelocity(limit)];
    effect.sub_emitters = vec![SubEmitterDesc::new(SubEmitterEventDesc::Death, Default::default(), 0)];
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
        modifiers: vec![ModifierDesc::TextureSheetAnimation(TextureSheetModifier::new(
            Vector2Int::new(0, 4),
        ))],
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
    assert!(text.starts_with("error at `lifecycle.duration`: "), "{text}");
}

const TARGETS: [ValidationTarget; 4] = [
    ValidationTarget::new(ParticleBackend::Cpu, ParticleDimension::D2),
    ValidationTarget::new(ParticleBackend::Cpu, ParticleDimension::D3),
    ValidationTarget::new(ParticleBackend::Gpu, ParticleDimension::D2),
    ValidationTarget::new(ParticleBackend::Gpu, ParticleDimension::D3),
];

fn messages(report: &EffectReport) -> Vec<String> {
    report
        .errors()
        .map(|diagnostic| format!("{}: {}", diagnostic.path, diagnostic.message))
        .collect()
}

#[test]
fn every_backend_runs_the_shared_core_in_both_dimensions() {
    let mut effect = ParticleEffect::default();
    effect.shape = crate::effect::EmitterShapeDesc::Circle { radius: 1.0 };
    effect.modifiers = vec![ModifierDesc::Noise(NoiseModifier::default())];
    for target in TARGETS {
        let report = validate_effect_for(&effect, target);
        assert!(report.is_clean(), "{target:?}: {:?}", report.diagnostics());
    }
}

#[test]
fn depth_collision_runs_on_3d_gpu_emitters_only() {
    let mut effect = ParticleEffect::default();
    effect.collision.mode = crate::events::CollisionMode::Depth;
    let [cpu_2d, cpu_3d, gpu_2d, gpu_3d] = TARGETS.map(|target| {
        let report = validate_effect_for(&effect, target);
        messages(&report)
    });
    assert!(gpu_3d.is_empty(), "{gpu_3d:?}");
    assert_eq!(
        gpu_2d,
        ["collision.mode: depth-buffer collision runs on 3D emitters only"]
    );
    for errors in [cpu_2d, cpu_3d] {
        assert_eq!(
            errors,
            ["collision.mode: depth-buffer collision runs on the GPU backend only"]
        );
    }
}

#[test]
fn script_events_and_world_collision_run_on_the_cpu_in_both_dimensions() {
    let mut effect = ParticleEffect::default();
    effect.collision.mode = crate::events::CollisionMode::World;
    effect.events.death = true;
    for target in TARGETS {
        let errors = messages(&validate_effect_for(&effect, target));
        if target.backend == ParticleBackend::Cpu {
            assert!(errors.is_empty(), "{target:?}: {errors:?}");
        } else {
            assert_eq!(
                errors,
                [
                    "collision.mode: world collision (physics queries whose hits name the collider) runs on the CPU backend only",
                    "events.death: death events for game code runs on the CPU backend only",
                ],
                "{target:?}"
            );
        }
    }
}

#[test]
fn gpu_validation_rejects_programs_over_kernel_limits() {
    let effect = ParticleEffect {
        modifiers: (0..=crate::gpu::program::MAX_OPS)
            .map(|_| ModifierDesc::Gravity(crate::effect::GravityModifier::new(-Vector3::UNIT_Y)))
            .collect(),
        ..Default::default()
    };
    let cpu_report = validate_effect_for(
        &effect,
        ValidationTarget::new(ParticleBackend::Cpu, ParticleDimension::D3),
    );
    assert!(!cpu_report.has_errors(), "{cpu_report:?}");
    let gpu_report = validate_effect_for(
        &effect,
        ValidationTarget::new(ParticleBackend::Gpu, ParticleDimension::D3),
    );
    assert_eq!(paths(&gpu_report, Severity::Error), ["modifiers"]);
}
