use super::*;
use crate::parameters::{ParameterDecl, ParameterValue};

use acacia_core::{AssetId, Vector2Int, Vector3, Vector4};

use crate::events::CollisionMode;
use crate::sub_emitter::SubEmitterEvent;
use crate::value::color::ParticleColor;
use crate::value::{ParticleValue, RandomMode};
use acacia_curve::Curve;

fn decode(text: &str) -> Result<ParticleEffect, EffectDecodeError> {
    decode_effect(toml::from_str::<acacia_binary::Value>(text).expect("document parses"))
}

fn decode_ok(text: &str) -> ParticleEffect {
    decode(text).unwrap_or_else(|error| panic!("{error}"))
}

fn sample_effect() -> ParticleEffect {
    let mut effect = ParticleEffect {
        parameters: vec![
            ParameterDecl::new("intensity", ParameterValue::Float(2.0)),
            ParameterDecl::new("tint", ParameterValue::Color(Vector4::new(1.0, 0.5, 0.0, 1.0))),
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
    effect.shape_options.offset = Vector3::new(0.0, 1.0, 0.0);
    effect.shape_options.randomize_direction = 0.25;
    effect.initial.speed = ParticleValue::range(2.0, 5.0);
    effect.initial.lifetime = ParticleValue::RangeCurve {
        min: Curve::from_pairs([(0.0, 1.0f32), (1.0, 2.0)]).unwrap(),
        max: Curve::from_pairs([(0.0, 2.0f32), (1.0, 3.0)]).unwrap(),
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
    let mut force = ForceModifier::new(ParticleValue::curve(
        Curve::from_pairs([(0.0, Vector3::UNIT_X), (1.0, Vector3::ZERO)]).unwrap(),
    ));
    force.space = SimulationSpace::Local;
    effect.modifiers = vec![
        ModifierDesc::Gravity(GravityModifier::new(Vector3::new(0.0, -9.81, 0.0))),
        ModifierDesc::ForceOverLifetime(force),
        ModifierDesc::LinearDrag(DragModifier::new(0.5)),
        ModifierDesc::SizeOverLifetime(SizeModifier::new(ParticleValue::curve(
            Curve::from_pairs([(0.0, 0.1f32), (0.3, 0.5), (1.0, 0.2)]).unwrap(),
        ))),
        ModifierDesc::ColorOverLifetime(ColorModifier::new(ParticleColor::gradient(
            Curve::from_pairs([(0.0, Vector4::ONE), (1.0, Vector4::new(1.0, 1.0, 1.0, 0.0))]).unwrap(),
        ))),
        ModifierDesc::TextureSheetAnimation(TextureSheetModifier::new(Vector2Int::new(4, 4))),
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
        SubEmitterDesc::new(SubEmitterEventDesc::Collision, AssetRef::new(AssetId::new()), 4),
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
fn a_sprite_sheet_without_a_grid_is_one_cell_played_once() {
    // An authored sheet may omit its grid: the whole texture is one cell.
    let effect = decode_ok(&format!(
        "schema = {CURRENT_SCHEMA}\n[[modifiers]]\ntype = \"TextureSheetAnimation\"\n"
    ));
    let [ModifierDesc::TextureSheetAnimation(sheet)] = effect.modifiers.as_slice() else {
        panic!("one sheet modifier: {:?}", effect.modifiers);
    };
    assert_eq!(sheet.grid, Vector2Int::ONE);
    assert_eq!(sheet.cycles, 1);
    assert_eq!(*sheet, TextureSheetModifier::default());
    assert!(effect.validate().is_clean(), "{:?}", effect.validate());
}

#[test]
fn a_full_effect_round_trips_through_toml_json_and_binary() {
    let effect = sample_effect();

    let text = toml::to_string(&effect).expect("serialize to TOML");
    assert_eq!(decode_ok(&text), effect, "TOML:\n{text}");

    let json = serde_json::to_string(&effect).expect("serialize to JSON");
    let parsed: ParticleEffect = serde_json::from_str(&json).expect("deserialize from JSON");
    assert_eq!(parsed, effect);

    let bytes =
        acacia_binary::binary_value::encode(&acacia_binary::to_value(&effect).expect("effect encodes")).unwrap();
    let value = acacia_binary::binary_value::decode(&bytes).expect("binary decodes");
    assert_eq!(decode_effect(value).expect("binary effect"), effect);
}

#[test]
fn written_documents_lead_with_the_current_schema() {
    let text = toml::to_string(&ParticleEffect::default()).expect("serialize");
    assert!(text.starts_with(&format!("schema = {CURRENT_SCHEMA}\n")), "{text}");
    assert_eq!(decode_ok(&text), ParticleEffect::default());
}

#[test]
fn values_read_bare_numbers_and_tagged_tables() {
    let body = r#"
type = "acacia.vfx.particleeffect"

[[parameters]]
name = "power"
default = { float = 3.0 }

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
size = { mode = "Curve", curve = { keys = [{ time = 0.0, value = 0.2 }, { time = 1.0, value = 0.8 }] } }
"#;
    let effect = decode_ok(&format!("schema = {CURRENT_SCHEMA}\n{body}"));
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
        ParticleColor::Constant(Vector4::new(1.0, 0.0, 0.0, 1.0))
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
fn documents_reject_unknown_keys_at_every_level() {
    let cases = [
        "spawn_rate = 1.0\n",
        "[lifecycle]\nloop = true\n",
        "[[modifiers]]\ntype = \"Gravity\"\nstrength = 1.0\n",
        "[initial]\nspeed = { mode = \"Range\", min = 1.0, max = 2.0, seed = 3 }\n",
        "[collision]\nmode = \"World\"\nbounciness = 1.0\n",
        "[render.trail]\nlength = 1.0\n",
    ];
    for case in cases {
        match decode(&format!("schema = {CURRENT_SCHEMA}\n{case}")) {
            Err(EffectDecodeError::Malformed {
                schema: CURRENT_SCHEMA, ..
            }) => {}
            other => panic!("{case:?} must be refused, got {other:?}"),
        }
    }
}

#[test]
fn unsupported_schemas_are_refused() {
    assert_eq!(
        decode_ok(&format!("schema = {CURRENT_SCHEMA}\n")),
        ParticleEffect::default()
    );
    let unsupported = CURRENT_SCHEMA + 1;
    assert_eq!(
        decode(&format!("schema = {unsupported}\n")),
        Err(EffectDecodeError::UnsupportedSchema {
            found: i64::from(unsupported)
        })
    );
    assert!(matches!(
        decode(&format!("schema = \"{CURRENT_SCHEMA}\"\n")),
        Err(EffectDecodeError::InvalidSchema(_))
    ));
    assert_eq!(
        decode_effect(acacia_binary::Value::Integer(1)),
        Err(EffectDecodeError::NotATable)
    );
}

#[test]
fn a_document_without_a_schema_is_refused_naming_the_key() {
    let error = decode("[lifecycle]\nmax_particles = 8\n").expect_err("schema is required");
    assert!(
        matches!(
            error,
            EffectDecodeError::Malformed {
                schema: CURRENT_SCHEMA,
                ..
            }
        ),
        "{error:?}"
    );
    assert!(error.to_string().contains("`schema`"), "{error}");
}
