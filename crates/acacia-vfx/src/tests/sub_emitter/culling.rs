use super::*;
use crate::simulate::StepInputs;

#[cfg(feature = "particles3d")]
type CpuEmitter = crate::CpuParticleSystem3D;
#[cfg(not(feature = "particles3d"))]
type CpuEmitter = crate::CpuParticleSystem2D;
#[cfg(feature = "particles3d")]
type GpuEmitter = crate::GpuParticleSystem3D;
#[cfg(not(feature = "particles3d"))]
type GpuEmitter = crate::GpuParticleSystem2D;

fn effects() -> (CompiledEffect, Vec<Option<Arc<CompiledEffect>>>) {
    let mut parent = parent_effect(1, vec![sub(SubEmitterEventDesc::Birth, child_ref(), 1)]);
    parent.culling.simulate_off_screen = false;
    (
        CompiledEffect::compile(&parent),
        resolved(&[Some(&child_effect())]),
    )
}

#[test]
fn culled_cpu_children_keep_their_age_and_population() {
    let (parent, children) = effects();
    let mut emitter = CpuEmitter::default();
    let inputs = || StepInputs::standalone(Default::default(), 1, 16);
    emitter.simulate_compiled(&parent, STEP, inputs());
    emitter.simulate_sub_emitters(&parent, &children, STEP, None);
    assert_eq!(emitter.sub_emitter_particle_count(), 1);
    let age = emitter.sub_emitter_states()[0].particles().ages()[0];
    for _ in 0..400 {
        let mut inputs = inputs();
        inputs.visible = false;
        emitter.simulate_compiled(&parent, STEP, inputs);
        emitter.simulate_sub_emitters(&parent, &children, STEP, None);
    }
    assert_eq!(emitter.sub_emitter_particle_count(), 1);
    assert_eq!(emitter.sub_emitter_states()[0].particles().ages()[0], age);
}

#[test]
fn culled_gpu_children_do_not_run_or_reserve_new_particles() {
    let (parent, children) = effects();
    let mut emitter = GpuEmitter::default();
    let inputs = || StepInputs::standalone(Default::default(), 1, 16);
    emitter.simulate_compiled(&parent, STEP, inputs());
    emitter.simulate_sub_emitters(&parent, &children, STEP, None);
    let plan = emitter.take_gpu_plan();
    emitter.record_gpu_execution(plan.frame, &[STEP], STEP);
    emitter.return_gpu_plan(plan);
    let charged = emitter.core().budget_count();
    let mut inputs = inputs();
    inputs.visible = false;
    emitter.simulate_compiled(&parent, STEP, inputs);
    emitter.simulate_sub_emitters(&parent, &children, STEP, None);
    assert!(emitter.take_gpu_plan().is_empty());
    assert_eq!(emitter.core().budget_count(), charged);
}
