#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_feature_ids_and_slots() {
        let f = VfxGpuRenderFeature::new();
        assert_eq!(f.id(), "acacia::vfx_gpu");
        assert_eq!(f.name(), "VFX GPU Particle Renderer");
        assert!(f
            .produces()
            .contains(&PipelineSlot::Color(VFX_COLOR_TARGET.to_string())));
        assert!(f
            .requires()
            .contains(&PipelineSlot::Depth(VFX_DEPTH_TARGET.to_string())));
    }

    #[test]
    fn prepare_system_no_op_without_gpu() {
        let mut world = World::new();
        // No GpuDevice: must not panic and must not insert GPU resources.
        prepare_gpu_particles_system(&mut world);
        assert!(world.get_resource::<VfxGpuPipelines>().is_none());
        assert!(world.get_resource::<GpuParticleState>().is_none());
    }

    #[test]
    fn prepare_billboard_pipeline_no_op_without_gpu() {
        let mut world = World::new();
        // No GpuDevice: the draw-pipeline lazy-init must not panic and must not
        // insert the pipeline resource.
        prepare_gpu_billboard_pipeline_system(&mut world);
        assert!(world.get_resource::<VfxGpuBillboardPipeline>().is_none());
    }

    /// Device-less naga parse of the GPU billboard shader, through the SAME
    /// preprocess path the pipeline uses (resolving `#import
    /// "particle_common.wgsl"` for the packed `Particle` struct). This is the
    /// `billboard_gpu.wgsl` analogue of the compute kernels' parse tests in
    /// `gpu::tests`, so a WGSL syntax/type error is caught in `--lib` (no GPU)
    /// rather than only when the render pipeline is built on hardware.
    #[test]
    fn wgsl_gpu_billboard_shader_parses() {
        let mut provider = acacia_shader::InMemorySourceProvider::new();
        provider.insert(PARTICLE_COMMON_PATH, PARTICLE_COMMON_SRC);
        let out = acacia_shader::preprocess(
            BILLBOARD_GPU_PATH,
            BILLBOARD_GPU_SHADER_SRC,
            &std::collections::BTreeSet::new(),
            &provider,
        )
        .expect("preprocess billboard_gpu.wgsl (import must resolve)");
        if let Err(e) = naga::front::wgsl::parse_str(&out.wgsl) {
            panic!(
                "naga parse billboard_gpu.wgsl failed:\n{}",
                e.emit_to_string(&out.wgsl)
            );
        }
    }

    #[test]
    fn tiny_gpu_budget_forces_fallback_decision() {
        // The prepare system gates the spawn-step on the admission decision: an
        // emitter whose buffers don't fit even at one particle decides
        // `FallBackToCpu` and is NOT spawn-stepped. Confirm a tiny GPU memory
        // budget produces that decision (the pure function the reorder relies on).
        use crate::gpu::{decide_admission, AdmissionDecision, GpuParticleState};
        let state = GpuParticleState::new(16); // < the fixed per-emitter overhead
        assert_eq!(
            decide_admission(state.budget_state(), 1000),
            AdmissionDecision::FallBackToCpu,
            "a budget below one particle's overhead must fall back to CPU"
        );
    }

    #[test]
    fn fallback_emitter_is_not_spawn_stepped_so_emits_survive() {
        // S1: an emitter denied GPU admission must not have its spawn bookkeeping
        // consumed — its scripted Emit() + first-frame state must survive for the
        // CPU path. The prepare system enforces this by ordering admission BEFORE
        // the spawn step and skipping `gpu_spawn_step` on fall-back. Here we drive
        // that exact decision sequence (decide_admission -> skip spawn-step ->
        // flip to CPU -> CPU simulate) without a device.
        use crate::gpu::{decide_admission, AdmissionDecision, GpuParticleState};
        use acacia_core::AssetId;
        use acacia_loader::Handle;

        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.backend = ParticleBackend::Gpu;
        emitter.max_particles = 64;
        emitter.emit(11); // scripted pending queued this frame
        let effect = ParticleEffect {
            spawn_rate: 0.0,
            speed_range: (1.0, 1.0),
            lifetime_range: (1000.0, 1000.0),
            max_particles: 64,
            ..Default::default()
        };
        let requested_max = emitter.max_particles.max(effect.max_particles);

        // Admission pass: a tiny GPU budget decides FallBackToCpu, so the prepare
        // system would NOT call gpu_spawn_step for this emitter.
        let state = GpuParticleState::new(16);
        let decision = decide_admission(state.budget_state(), requested_max);
        assert_eq!(decision, AdmissionDecision::FallBackToCpu);

        // Because spawn-step is skipped on fallback, pending_emit + elapsed are
        // untouched (the bug would have drained them in phase 1).
        assert_eq!(emitter.pending_emit(), 11, "fallback must not drain emits");
        assert_eq!(emitter.elapsed(), 0.0, "fallback must not advance elapsed");

        // Flip to CPU (as the prepare system does) and run the CPU sim: the
        // preserved 11 emits now spawn — none were dropped in the handoff.
        emitter.backend = ParticleBackend::Cpu;
        emitter.simulate_step(&effect, 0.016, Vec3::ZERO, |v| v);
        assert_eq!(
            emitter.particle_count(),
            11,
            "the first-frame emits survived the GPU->CPU fallback"
        );
        assert_eq!(emitter.pending_emit(), 0);
    }
}
