use super::*;
use crate::effect::{
    ColorModifier, DragModifier, GravityModifier, ModifierDesc, ParticleEffect, SimulationSpace, SubEmitterDesc,
    SubEmitterEventDesc,
};
use crate::parameters::{ParameterDecl, ParameterValue};
use crate::value::color::ParticleColor;
use crate::value::{ParticleValue, RandomMode};
use acacia_core::engine::ToGlam;
use acacia_core::{AssetId, AssetRef, Quaternion, Vector3};
use acacia_curve::{Curve, CurveKey};

fn encode(effect: &ParticleEffect, role: ProgramRole) -> Result<GpuProgram, ProgramOverflow> {
    let compiled = CompiledEffect::compile(effect);
    GpuProgram::encode(&compiled, &compiled.default_parameters, 0, role)
}

fn kind(op: &GpuOp) -> u32 {
    op.head[0] & 0xff
}

#[test]
fn the_default_effect_encodes_its_start_values() {
    let program = encode(&ParticleEffect::default(), ProgramRole::default()).unwrap();
    // Lifetime, speed, size, rotation, angular velocity and color each take
    // their own value slot.
    let mut slots = program.initial.to_vec();
    slots.extend([program.counts[0], program.counts[1]]);
    let mut unique = slots.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), slots.len());
    assert_eq!(program.counts[2], 0, "no ops");
    assert_eq!(program.counts[3], 0, "no initial inherit factors");
    let color = &program.values[program.counts[1] as usize];
    assert_eq!((color.head[0] >> 8) & 0xff, 4, "a color has four components");
}

#[test]
fn ops_keep_their_authored_order() {
    let effect = ParticleEffect {
        modifiers: vec![
            ModifierDesc::LinearDrag(DragModifier::new(0.5)),
            ModifierDesc::Gravity(GravityModifier::new(-Vector3::UNIT_Y)),
            ModifierDesc::ColorOverLifetime(ColorModifier::new(ParticleColor::constant(Vector4::ONE))),
        ],
        ..ParticleEffect::default()
    };
    let program = encode(&effect, ProgramRole::default()).unwrap();
    assert_eq!(program.counts[2], 3);
    assert_eq!(
        [kind(&program.ops[0]), kind(&program.ops[1]), kind(&program.ops[2])],
        [OP_DRAG, OP_GRAVITY, OP_COLOR]
    );
    assert_ne!(program.flags[0] & PROGRAM_HAS_COLOR_OP, 0);
    assert_eq!(program.flags[0] & PROGRAM_HAS_SIZE_OP, 0);
    // The drag op reads its own constant value.
    let drag = &program.values[program.ops[0].head[2] as usize];
    assert_eq!(drag.a[0], 0.5);
}

#[test]
fn curves_reference_rows_of_the_lut_texture() {
    let mut effect = ParticleEffect::default();
    effect.initial.size =
        ParticleValue::curve(Curve::from_keys(vec![CurveKey::new(0.0, 1.0), CurveKey::new(1.0, 0.0)]).unwrap());
    let compiled = CompiledEffect::compile(&effect);
    let program = GpuProgram::encode(&compiled, &[], 0, ProgramRole::default()).expect("encodes");
    let size = &program.values[program.initial[2] as usize];
    assert_eq!(size.head[0] & 0xff, VALUE_CURVE);
    let (texels, rows) = lut_texels(&compiled);
    assert!(rows >= 1);
    assert_eq!(texels.len(), rows as usize * LUT_WIDTH);
    assert!(size.head[1] < rows, "the curve row exists");
}

#[test]
fn a_range_curve_reads_its_two_rows_with_its_multiplier() {
    let mut effect = ParticleEffect::default();
    effect.initial.lifetime = ParticleValue::RangeCurve {
        min: Curve::from_pairs([(0.0, 1.0f32), (1.0, 1.0)]).unwrap(),
        max: Curve::from_pairs([(0.0, 3.0f32), (1.0, 3.0)]).unwrap(),
        multiplier: 1.5,
        random: RandomMode::PerComponent,
    };
    let compiled = CompiledEffect::compile(&effect);
    let program = GpuProgram::encode(&compiled, &[], 0, ProgramRole::default()).expect("encodes");
    let lifetime = &program.values[program.initial[0] as usize];
    assert_eq!(lifetime.head[0] & 0xff, VALUE_RANGE_CURVE);
    assert_eq!((lifetime.head[0] >> 8) & 0xff, 1, "a lifetime has one component");
    assert_eq!((lifetime.head[0] >> 16) & 1, 1, "drawn per component");
    assert_eq!(lifetime.head[3], 1.5f32.to_bits());
    // The first row holds the lower curve, the second the upper one.
    let (texels, rows) = lut_texels(&compiled);
    let first = |row: u32| {
        assert!(row < rows, "row {row} of {rows}");
        texels[row as usize * LUT_WIDTH][0]
    };
    assert_eq!((first(lifetime.head[1]), first(lifetime.head[2])), (1.0, 3.0));
}

#[test]
fn a_parent_program_fires_the_events_its_sub_emitters_trigger() {
    for (event, fires) in [
        (SubEmitterEventDesc::Birth, PROGRAM_FIRES_BIRTH),
        (SubEmitterEventDesc::Death, PROGRAM_FIRES_DEATH),
        (SubEmitterEventDesc::Collision, PROGRAM_FIRES_COLLISION),
    ] {
        let mut effect = ParticleEffect {
            modifiers: vec![ModifierDesc::ColorOverLifetime(ColorModifier::new(
                ParticleColor::constant(Vector4::ONE),
            ))],
            sub_emitters: vec![SubEmitterDesc::new(event, AssetRef::new(AssetId::new()), 1)],
            ..ParticleEffect::default()
        };
        effect.lifecycle.simulation_space = SimulationSpace::Local;
        let program = encode(&effect, ProgramRole::default()).unwrap();
        let events = PROGRAM_FIRES_BIRTH | PROGRAM_FIRES_DEATH | PROGRAM_FIRES_COLLISION;
        assert_eq!(program.flags[0] & events, fires, "{event:?}");
        // The event flags keep the program's other flags.
        assert_eq!(
            program.flags[0] & (PROGRAM_LOCAL | PROGRAM_HAS_COLOR_OP),
            PROGRAM_LOCAL | PROGRAM_HAS_COLOR_OP,
            "{event:?}"
        );
    }
}

#[test]
fn an_effect_without_curves_still_binds_one_lut_row() {
    let compiled = CompiledEffect::compile(&ParticleEffect::default());
    let (texels, rows) = lut_texels(&compiled);
    assert_eq!(rows, 1);
    assert_eq!(texels, vec![[0.0; 4]; LUT_WIDTH]);
}

#[test]
fn parameters_are_copied_in_declaration_order() {
    let mut effect = ParticleEffect {
        parameters: vec![
            ParameterDecl::new("a", ParameterValue::Float(2.0)),
            ParameterDecl::new("b", ParameterValue::Float(3.0)),
        ],
        ..ParticleEffect::default()
    };
    effect.initial.speed = ParticleValue::binding("b");
    let program = encode(&effect, ProgramRole::default()).unwrap();
    assert_eq!(program.parameters[0][0], 2.0);
    assert_eq!(program.parameters[1][0], 3.0);
    let speed = &program.values[program.initial[1] as usize];
    assert_eq!(speed.head[0] & 0xff, VALUE_PARAMETER);
    assert_eq!(speed.head[2], 1, "the speed reads parameter slot 1");
}

#[test]
fn programs_over_the_kernel_limits_are_refused() {
    let effect = ParticleEffect {
        modifiers: (0..=MAX_OPS)
            .map(|_| ModifierDesc::Gravity(GravityModifier::new(-Vector3::UNIT_Y)))
            .collect(),
        ..ParticleEffect::default()
    };
    assert_eq!(
        encode(&effect, ProgramRole::default()).unwrap_err(),
        ProgramOverflow::Ops
    );

    let effect = ParticleEffect {
        parameters: (0..=MAX_PARAMETERS)
            .map(|index| ParameterDecl::new(format!("p{index}"), ParameterValue::Float(0.0)))
            .collect(),
        ..ParticleEffect::default()
    };
    assert_eq!(
        encode(&effect, ProgramRole::default()).unwrap_err(),
        ProgramOverflow::Parameters
    );
    assert!(ProgramOverflow::Ops.to_string().contains("32 modifiers"));
}

#[test]
fn a_child_program_is_world_space_and_fires_nothing() {
    let mut effect = ParticleEffect::default();
    effect.lifecycle.simulation_space = SimulationSpace::Local;
    let parent = encode(&effect, ProgramRole::default()).unwrap();
    assert_ne!(parent.flags[0] & PROGRAM_LOCAL, 0);
    let role = ProgramRole {
        child: true,
        planar: false,
    };
    let child = encode(&effect, role).unwrap();
    assert_eq!(child.flags[0] & PROGRAM_LOCAL, 0);
    assert_eq!(
        child.flags[0] & (PROGRAM_FIRES_BIRTH | PROGRAM_FIRES_DEATH | PROGRAM_FIRES_COLLISION),
        0
    );
}

#[test]
fn the_mesh_triangle_count_rides_in_the_shape() {
    let compiled = CompiledEffect::compile(&ParticleEffect::default());
    let program = GpuProgram::encode(&compiled, &[], 12, ProgramRole::default()).unwrap();
    assert_eq!(program.shape.head[3], 12);
}

#[test]
fn step_frame_writes_the_emitter_transform() {
    let mut step = GpuStep::default();
    let rotation = Quaternion::create_from_axis_angle(Vector3::UNIT_Y, 1.0);
    step_frame(
        &mut step,
        Vector3::new(1.0, 2.0, 3.0).to_glam(),
        rotation.to_glam(),
        Vector3::UNIT_X.to_glam(),
    );
    assert_eq!(step.emitter_position, [1.0, 2.0, 3.0, 0.0]);
    assert_eq!(step.emitter_rotation, rotation.to_array());
    assert_eq!(step.emitter_velocity, [1.0, 0.0, 0.0, 0.0]);
}

#[test]
fn only_ordered_sorts_run_on_the_device() {
    assert_eq!(sort_mode(SortMode::ByDistance), Some(0));
    assert_eq!(sort_mode(SortMode::OldestFirst), Some(1));
    assert_eq!(sort_mode(SortMode::YoungestFirst), Some(2));
    assert_eq!(sort_mode(SortMode::None), None);
}

#[test]
fn a_2d_program_is_planar_and_encodes_its_planar_shape() {
    let mut effect = ParticleEffect::default();
    effect.shape = crate::effect::EmitterShapeDesc::Rectangle {
        half_extents: acacia_core::Vector2::new(2.0, 0.5),
    };
    let role = ProgramRole {
        child: false,
        planar: true,
    };
    let program = encode(&effect, role).unwrap();
    assert_ne!(program.flags[0] & PROGRAM_PLANAR, 0);
    assert_eq!(program.shape.head[0], SHAPE_RECTANGLE);
    assert_eq!(&program.shape.size[..2], &[2.0, 0.5]);
    let three_d = encode(&effect, ProgramRole::default()).unwrap();
    assert_eq!(three_d.flags[0] & PROGRAM_PLANAR, 0);
}
