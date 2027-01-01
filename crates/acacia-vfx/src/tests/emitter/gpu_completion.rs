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
    assert_eq!(emitter.state(), ParticleSystemState::Finishing);
    assert!(!emitter.is_emitting(), "completion waits after emission ended");
    assert_eq!(emitter.core().budget_count(), 5);
    for _ in 0..10 {
        let plan = gpu_plan(&mut emitter, &effect, 0.1, true, None);
        submit(&mut emitter, plan);
    }
    assert_eq!(emitter.state(), ParticleSystemState::Stopped);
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
    assert_eq!(emitter.state(), ParticleSystemState::Stopped);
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

    emitter.simulate(5.0, false).unwrap();
    emitter.simulate_compiled(&effect, 0.1, inputs());
    emitter.simulate_sub_emitters(&effect, &[Some(Arc::clone(&child))], 0.1, None);
    let plan = emitter.take_gpu_plan();
    assert!(plan.children.is_empty());
    let steps: Vec<f32> = plan.steps.iter().map(|step| step.dt).collect();
    emitter.record_gpu_execution(plan.frame, &steps, 0.0);
    emitter.return_gpu_plan(plan);
    emitter.play();
    emitter.simulate_compiled(&effect, 0.1, inputs());
    assert_eq!(emitter.state(), ParticleSystemState::Finishing);
    assert_eq!(emitter.core().gpu.child_admissions.count(), 1);
}

#[test]
fn spawn_frame_does_not_accrue_post_spawn_idle() {
    let effect = burst_once(5, 0.45);
    let mut emitter = gpu_emitter();
    let plan = gpu_plan(&mut emitter, &effect, 0.1, true, None);
    submit(&mut emitter, plan);
    assert_eq!(emitter.core().gpu.idle, 0.0);
}

#[test]
fn emit_with_rotation_spin_and_custom_data_fill_their_gpu_record_lanes() {
    use crate::gpu::program::{SPAWN_HAS_ANGULAR_VELOCITY, SPAWN_HAS_CUSTOM_DATA, SPAWN_HAS_ROTATION};
    let mut emitter = gpu_emitter();
    emitter
        .emit_with(
            1,
            GpuEmitParams::new()
                .with_rotation(Quaternion::new(0.0, 0.0, 2.0, 0.0))
                .with_angular_velocity(Vector3::new(1.0, 2.0, 3.0))
                .with_custom_data(Vector4::new(1.0, 2.0, 3.0, 4.0)),
        )
        .unwrap();
    let plan = gpu_plan(&mut emitter, &burst_once(0, 0.5), 0.1, true, None);

    let record = &plan.records[0];
    let flags = SPAWN_HAS_ROTATION | SPAWN_HAS_ANGULAR_VELOCITY | SPAWN_HAS_CUSTOM_DATA;
    assert_eq!(record.head[2] & flags, flags);
    assert_eq!(record.rotation, [0.0, 0.0, 1.0, 0.0]);
    assert_eq!(record.angular_velocity, [1.0, 2.0, 3.0, 0.0]);
    assert_eq!(record.custom_data, [1.0, 2.0, 3.0, 4.0]);
}

#[test]
fn emit_with_color_sets_spawn_color_flag_on_gpu_record() {
    let color = Vector4::new(0.2, 0.4, 0.6, 0.8);
    let mut emitter = gpu_emitter();
    emitter.emit_with(1, GpuEmitParams::new().with_color(color)).unwrap();
    let plan = gpu_plan(&mut emitter, &burst_once(0, 0.5), 0.1, true, None);

    assert_ne!(plan.records[0].head[2] & crate::gpu::program::SPAWN_HAS_COLOR, 0);
    assert_eq!(plan.records[0].color, color.to_array());
}
