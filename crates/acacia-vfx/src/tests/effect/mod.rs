use super::*;

use acacia_core::AssetId;
use glam::{UVec2, Vec3, Vec4};

use crate::curve::{Curve, Gradient};
use crate::events::CollisionMode;
use crate::parameters::ParameterValue;
use crate::sub_emitter::SubEmitterEvent;
use crate::value::{ParticleColor, ParticleValue, RandomMode};

fn decode(text: &str) -> Result<DecodedEffect, EffectDecodeError> {
    decode_effect(toml::from_str::<acacia_binary::Value>(text).expect("document parses"))
}

fn decode_v2(text: &str) -> ParticleEffect {
    let decoded = decode(text).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(decoded.source_schema, CURRENT_SCHEMA);
    assert!(decoded.warnings.is_empty(), "{:?}", decoded.warnings);
    decoded.effect
}

fn sample_effect() -> ParticleEffect {
    let mut effect = ParticleEffect {
        parameters: vec![
            ParameterDecl::new("intensity", ParameterValue::Float(2.0)),
            ParameterDecl::new("tint", ParameterValue::Color(Vec4::new(1.0, 0.5, 0.0, 1.0))),
        ],
        lifecycle: LifecycleConfig {
            duration: Some(2.0),
            looping: true,
            start_delay: ParticleValue::range(0.0, 0.5),
            prewarm: true,
            simulation_space: SimulationSpace::Local,
            max_particles: 500,
        },
        ..Default::default()
    };
    effect.emission.rate_over_time = ParticleValue::Binding {
        parameter: "intensity".into(),
        multiplier: 50.0,
    };
    effect.emission.rate_over_distance = ParticleValue::constant(4.0);
    let mut burst = Burst::repeating(0.25, 10, 3, 0.5);
    burst.probability = 0.75;
    effect.emission.bursts = vec![burst];
    effect.shape = EmitterShapeDesc::Cone {
        angle: std::f32::consts::FRAC_PI_6,
        radius: 0.5,
    };
    effect.shape_options.emit_from = EmitFrom::Shell;
    effect.shape_options.arc = std::f32::consts::PI;
    effect.shape_options.offset = Vec3::new(0.0, 1.0, 0.0);
    effect.shape_options.randomize_direction = 0.25;
    effect.initial.speed = ParticleValue::range(2.0, 5.0);
    effect.initial.lifetime = ParticleValue::RangeCurve {
        min: Curve::from_pairs([(0.0, 1.0f32), (1.0, 2.0)]),
        max: Curve::from_pairs([(0.0, 2.0f32), (1.0, 3.0)]),
        multiplier: 1.5,
        random: RandomMode::Uniform,
    };
    effect.initial.size = ParticleValue::Range {
        min: 0.5,
        max: 1.0,
        random: RandomMode::PerComponent,
    };
    effect.initial.color = ParticleColor::Binding {
        parameter: "tint".into(),
        intensity: 2.0,
    };
    let mut force = ForceModifier::new(ParticleValue::curve(Curve::from_pairs([
        (0.0, Vec3::X),
        (1.0, Vec3::ZERO),
    ])));
    force.space = SimulationSpace::Local;
    effect.modifiers = vec![
        ModifierDesc::Gravity(GravityModifier::new(Vec3::new(0.0, -9.81, 0.0))),
        ModifierDesc::ForceOverLifetime(force),
        ModifierDesc::LinearDrag(DragModifier::new(0.5)),
        ModifierDesc::SizeOverLifetime(SizeModifier::new(ParticleValue::curve(Curve::from_pairs(
            [(0.0, 0.1f32), (0.3, 0.5), (1.0, 0.2)],
        )))),
        ModifierDesc::ColorOverLifetime(ColorModifier::new(ParticleColor::gradient(
            Gradient::from_pairs([(0.0, Vec4::ONE), (1.0, Vec4::new(1.0, 1.0, 1.0, 0.0))]),
        ))),
        ModifierDesc::TextureSheetAnimation(TextureSheetModifier::new(UVec2::new(4, 4))),
    ];
    effect.render.mode = RenderMode::Trail;
    effect.render.blend = BlendMode::Additive;
    effect.render.sort = SortMode::YoungestFirst;
    effect.render.texture = AssetRef::new(AssetId::new());
    effect.render.mesh = MeshRef::new(AssetId::new());
    effect.render.trail.lifetime = 0.5;
    effect.collision.mode = CollisionMode::World;
    effect.collision.response = true;
    effect.collision.bounce = 0.4;
    effect.collision.layers = 0xFF;
    effect.events.death = true;
    effect.lod = Some(crate::lod::LodConfig {
        near: 20.0,
        far: 50.0,
        factor: 0.5,
    });
    effect.culling.simulate_off_screen = false;
    effect.sub_emitters = vec![
        SubEmitterDesc::new(
            SubEmitterEventDesc::Collision,
            AssetRef::new(AssetId::new()),
            4,
        ),
        SubEmitterDesc::new(SubEmitterEventDesc::Death, AssetRef::new(AssetId::new()), 1),
    ];
    effect
}

#[test]
fn the_default_effect_is_sane() {
    let effect = ParticleEffect::default();
    assert_eq!(effect.shape, EmitterShapeDesc::Point);
    assert_eq!(effect.render.mode, RenderMode::Billboard);
    assert_eq!(effect.render.sort, SortMode::None);
    assert!(effect.render.texture.is_nil());
    assert!(effect.modifiers.is_empty());
    assert!(effect.emission.bursts.is_empty());
    assert!(effect.sub_emitters.is_empty());
    assert!(effect.lifecycle.looping);
    assert_eq!(effect.lifecycle.duration, None);
    assert!(effect.validate().is_clean());
}

#[test]
fn sub_emitter_desc_defaults_to_one_particle_per_firing() {
    // An authored entry may omit `count`; a document that releases nothing
    // would be a silent authoring trap.
    let desc: SubEmitterDesc = toml::from_str(
        r#"
event = "Birth"
effect = "3f1a2b4c-5d6e-4f80-9123-456789abcdef"
"#,
    )
    .expect("sub-emitter entry parses without a count");
    assert_eq!(desc.count, 1);
    assert_eq!(desc.event, SubEmitterEventDesc::Birth);
    assert_eq!(SubEmitterEvent::from(desc.event), SubEmitterEvent::Birth);
    assert_eq!(SubEmitterDesc::default().count, 1);
}

#[test]
fn a_full_effect_round_trips_through_toml_json_and_binary() {
    let effect = sample_effect();

    let text = toml::to_string(&effect).expect("serialize to TOML");
    assert_eq!(decode_v2(&text), effect, "TOML:\n{text}");

    let json = serde_json::to_string(&effect).expect("serialize to JSON");
    let parsed: ParticleEffect = serde_json::from_str(&json).expect("deserialize from JSON");
    assert_eq!(parsed, effect);

    let bytes = acacia_binary::binary_value::encode(
        &acacia_binary::to_value(&effect).expect("effect encodes"),
    );
    let value = acacia_binary::binary_value::decode(&bytes).expect("binary decodes");
    assert_eq!(
        ParticleEffect::try_from(value).expect("binary effect"),
        effect
    );
}

#[test]
fn written_documents_lead_with_the_current_schema() {
    let text = toml::to_string(&ParticleEffect::default()).expect("serialize");
    assert!(text.starts_with("schema = 2\n"), "{text}");
    assert_eq!(decode_v2(&text), ParticleEffect::default());
}

#[test]
fn values_read_bare_numbers_and_tagged_tables() {
    let effect = decode_v2(
        r#"
type = "acacia.vfx.particleeffect"
schema = 2

[[parameters]]
name = "power"
default = { type = "Float", value = 3.0 }

[emission]
rate_over_time = { mode = "Binding", parameter = "power", multiplier = 10.0 }

[[emission.bursts]]
count = { mode = "Range", min = 10.0, max = 20.0 }
probability = 0.5

[initial]
lifetime = 0.8
speed = { mode = "Range", min = 1.0, max = 2.0, random = "PerComponent" }
color = [1.0, 0.0, 0.0, 1.0]

[[modifiers]]
type = "SizeOverLifetime"
size = { mode = "Curve", curve = { keys = [{ t = 0.0, value = 0.2 }, { t = 1.0, value = 0.8 }] } }
"#,
    );
    assert_eq!(effect.initial.lifetime, ParticleValue::Constant(0.8));
    assert_eq!(
        effect.initial.speed,
        ParticleValue::Range {
            min: 1.0,
            max: 2.0,
            random: RandomMode::PerComponent,
        }
    );
    assert_eq!(
        effect.initial.color,
        ParticleColor::Constant(Vec4::new(1.0, 0.0, 0.0, 1.0))
    );
    assert_eq!(
        effect.emission.rate_over_time,
        ParticleValue::Binding {
            parameter: "power".into(),
            multiplier: 10.0,
        }
    );
    let burst = &effect.emission.bursts[0];
    assert_eq!(burst.time, 0.0);
    assert_eq!(burst.cycles, 1, "a burst fires once unless told otherwise");
    assert_eq!(burst.probability, 0.5);
    assert!(matches!(
        &effect.modifiers[0],
        ModifierDesc::SizeOverLifetime(size) if matches!(size.size, ParticleValue::Curve { multiplier, .. } if multiplier == 1.0)
    ));
    assert!(effect.validate().is_clean(), "{:?}", effect.validate());
}

#[test]
fn schema_2_rejects_unknown_keys_at_every_level() {
    let cases = [
        "schema = 2\nspawn_rate = 1.0\n",
        "schema = 2\n[lifecycle]\nloop = true\n",
        "schema = 2\n[[modifiers]]\ntype = \"Gravity\"\nstrength = 1.0\n",
        "schema = 2\n[initial]\nspeed = { mode = \"Range\", min = 1.0, max = 2.0, seed = 3 }\n",
        "schema = 2\n[collision]\nmode = \"World\"\nbounciness = 1.0\n",
        "schema = 2\n[render.trail]\nlength = 1.0\n",
    ];
    for case in cases {
        match decode(case) {
            Err(EffectDecodeError::Malformed { schema: 2, .. }) => {}
            other => panic!("{case:?} must be refused, got {other:?}"),
        }
    }
}

#[test]
fn unsupported_schemas_are_refused() {
    assert_eq!(
        decode("schema = 3\n"),
        Err(EffectDecodeError::UnsupportedSchema { found: 3 })
    );
    assert!(matches!(
        decode("schema = 1\n"),
        Err(EffectDecodeError::Malformed { .. })
    ));
    assert!(matches!(
        decode("schema = \"2\"\n"),
        Err(EffectDecodeError::InvalidSchema(_))
    ));
    assert_eq!(
        decode_effect(acacia_binary::Value::Integer(2)),
        Err(EffectDecodeError::NotATable)
    );
}

/// The upgraded effect as a current-schema JSON document, preceded by every
/// warning the upgrade reported.
fn migration_report(text: &str) -> String {
    let decoded = decode(text).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(decoded.source_schema, 1);
    let mut report = String::new();
    for warning in &decoded.warnings {
        report.push_str("warning: ");
        report.push_str(warning);
        report.push('\n');
    }
    report.push('\n');
    report.push_str(&serde_json::to_string_pretty(&decoded.effect).expect("serialize"));
    report.push('\n');
    // Whatever the upgrade produced reads back as the same current document.
    let text = toml::to_string(&decoded.effect).expect("serialize");
    assert_eq!(decode_v2(&text), decoded.effect);
    report
}

#[test]
fn v1_sparks_upgrade() {
    insta::assert_snapshot!(migration_report(include_str!("v1/sparks.toml")));
}

#[test]
fn v1_minimal_upgrade() {
    insta::assert_snapshot!(migration_report(include_str!("v1/minimal.toml")));
}

#[test]
fn v1_repeating_bursts_count_every_fire() {
    let effect = decode(include_str!("v1/sparks.toml")).unwrap().effect;
    let bursts = &effect.emission.bursts;
    // `cycles = 2` meant two *extra* fires.
    assert_eq!(bursts[0].cycles, 3);
    assert_eq!(bursts[0].interval, 0.5);
    // Without a positive interval every repeat landed on the first fire.
    assert_eq!(bursts[1].cycles, 1);
}

#[test]
fn v1_collision_turns_world_queries_on_only_when_something_reads_them() {
    let sparks = decode(include_str!("v1/sparks.toml")).unwrap().effect;
    assert_eq!(
        sparks.collision.mode,
        CollisionMode::World,
        "collision events"
    );
    let minimal = decode(include_str!("v1/minimal.toml")).unwrap().effect;
    assert_eq!(minimal.collision.mode, CollisionMode::None);
    assert!(!minimal.collision.response);
    assert_eq!(minimal.collision.layers, u32::MAX);

    let responds = decode(
        "spawn_rate = 1.0\nspeed_range = [1.0, 1.0]\nlifetime_range = [1.0, 1.0]\nmax_particles = 8\n[collision]\nresponse = true\n",
    )
    .unwrap()
    .effect;
    assert_eq!(responds.collision.mode, CollisionMode::World);
    assert!(responds.collision.response);
}

#[test]
fn v1_trails_keep_their_taper() {
    let base = "spawn_rate = 1.0\nspeed_range = [1.0, 1.0]\nlifetime_range = [1.0, 1.0]\nmax_particles = 8\n";
    let trail = decode(&format!("{base}render_mode = \"Trail\"\n"))
        .unwrap()
        .effect;
    let width = &trail.render.trail.width;
    assert_ne!(width, &TrailConfig::default().width, "{width:?}");
    let ParticleValue::Curve { curve, .. } = width else {
        panic!("a v1 trail tapers along a curve: {width:?}");
    };
    assert_eq!(curve.sample(0.0), 1.0);
    assert_eq!(curve.sample(1.0), 0.0);
    // Every other v1 render mode keeps the default trail settings.
    let plain = decode(base).unwrap().effect;
    assert_eq!(plain.render.trail, TrailConfig::default());
}

#[test]
fn v1_documents_missing_a_required_key_are_malformed() {
    assert!(matches!(
        decode("spawn_rate = 1.0\n"),
        Err(EffectDecodeError::Malformed { schema: 1, .. })
    ));
}
