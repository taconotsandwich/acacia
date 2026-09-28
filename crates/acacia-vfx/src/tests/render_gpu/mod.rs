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

    /// Device-less compose + naga validation of the billboard shaders through
    /// the registry harness — the SAME preprocess path the pipeline uses
    /// (resolving `#import "particle_common.wgsl"` for the packed `Particle`
    /// struct). A WGSL syntax/type error is caught in `--lib` (no GPU) rather
    /// than only when the render pipeline is built on hardware.
    #[cfg(feature = "shader-authoring")]
    #[test]
    fn wgsl_billboard_shaders_validate() {
        use crate::shader_registry::{BILLBOARD, BILLBOARD_GPU};
        for set in [&BILLBOARD, &BILLBOARD_GPU] {
            acacia_shader::validate_variant_set(set).unwrap_or_else(|e| panic!("{e}"));
        }
    }

    /// The GPU indirect draw bound no texture at all: its pipeline declared only
    /// the view + storage groups and the shader emitted the raw particle color.
    /// It now resolves each emitter's effect to pick the `@group(2)` binding, so
    /// the resolution must run per emitter and degrade to the default white for
    /// an entity that carries no emitter or no resolvable effect. The
    /// `set_bind_group(2, ..)` itself stays compile-verified only, like the rest
    /// of this module's draw.
    #[test]
    fn gpu_emitter_draw_resolves_a_texture_per_emitter() {
        use acacia_core::AssetRef;

        let mut world = World::new();
        world.register_enableable_component::<ParticleSystem3D>("ParticleSystem3D");
        let bare = world.spawn();
        let emitting = world.spawn();
        let mut emitter = ParticleSystem3D::from_ref(AssetRef::new(AssetId::new()));
        emitter.backend = ParticleBackend::Gpu;
        world.add_component(emitting, emitter);

        // No emitter component at all -> default 1x1 white, never a panic.
        assert_eq!(gpu_emitter_texture(&world, bare), None);
        // An emitter whose effect has not resolved -> default white this frame.
        assert_eq!(gpu_emitter_texture(&world, emitting), None);
    }

    #[test]
    fn cpu_only_reason_names_each_capability_the_gpu_path_lacks() {
        use crate::effect::{SubEmitterDesc, SubEmitterEventDesc};

        // A billboard effect with no sub-emitters and no collisions stays on
        // the GPU.
        let plain = ParticleEffect::default();
        assert_eq!(cpu_only_reason(&plain), None);

        let children = ParticleEffect {
            sub_emitters: vec![SubEmitterDesc {
                event: SubEmitterEventDesc::Death,
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(cpu_only_reason(&children), Some(CpuOnlyReason::SubEmitters));

        let ribbon = ParticleEffect {
            render_mode: RenderMode::Trail,
            ..Default::default()
        };
        assert_eq!(cpu_only_reason(&ribbon), Some(CpuOnlyReason::RenderMode));
    }

    #[test]
    fn collision_effects_are_handed_to_the_cpu_backend() {
        // The GPU sim has no collision provider: it cannot raycast the physics
        // world. An effect that asks to publish collision events or to bounce
        // its particles must therefore take the same lossless CPU handover the
        // other GPU-unsupported capabilities take, rather than silently
        // simulating without either.
        let events = ParticleEffect {
            events: crate::events::EventConfig {
                collision: true,
                ..Default::default()
            },
            ..Default::default()
        };
        assert_eq!(cpu_only_reason(&events), Some(CpuOnlyReason::Collision));

        let response = ParticleEffect {
            collision: crate::events::CollisionConfig {
                response: true,
                ..Default::default()
            },
            ..Default::default()
        };
        assert_eq!(cpu_only_reason(&response), Some(CpuOnlyReason::Collision));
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

        let mut emitter = ParticleSystem3D::new(Handle::new(AssetId::new()));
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
