use super::*;
use crate::emitter::runtime::{ParticleSystemComponent, ParticleSystemExt};

pub(super) fn submit(emitter: &mut GpuEmitter, plan: GpuFramePlan) {
    let steps: Vec<f32> = plan.steps.iter().map(|step| step.dt).collect();
    let child_dt = plan
        .children
        .iter()
        .map(|step| step.dt)
        .reduce(f32::min)
        .unwrap_or_else(|| steps.iter().sum());
    emitter.record_gpu_execution(plan.frame, &steps, child_dt);
    emitter.return_gpu_plan(plan);
}

#[test]
fn skipped_device_steps_cannot_finish_retained_particles_or_release_their_budget() {
    let effect = burst_once(5, 0.5);
    let mut emitter = gpu_emitter();
    let plan = gpu_plan(&mut emitter, &effect, 0.1, true, None);
    submit(&mut emitter, plan);
    for _ in 0..20 {
        let plan = gpu_plan(&mut emitter, &effect, 0.1, true, None);
        emitter.return_gpu_plan(plan);
    }
    assert_eq!(emitter.state(), EmitterState::Finishing);
    assert!(!emitter.is_emitting(), "completion waits after emission ended");
    assert_eq!(emitter.core().budget_count(), 5);
    for _ in 0..10 {
        let plan = gpu_plan(&mut emitter, &effect, 0.1, true, None);
        submit(&mut emitter, plan);
    }
    assert_eq!(emitter.state(), EmitterState::Stopped);
}

#[test]
fn a_nonzero_readback_cannot_prevent_lifetime_completion_after_readbacks_stop() {
    let effect = burst_once(5, 0.5);
    let mut emitter = gpu_emitter();
    let plan = gpu_plan(&mut emitter, &effect, 0.1, true, None);
    let frame = plan.frame;
    submit(&mut emitter, plan);
    emitter.record_gpu_sample(AliveSample {
        clear_generation: emitter.clear_generation(),
        frame,
        alive: 5,
        children: 0,
    });
    for _ in 0..20 {
        let plan = gpu_plan(&mut emitter, &effect, 0.1, true, None);
        submit(&mut emitter, plan);
    }
    assert_eq!(emitter.state(), EmitterState::Stopped);
}

#[test]
fn seeking_the_parent_does_not_expire_its_paused_children() {
    let mut parent = burst_once(1, 0.1);
    parent.sub_emitters = vec![crate::effect::SubEmitterDesc::new(
        crate::effect::SubEmitterEventDesc::Birth,
        AssetRef::new(AssetId::new()),
        1,
    )];
    let effect = CompiledEffect::compile(&parent);
    let child = Arc::new(CompiledEffect::compile(&rate_effect(0.0, 1.0)));
    let mut emitter = gpu_emitter();
    let inputs = || StepInputs::standalone(EmitterTransform::default(), 1, 1000);
    emitter.simulate_compiled(&effect, 0.1, inputs());
    emitter.simulate_sub_emitters(&effect, &[Some(Arc::clone(&child))], 0.1, None);
    let plan = emitter.take_gpu_plan();
    submit(&mut emitter, plan);
    assert_eq!(emitter.core().gpu.child_admissions.count(), 1);

    emitter.simulate(5.0, false);
    emitter.simulate_compiled(&effect, 0.1, inputs());
    emitter.simulate_sub_emitters(&effect, &[Some(Arc::clone(&child))], 0.1, None);
    let plan = emitter.take_gpu_plan();
    assert!(plan.children.is_empty());
    let steps: Vec<f32> = plan.steps.iter().map(|step| step.dt).collect();
    emitter.record_gpu_execution(plan.frame, &steps, 0.0);
    emitter.return_gpu_plan(plan);
    emitter.play();
    emitter.simulate_compiled(&effect, 0.1, inputs());
    assert_eq!(emitter.state(), EmitterState::Finishing);
    assert_eq!(emitter.core().gpu.child_admissions.count(), 1);
}
