use crate::parameters::{ParameterDecl, ParameterValue};
use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Vector2, Vector2Int, Vector3};
use acacia_curve::Curve;

use crate::random::{ParticleRandom, channel, particle_seed};
use crate::value::color::ParticleColor;
use crate::value::{ParticleValue, RandomMode};

use super::lut::LutAtlas;
use super::ops::{Op, sheet_frame};
use super::shape::CompiledShape;
use super::values::{CompiledValue, EvalContext};
use super::*;

use crate::effect::{
    Burst, ColorModifier, DragModifier, GravityModifier, InheritVelocityModifier, InitialValues, ModifierDesc,
    ParticleEffect, RenderMode, SizeModifier, TextureSheetModifier,
};

fn eval_ctx<'a>(effect: &'a CompiledEffect, parameters: &'a [Vector4]) -> EvalContext<'a> {
    EvalContext {
        luts: &effect.luts,
        parameters,
    }
}

#[test]
fn lut_rows_hit_curve_endpoints_and_interpolate_between_taps() {
    let mut luts = LutAtlas::default();
    let row = luts.add_curve(&Curve::from_pairs([(0.0, 0.0f32), (1.0, 2.0)]).unwrap());
    assert_eq!(luts.sample(row, 0.0).x, 0.0);
    assert_eq!(luts.sample(row, 1.0).x, 2.0);
    assert!((luts.sample(row, 0.5).x - 1.0).abs() < 1e-5);
    // Out-of-range and non-finite inputs clamp instead of reading past the row.
    assert_eq!(luts.sample(row, 7.0).x, 2.0);
    assert_eq!(luts.sample(row, f32::NAN).x, 0.0);
    assert_eq!(luts.sample(row + 1, 0.5), Vector4::ZERO, "a missing row reads zero");
    assert_eq!(luts.max_abs(row, 1), 2.0);
}

#[test]
fn range_values_are_a_pure_function_of_the_particle_seed() {
    let mut luts = LutAtlas::default();
    let value = CompiledValue::compile(&ParticleValue::range(2.0f32, 4.0), &mut luts, &[], 0.0);
    let ctx = EvalContext {
        luts: &luts,
        parameters: &[],
    };
    for index in 0..64 {
        let random = ParticleRandom::new(particle_seed(7, index));
        let a = value.eval(0.0, random, channel::SPEED, ctx);
        let b = value.eval(0.9, random, channel::SPEED, ctx);
        assert_eq!(a, b, "a range does not depend on x");
        assert!((2.0..4.0).contains(&a), "{a}");
    }
    let first = value.eval(0.0, ParticleRandom::new(particle_seed(7, 0)), channel::SPEED, ctx);
    let other = value.eval(0.0, ParticleRandom::new(particle_seed(7, 1)), channel::SPEED, ctx);
    assert_ne!(first, other, "different particles draw different values");
}

#[test]
fn per_component_ranges_draw_each_component_independently() {
    let mut luts = LutAtlas::default();
    let value = CompiledValue::compile(
        &ParticleValue::Range {
            min: Vector3::ZERO,
            max: Vector3::ONE,
            random: RandomMode::PerComponent,
        },
        &mut luts,
        &[],
        Vector3::ZERO,
    );
    let ctx = EvalContext {
        luts: &luts,
        parameters: &[],
    };
    let v = value.eval(0.0, ParticleRandom::new(99), 0x10, ctx);
    assert!(v.x != v.y || v.y != v.z, "{v}");

    let uniform = CompiledValue::compile(
        &ParticleValue::range(Vector3::ZERO, Vector3::ONE),
        &mut luts,
        &[],
        Vector3::ZERO,
    );
    let ctx = EvalContext {
        luts: &luts,
        parameters: &[],
    };
    let v = uniform.eval(0.0, ParticleRandom::new(99), 0x10, ctx);
    assert!(v.x == v.y && v.y == v.z, "{v}");
}

#[test]
fn bindings_read_their_parameter_slot_scaled_by_the_multiplier() {
    let effect = ParticleEffect {
        parameters: vec![
            ParameterDecl::new("unused", ParameterValue::Bool(true)),
            ParameterDecl::new("speed", ParameterValue::Float(3.0)),
        ],
        initial: InitialValues {
            speed: ParticleValue::Binding {
                parameter: "speed".into(),
                multiplier: 2.0,
            },
            ..InitialValues::default()
        },
        ..ParticleEffect::default()
    };
    let compiled = CompiledEffect::compile(&effect);
    assert!(compiled.report.is_clean(), "{:?}", compiled.report);
    assert_eq!(
        compiled.default_parameters,
        vec![Vector4::new(1.0, 0.0, 0.0, 0.0), Vector4::new(3.0, 0.0, 0.0, 0.0)]
    );
    let random = ParticleRandom::new(1);
    let defaults = compiled.default_parameters.clone();
    let speed = compiled
        .initial
        .speed
        .eval(0.0, random, channel::SPEED, eval_ctx(&compiled, &defaults));
    assert_eq!(speed, 6.0);
    let overridden = [Vector4::ZERO, Vector4::new(5.0, 0.0, 0.0, 0.0)];
    let speed = compiled
        .initial
        .speed
        .eval(0.0, random, channel::SPEED, eval_ctx(&compiled, &overridden));
    assert_eq!(speed, 10.0);
}

#[test]
fn a_binding_to_an_undeclared_parameter_reports_an_error_and_uses_the_default() {
    let effect = ParticleEffect {
        initial: InitialValues {
            size: ParticleValue::binding("missing"),
            ..InitialValues::default()
        },
        ..ParticleEffect::default()
    };
    let compiled = CompiledEffect::compile(&effect);
    assert!(compiled.report.has_errors());
    assert_eq!(compiled.initial.size, CompiledValue::Constant(1.0));
}

#[test]
fn the_layout_carries_only_the_lanes_the_effect_uses() {
    let plain = CompiledEffect::compile(&ParticleEffect::default());
    assert_eq!(plain.layout, BufferLayout::default());

    let mut effect = ParticleEffect::default();
    effect.initial.color = ParticleColor::constant(Vector4::new(1.0, 0.0, 0.0, 1.0));
    effect.initial.angular_velocity = ParticleValue::constant(1.0);
    effect.modifiers = vec![
        ModifierDesc::SizeOverLifetime(SizeModifier::new(0.5)),
        ModifierDesc::TextureSheetAnimation(TextureSheetModifier::new(Vector2Int::new(2, 2))),
    ];
    effect.render.mode = RenderMode::Trail;
    let layout = CompiledEffect::compile(&effect).layout;
    assert_eq!(
        layout,
        BufferLayout {
            color: true,
            size: true,
            rotation: true,
            angular_velocity: true,
            frame: true,
            trail: true,
        }
    );
}

#[test]
fn ops_keep_authored_order_and_their_authored_channel() {
    let effect = ParticleEffect {
        modifiers: vec![
            ModifierDesc::LinearDrag(DragModifier::new(0.5)),
            ModifierDesc::InheritVelocity(InheritVelocityModifier::default()),
            ModifierDesc::Gravity(GravityModifier::new(-Vector3::UNIT_Y)),
            ModifierDesc::ColorOverLifetime(ColorModifier::new(ParticleColor::constant(Vector4::ONE))),
        ],
        ..ParticleEffect::default()
    };
    let compiled = CompiledEffect::compile(&effect);
    let ops = &compiled.ops.ops;
    assert_eq!(ops.len(), 3, "initial-mode inheritance runs at spawn only");
    assert!(matches!(ops[0].op, Op::Drag { .. }));
    assert_eq!(ops[0].channel, channel::modifier(0));
    assert!(matches!(ops[1].op, Op::Gravity { .. }));
    assert_eq!(ops[1].channel, channel::modifier(2));
    assert!(matches!(ops[2].op, Op::Color { .. }));
    assert_eq!(compiled.ops.inherit_initial.len(), 1);
    assert_eq!(compiled.ops.inherit_initial[0].1, channel::modifier(1));
}

#[test]
fn prewarm_needs_a_looping_emitter_with_a_finite_cycle() {
    let mut effect = ParticleEffect::default();
    effect.lifecycle.prewarm = true;
    effect.lifecycle.duration = None;
    assert!(!CompiledEffect::compile(&effect).lifecycle.prewarm);
    effect.lifecycle.duration = Some(2.0);
    effect.lifecycle.looping = false;
    assert!(!CompiledEffect::compile(&effect).lifecycle.prewarm);
    effect.lifecycle.looping = true;
    assert!(CompiledEffect::compile(&effect).lifecycle.prewarm);
}

#[test]
fn bursts_sanitize_their_timing_and_probability() {
    let mut effect = ParticleEffect::default();
    let mut burst = Burst::once(-1.0, 5);
    burst.probability = 3.0;
    burst.interval = f32::NAN;
    effect.emission.bursts = vec![burst];
    let compiled = CompiledEffect::compile(&effect);
    let burst = &compiled.bursts[0];
    assert_eq!(burst.time, 0.0);
    assert_eq!(burst.interval, 0.0);
    assert_eq!(burst.probability, 1.0);
    assert_eq!(burst.count, CompiledValue::Constant(5.0));
}

#[test]
fn world_queries_need_world_mode_and_something_that_reads_the_hits() {
    let mut effect = ParticleEffect::default();
    effect.collision.response = true;
    assert!(!CompiledEffect::compile(&effect).queries_world(), "mode None");
    effect.collision.mode = CollisionMode::World;
    assert!(CompiledEffect::compile(&effect).queries_world());
    effect.collision.response = false;
    assert!(!CompiledEffect::compile(&effect).queries_world(), "nothing reads hits");
    effect.events.collision = true;
    assert!(CompiledEffect::compile(&effect).queries_world());
    effect.collision.mode = CollisionMode::Depth;
    assert!(!CompiledEffect::compile(&effect).queries_world(), "depth is GPU-only");
}

#[test]
fn cycle_progress_clamps_and_is_zero_for_an_endless_effect() {
    let mut effect = ParticleEffect::default();
    effect.lifecycle.duration = Some(4.0);
    let compiled = CompiledEffect::compile(&effect);
    assert_eq!(compiled.cycle_progress(1.0), 0.25);
    assert_eq!(compiled.cycle_progress(9.0), 1.0);
    effect.lifecycle.duration = None;
    assert_eq!(CompiledEffect::compile(&effect).cycle_progress(9.0), 0.0);
}

#[test]
fn max_lifetime_bounds_every_drawn_lifetime() {
    let mut effect = ParticleEffect::default();
    effect.initial.lifetime = ParticleValue::range(0.5, 3.0);
    assert_eq!(CompiledEffect::compile(&effect).max_lifetime, Some(3.0));
    effect.initial.lifetime = ParticleValue::binding("life");
    effect.parameters = vec![ParameterDecl::new("life", ParameterValue::Float(1.0))];
    assert_eq!(CompiledEffect::compile(&effect).max_lifetime, None);
}

#[test]
fn the_cache_reuses_a_compiled_effect_until_its_asset_is_replaced() {
    let mut cache = CompiledEffectCache::default();
    let id = AssetId::new();
    let first = Arc::new(ParticleEffect::default());
    let a = cache.get(id, &first);
    let b = cache.get(id, &first);
    assert!(Arc::ptr_eq(&a, &b), "same asset revision, same compile");

    let mut edited = ParticleEffect::default();
    edited.lifecycle.max_particles = 7;
    let second = Arc::new(edited);
    let c = cache.get(id, &second);
    assert!(!Arc::ptr_eq(&a, &c), "a reload recompiles");
    assert_eq!(c.lifecycle.max_particles, 7);

    drop(first);
    drop(second);
    cache.prune();
    assert!(cache.entries.is_empty(), "unloaded assets are pruned");
}

#[test]
fn sheet_frames_wrap_inside_the_cycles_and_snap_only_at_the_end() {
    assert_eq!(sheet_frame(0.0, 1, 4), 0);
    assert_eq!(sheet_frame(0.99, 1, 4), 3);
    assert_eq!(sheet_frame(1.0, 1, 4), 3);
    // Two cycles: halfway through wraps back to the first cell.
    assert_eq!(sheet_frame(0.5, 2, 4), 0);
    assert_eq!(sheet_frame(0.49, 2, 4), 3);
    assert_eq!(sheet_frame(f32::NAN, 2, 4), 0);
    assert_eq!(sheet_frame(0.5, 0, 0), 0, "degenerate sheets read cell zero");
}

#[test]
fn shape_options_compile_into_a_plain_or_placed_shape() {
    let plain = CompiledEffect::compile(&ParticleEffect::default());
    assert!(plain.shape.is_plain());
    let mut effect = ParticleEffect::default();
    effect.shape_options.offset = Vector3::UNIT_X;
    assert!(!CompiledEffect::compile(&effect).shape.is_plain());
    let mut effect = ParticleEffect::default();
    effect.shape_options.arc = std::f32::consts::PI;
    let compiled = CompiledEffect::compile(&effect);
    assert!(!compiled.shape.is_plain());
    assert_eq!(compiled.shape.arc, std::f32::consts::PI);
}

#[test]
fn compiled_color_evaluates_every_mode() {
    use super::values::CompiledColor;
    use crate::parameters::ParameterDecl;

    let mut luts = LutAtlas::default();
    let params = [ParameterDecl::new(
        "tint",
        ParameterValue::Color(Vector4::new(0.25, 0.5, 0.75, 0.8)),
    )];
    let param_values = [Vector4::new(0.25, 0.5, 0.75, 0.8)];
    let random = ParticleRandom::new(particle_seed(12, 3));

    let constant = CompiledColor::compile(
        &ParticleColor::constant(Vector4::new(1.0, 0.5, 0.25, 1.0)),
        &mut luts,
        &params,
        Vector4::ZERO,
    );
    let range = CompiledColor::compile(
        &ParticleColor::Range {
            min: Vector4::new(0.2, 0.4, 0.6, 1.0),
            max: Vector4::new(0.8, 0.6, 1.0, 1.0),
            random: RandomMode::Uniform,
        },
        &mut luts,
        &params,
        Vector4::ZERO,
    );
    let gradient = CompiledColor::compile(
        &ParticleColor::gradient(
            Curve::from_pairs([
                (0.0, Vector4::new(0.2, 0.0, 0.0, 1.0)),
                (1.0, Vector4::new(0.0, 0.8, 0.0, 1.0)),
            ])
            .unwrap(),
        ),
        &mut luts,
        &params,
        Vector4::ZERO,
    );
    let two_gradients = CompiledColor::compile(
        &ParticleColor::TwoGradients {
            min: Curve::constant(Vector4::new(0.2, 0.2, 0.2, 1.0)).unwrap(),
            max: Curve::constant(Vector4::new(0.8, 0.8, 0.8, 1.0)).unwrap(),
        },
        &mut luts,
        &params,
        Vector4::ZERO,
    );
    let random_color = CompiledColor::compile(
        &ParticleColor::RandomColor {
            gradient: Curve::from_pairs([
                (0.0, Vector4::new(0.2, 0.1, 0.3, 1.0)),
                (1.0, Vector4::new(0.9, 0.7, 0.5, 1.0)),
            ])
            .unwrap(),
        },
        &mut luts,
        &params,
        Vector4::ZERO,
    );
    let binding = CompiledColor::compile(
        &ParticleColor::Binding {
            parameter: "tint".into(),
            intensity: 2.0,
        },
        &mut luts,
        &params,
        Vector4::ONE,
    );
    let missing_binding = CompiledColor::compile(
        &ParticleColor::Binding {
            parameter: "missing".into(),
            intensity: 2.0,
        },
        &mut luts,
        &params,
        Vector4::new(0.1, 0.2, 0.3, 0.4),
    );
    let ctx = EvalContext {
        luts: &luts,
        parameters: &param_values,
    };

    assert_eq!(constant.eval(0.5, random, 0, ctx), Vector4::new(1.0, 0.5, 0.25, 1.0));
    let expected_range = Vector4::new(0.2, 0.4, 0.6, 1.0)
        + (Vector4::new(0.8, 0.6, 1.0, 1.0) - Vector4::new(0.2, 0.4, 0.6, 1.0)) * random.unit(1);
    assert_eq!(range.eval(0.5, random, 1, ctx), expected_range);
    assert_eq!(gradient.eval(0.0, random, 2, ctx), Vector4::new(0.2, 0.0, 0.0, 1.0));
    let expected_two = Vector4::splat(0.2)
        .to_glam()
        .with_w(1.0)
        .lerp(Vector4::splat(0.8).to_glam().with_w(1.0), random.unit(3));
    assert_eq!(two_gradients.eval(0.5, random, 3, ctx), expected_two.to_script());
    assert!(matches!(random_color, CompiledColor::RandomColor { .. }));
    assert_eq!(
        random_color.eval(0.0, random, 4, ctx),
        ctx.luts.sample(
            match random_color {
                CompiledColor::RandomColor { row } => row,
                _ => unreachable!(),
            },
            random.unit(4)
        )
    );
    assert_eq!(binding.eval(0.0, random, 5, ctx), Vector4::new(0.5, 1.0, 1.5, 0.8));
    assert_eq!(
        missing_binding.eval(0.0, random, 5, ctx),
        Vector4::new(0.1, 0.2, 0.3, 0.4)
    );
}

include!("shape.rs");
