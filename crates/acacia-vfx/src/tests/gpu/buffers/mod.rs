use super::*;
use crate::gpu::program::GpuParticle;
use acacia_app::{SortLayer, SortOrder};

fn layout(capacity: u32, trail: bool, sorted: bool) -> PoolLayout {
    PoolLayout {
        capacity,
        trail,
        sorted,
    }
}

#[test]
fn a_device_particle_is_144_bytes() {
    assert_eq!(PARTICLE_STRIDE, 144);
    assert_eq!(std::mem::size_of::<GpuParticle>(), 144);
}

#[test]
fn pool_buffers_scale_with_capacity() {
    let plain = layout(10, false, false);
    assert_eq!(plain.particle_bytes(), 1440);
    // The dead list carries two header words: the free count and the
    // particles spawned so far.
    assert_eq!(plain.dead_bytes(), (10 + 2) * 4);
    assert_eq!(plain.alive_bytes(), 40);
    assert_eq!(INDIRECT_ARGS_SIZE, 20);
    // No trail history: one placeholder sample. No sort: no keys.
    assert_eq!(plain.trail_bytes(), 16);
    assert_eq!(plain.key_bytes(), 0);
    assert_eq!(plain.bytes(), 1440 + 48 + 40 + 20 + 16);
}

#[test]
fn an_empty_layout_still_holds_one_slot() {
    let empty = layout(0, false, false);
    assert_eq!(empty.particle_bytes(), PARTICLE_STRIDE);
    assert_eq!(empty.alive_bytes(), 4);
    assert_eq!(empty.sort_layout().count(), 1);
}

#[test]
fn trails_and_sorting_add_their_buffers() {
    let trail = layout(10, true, false);
    assert_eq!(trail.trail_bytes(), 10 * TRAIL_SAMPLES as u64 * 16);
    // The sort runs over the capacity rounded up to a power of two.
    let sorted = layout(10, false, true);
    assert_eq!(sorted.sort_layout().count(), 16);
    assert_eq!(sorted.key_bytes(), 16 * 8);
    assert!(sorted.bytes() > layout(10, false, false).bytes());
}

#[test]
fn per_particle_bytes_is_the_cost_of_one_more_slot() {
    for base in [layout(0, false, false), layout(0, true, false)] {
        let per = base.per_particle_bytes();
        let at = |capacity| PoolLayout { capacity, ..base }.bytes();
        assert_eq!(at(3) - at(2), per, "{base:?}");
        assert!(per >= PARTICLE_STRIDE);
    }
}

#[test]
fn per_particle_bytes_is_the_same_for_a_pool_of_any_capacity() {
    // The per-slot cost belongs to the pool's shape; the capacity of the
    // layout it is asked on does not change it.
    for (trail, sorted) in [(false, false), (true, false), (false, true), (true, true)] {
        let per = layout(1, trail, sorted).per_particle_bytes();
        for capacity in [0, 2, 3, 10, 600] {
            assert_eq!(
                layout(capacity, trail, sorted).per_particle_bytes(),
                per,
                "capacity {capacity}, trail {trail}, sorted {sorted}"
            );
        }
    }
}

#[test]
fn per_particle_bytes_bound_a_sorted_pool_at_every_capacity() {
    // The sort keys round the capacity up to a power of two, so the linear
    // cost the budget uses must never undercount.
    let base = layout(1, true, true);
    let per = base.per_particle_bytes();
    let fixed = base.bytes() - per;
    for capacity in 1..=600 {
        let actual = PoolLayout { capacity, ..base }.bytes();
        assert!(
            actual <= fixed + per * u64::from(capacity),
            "capacity {capacity}: {actual} bytes"
        );
    }
}

#[test]
fn pool_reuse_returns_same_handle_no_realloc() {
    // Release a buffer, acquire the same (size, usage): the same buffer
    // comes back. Needs a device to allocate; skipped headlessly.
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut pool = BufferPool::default();
    let usage = storage_usage();

    let first = pool.acquire(&gpu, 256, usage, "test").unwrap();
    let first_ptr = Arc::as_ptr(&first);
    assert_eq!(pool.warm_len(&PoolKey::new(256, usage)), 0);

    pool.release(256, usage, first);
    assert_eq!(pool.warm_len(&PoolKey::new(256, usage)), 1);
    assert_eq!(pool.warm_bytes(), 256);

    let second = pool.acquire(&gpu, 256, usage, "test").unwrap();
    assert!(
        std::ptr::eq(Arc::as_ptr(&second), first_ptr),
        "acquire after release must return the same buffer handle"
    );
    assert_eq!(pool.warm_len(&PoolKey::new(256, usage)), 0);
    assert_eq!(pool.warm_bytes(), 0);
}

#[test]
fn pool_distinct_keys_do_not_alias() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut pool = BufferPool::default();
    let usage = storage_usage();

    let a = pool.acquire(&gpu, 256, usage, "a").unwrap();
    pool.release(256, usage, a);
    // A different size must not reuse the 256-byte warm buffer.
    let b = pool.acquire(&gpu, 512, usage, "b").unwrap();
    let b_ptr = Arc::as_ptr(&b);
    assert_eq!(pool.warm_len(&PoolKey::new(256, usage)), 1);
    pool.release(512, usage, b);
    let b2 = pool.acquire(&gpu, 512, usage, "b").unwrap();
    assert!(std::ptr::eq(Arc::as_ptr(&b2), b_ptr));
}

#[test]
fn pool_cool_reclaim_after_idle_frames() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut pool = BufferPool::new(2);
    let usage = storage_usage();
    let buf = pool.acquire(&gpu, 128, usage, "cool").unwrap();
    pool.release(128, usage, buf);
    assert_eq!(pool.warm_bytes(), 128);

    // Frames 1 and 2: still warm (idle_frames <= cool_after).
    assert_eq!(pool.tick_idle(), 0);
    assert_eq!(pool.tick_idle(), 0);
    assert_eq!(pool.warm_bytes(), 128);
    // Frame 3: idle_frames (3) > cool_after (2) -> reclaimed.
    assert_eq!(pool.tick_idle(), 128);
    assert_eq!(pool.warm_bytes(), 0);
}

#[test]
fn a_released_particle_pool_parks_every_buffer() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut pool = BufferPool::default();
    let shape = layout(100, true, true);
    let particles = ParticlePool::acquire(&gpu, &mut pool, shape).unwrap();
    assert!(particles.keys.is_some());
    particles.release(&mut pool);
    assert_eq!(pool.warm_bytes(), shape.bytes());
    // The next pool of the same shape reuses all of them.
    let again = ParticlePool::acquire(&gpu, &mut pool, shape).unwrap();
    assert_eq!(pool.warm_bytes(), 0);
    again.release(&mut pool);
    assert_eq!(pool.drain_warm(), shape.bytes());
    assert_eq!(pool.warm_bytes(), 0);
}

#[test]
fn pool_key_distinguishes_size_and_usage() {
    let a = PoolKey::new(64, acacia_rhi::BufferUsages::STORAGE);
    let b = PoolKey::new(128, acacia_rhi::BufferUsages::STORAGE);
    let c = PoolKey::new(64, acacia_rhi::BufferUsages::INDIRECT);
    assert_ne!(a, b);
    assert_ne!(a, c);
    assert_eq!(a, PoolKey::new(64, acacia_rhi::BufferUsages::STORAGE));
}

mod cpu_draw {
    use super::*;
    use crate::effect::{RenderMode, SortMode};
    use crate::render_gpu::compute::{FrameCamera, FrameCameras};
    use crate::render_gpu::cpu as render_cpu;
    use crate::render_gpu::cpu::{CpuDeviceState, CpuEmitterSlot};
    use crate::render_gpu::inspect::{read_back, words};
    use crate::render_gpu::slot::{PoolSlot, UniformRing};
    use crate::render_gpu::state::{CpuRenderState, DrawMeshCache, GpuDrawList};
    use crate::render_gpu::tests::cpu_tests::{buffer_spec, compiled_with, emitter_id, gpu_particle};
    use acacia_core::engine::ToGlam;
    use acacia_core::{Matrix4x4, Vector3};
    use acacia_ecs::world::World;

    #[test]
    fn cpu_pool_upload_matches_and_releases_buffers() {
        let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
            return;
        };
        let mut pool = BufferPool::default();
        let effect = compiled_with(RenderMode::Trail, SortMode::None);
        let layout = PoolLayout {
            capacity: 8,
            trail: true,
            sorted: false,
        };
        let slot = PoolSlot::new_cpu(&gpu, &mut pool, layout, Arc::clone(&effect)).unwrap();
        let upload = render_cpu::CpuPoolUpload::new(slot);

        assert!(upload.matches(8, true, false));
        assert!(upload.matches(4, true, false));
        assert!(!upload.matches(9, true, false));
        assert!(!upload.matches(4, false, false));
        assert!(!upload.matches(4, true, true));

        upload.release(&mut pool);
        assert!(pool.warm_bytes() > 0);

        let main_slot = PoolSlot::new_cpu(&gpu, &mut pool, layout, Arc::clone(&effect)).unwrap();
        let child_slot = PoolSlot::new_cpu(&gpu, &mut pool, layout, effect).unwrap();
        let mut emitter = CpuEmitterSlot {
            main: Some(render_cpu::CpuPoolUpload::new(main_slot)),
            children: vec![Some(render_cpu::CpuPoolUpload::new(child_slot)), None],
        };
        assert!(emitter.pool_mut(None).is_some());
        assert!(emitter.pool_mut(Some(0)).is_some());
        assert!(emitter.pool_mut(Some(1)).is_none());

        let before = pool.warm_bytes();
        emitter.release(&mut pool);
        assert!(pool.warm_bytes() > before);
    }

    #[test]
    fn prepare_cpu_pool_handles_skips_reuse_uploads_and_sort_cache() {
        let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
            return;
        };
        let world = World::new();
        let mut pool = BufferPool::default();
        let mut ring = UniformRing::new(&gpu).unwrap();
        let mut cpu = CpuRenderState::default();
        let mut meshes = DrawMeshCache::default();
        let mut state = CpuDeviceState {
            pool: &mut pool,
            ring: &mut ring,
            cpu: &mut cpu,
            meshes: &mut meshes,
        };
        let ctx = render_cpu::CpuFrameContext {
            world: &world,
            gpu: &gpu,
            cameras: FrameCameras::of(&world),
        };
        let target = render_cpu::CpuPoolTarget {
            id: emitter_id(10),
            sub: None,
            emitter_position: Vector3::ZERO.to_glam(),
            sort_layer: SortLayer::new(0),
            sort_order: SortOrder::new(0),
        };

        let billboard = compiled_with(RenderMode::Billboard, SortMode::None);
        let trail = compiled_with(RenderMode::Trail, SortMode::None);
        let sorted = compiled_with(RenderMode::Billboard, SortMode::ByDistance);

        let mut entry = None;
        let mut draws = GpuDrawList::default();
        let mut sorts = Vec::new();
        let mut out = render_cpu::CpuFrameOutputs {
            draws: &mut draws,
            sorts: &mut sorts,
        };

        render_cpu::prepare_cpu_pool(
            &ctx,
            &mut state,
            &mut entry,
            &buffer_spec(Arc::clone(&billboard), 0, false, 0.0),
            target,
            &mut out,
        )
        .unwrap();
        assert!(entry.is_none());
        assert!(out.draws.items.is_empty());

        render_cpu::prepare_cpu_pool(
            &ctx,
            &mut state,
            &mut entry,
            &buffer_spec(Arc::clone(&trail), 2, false, 0.0),
            target,
            &mut out,
        )
        .unwrap();
        assert!(entry.is_none());
        assert!(out.draws.items.is_empty());

        let spec_a = buffer_spec(Arc::clone(&billboard), 2, false, 1.0);
        render_cpu::prepare_cpu_pool(&ctx, &mut state, &mut entry, &spec_a, target, &mut out).unwrap();
        assert_eq!(out.draws.items.len(), 1);
        let upload = entry.as_ref().unwrap();
        assert!(upload.initialized_alive);
        assert_eq!(words(&read_back(&gpu, &upload.pool.pool.alive, 8).unwrap()), [0, 1]);
        assert_eq!(
            words(&read_back(&gpu, &upload.pool.pool.indirect, INDIRECT_ARGS_SIZE).unwrap()),
            [6, 2, 0, 0, 0]
        );
        let first_bytes = read_back(&gpu, &upload.pool.pool.particles, PARTICLE_STRIDE * 2).unwrap();
        assert_eq!(first_bytes, bytemuck::cast_slice::<_, u8>(&spec_a.particles));

        let spec_b = buffer_spec(Arc::clone(&billboard), 2, false, 10.0);
        render_cpu::prepare_cpu_pool(&ctx, &mut state, &mut entry, &spec_b, target, &mut out).unwrap();
        let upload = entry.as_ref().unwrap();
        let updated_bytes = read_back(&gpu, &upload.pool.pool.particles, PARTICLE_STRIDE * 2).unwrap();
        assert_eq!(updated_bytes, bytemuck::cast_slice::<_, u8>(&spec_b.particles));

        let spec_c = buffer_spec(Arc::clone(&billboard), 1, false, 20.0);
        render_cpu::prepare_cpu_pool(&ctx, &mut state, &mut entry, &spec_c, target, &mut out).unwrap();
        let upload = entry.as_ref().unwrap();
        assert_eq!(
            words(&read_back(&gpu, &upload.pool.pool.indirect, INDIRECT_ARGS_SIZE).unwrap()),
            [6, 1, 0, 0, 0]
        );

        let mut trail_entry = None;
        let trail_a = buffer_spec(Arc::clone(&trail), 2, true, 3.0);
        render_cpu::prepare_cpu_pool(&ctx, &mut state, &mut trail_entry, &trail_a, target, &mut out).unwrap();
        let trail_b = buffer_spec(trail, 2, true, 9.0);
        render_cpu::prepare_cpu_pool(&ctx, &mut state, &mut trail_entry, &trail_b, target, &mut out).unwrap();
        let trail_bytes = read_back(
            &gpu,
            &trail_entry.as_ref().unwrap().pool.pool.trails,
            (trail_b.trails.len() * 16) as u64,
        )
        .unwrap();
        assert_eq!(trail_bytes, bytemuck::cast_slice::<_, u8>(&trail_b.trails));

        let zeroes = vec![0u8; trail_b.trails.len() * 16];
        gpu.write_buffer(&trail_entry.as_ref().unwrap().pool.pool.trails, 0, &zeroes)
            .unwrap();
        render_cpu::prepare_cpu_pool(&ctx, &mut state, &mut trail_entry, &trail_b, target, &mut out).unwrap();
        let cached_trail_bytes = read_back(
            &gpu,
            &trail_entry.as_ref().unwrap().pool.pool.trails,
            zeroes.len() as u64,
        )
        .unwrap();
        assert_eq!(cached_trail_bytes, zeroes);

        let mut sorted_entry = None;
        let sorted_a = buffer_spec(Arc::clone(&sorted), 2, false, 5.0);
        render_cpu::prepare_cpu_pool(&ctx, &mut state, &mut sorted_entry, &sorted_a, target, &mut out).unwrap();
        assert!(!sorted_entry.as_ref().unwrap().initialized_alive);
        assert_eq!(out.sorts.len(), 1);

        out.sorts.clear();
        render_cpu::prepare_cpu_pool(&ctx, &mut state, &mut sorted_entry, &sorted_a, target, &mut out).unwrap();
        assert!(out.sorts.is_empty());

        let sorted_b = buffer_spec(sorted, 2, false, 7.0);
        render_cpu::prepare_cpu_pool(&ctx, &mut state, &mut sorted_entry, &sorted_b, target, &mut out).unwrap();
        assert_eq!(out.sorts.len(), 1);

        out.sorts.clear();
        let moved_ctx = render_cpu::CpuFrameContext {
            world: &world,
            gpu: &gpu,
            cameras: FrameCameras {
                d3: Some(FrameCamera {
                    position: Vector3::new(10.0, 0.0, 0.0).to_glam(),
                    view_projection: Matrix4x4::IDENTITY.to_glam(),
                }),
                d2: None,
            },
        };
        render_cpu::prepare_cpu_pool(&moved_ctx, &mut state, &mut sorted_entry, &sorted_b, target, &mut out).unwrap();
        assert_eq!(out.sorts.len(), 1);
    }

    #[test]
    fn prepare_cpu_frames_manages_slots_children_and_releases_gone_emitters() {
        let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
            return;
        };
        let world = World::new();
        let mut pool = BufferPool::default();
        let mut ring = UniformRing::new(&gpu).unwrap();
        let mut cpu = CpuRenderState::default();
        let mut meshes = DrawMeshCache::default();
        let mut state = CpuDeviceState {
            pool: &mut pool,
            ring: &mut ring,
            cpu: &mut cpu,
            meshes: &mut meshes,
        };
        let cameras = FrameCameras::of(&world);
        let effect = compiled_with(RenderMode::Billboard, SortMode::None);

        let id_empty = emitter_id(1);
        let id_a = emitter_id(2);
        let id_b = emitter_id(3);

        let job_empty = render_cpu::CpuEmitterJob {
            id: id_empty,
            emitter_position: Vector3::ZERO.to_glam(),
            sort_layer: SortLayer::new(0),
            sort_order: SortOrder::new(0),
            main: None,
            children: Vec::new(),
        };
        let job_a = render_cpu::CpuEmitterJob {
            id: id_a,
            emitter_position: Vector3::ZERO.to_glam(),
            sort_layer: SortLayer::new(0),
            sort_order: SortOrder::new(0),
            main: Some(buffer_spec(Arc::clone(&effect), 1, false, 0.0)),
            children: vec![
                (0, buffer_spec(Arc::clone(&effect), 1, false, 1.0)),
                (2, buffer_spec(Arc::clone(&effect), 1, false, 2.0)),
            ],
        };
        let job_b_small = render_cpu::CpuEmitterJob {
            id: id_b,
            emitter_position: Vector3::ZERO.to_glam(),
            sort_layer: SortLayer::new(0),
            sort_order: SortOrder::new(0),
            main: None,
            children: vec![(0, buffer_spec(Arc::clone(&effect), 1, false, 3.0))],
        };

        let mut draws = GpuDrawList::default();
        let mut sorts = Vec::new();
        render_cpu::prepare_cpu_frames(
            &world,
            &gpu,
            &mut state,
            &[job_empty, job_a, job_b_small],
            cameras,
            &mut draws,
            &mut sorts,
        );
        assert!(!state.cpu.slots.contains_key(&id_empty));
        assert_eq!(state.cpu.slots[&id_a].children.len(), 3);
        assert_eq!(state.cpu.slots[&id_b].children.len(), 1);
        assert_eq!(draws.items.len(), 4);

        let job_a_fewer = render_cpu::CpuEmitterJob {
            id: id_a,
            emitter_position: Vector3::ZERO.to_glam(),
            sort_layer: SortLayer::new(0),
            sort_order: SortOrder::new(0),
            main: Some(buffer_spec(Arc::clone(&effect), 1, false, 0.0)),
            children: vec![(0, buffer_spec(Arc::clone(&effect), 1, false, 1.0))],
        };
        let job_b_grown = render_cpu::CpuEmitterJob {
            id: id_b,
            emitter_position: Vector3::ZERO.to_glam(),
            sort_layer: SortLayer::new(0),
            sort_order: SortOrder::new(0),
            main: None,
            children: vec![(2, buffer_spec(Arc::clone(&effect), 1, false, 4.0))],
        };
        draws.items.clear();
        render_cpu::prepare_cpu_frames(
            &world,
            &gpu,
            &mut state,
            &[job_a_fewer, job_b_grown],
            cameras,
            &mut draws,
            &mut sorts,
        );
        assert_eq!(state.cpu.slots[&id_a].children.len(), 3);
        assert_eq!(state.cpu.slots[&id_b].children.len(), 3);

        render_cpu::prepare_cpu_frames(&world, &gpu, &mut state, &[], cameras, &mut draws, &mut sorts);
        assert!(state.cpu.slots.is_empty());
        assert!(state.pool.warm_bytes() > 0);

        let mut oversized_main = buffer_spec(Arc::clone(&effect), 1, false, 0.0);
        oversized_main
            .particles
            .resize(crate::buffer::MAX_PARTICLE_CAPACITY as usize + 1, gpu_particle(0.0));
        let id_fail = emitter_id(4);
        let job_fail = render_cpu::CpuEmitterJob {
            id: id_fail,
            emitter_position: Vector3::ZERO.to_glam(),
            sort_layer: SortLayer::new(0),
            sort_order: SortOrder::new(0),
            main: Some(oversized_main),
            children: vec![(0, buffer_spec(effect, 1, false, 1.0))],
        };
        draws.items.clear();
        render_cpu::prepare_cpu_frames(&world, &gpu, &mut state, &[job_fail], cameras, &mut draws, &mut sorts);
        assert!(draws.items.is_empty());
        assert!(!state.cpu.slots.contains_key(&id_fail));
    }
}

mod async_pipelines {
    use std::sync::Arc;

    use acacia_ecs::world::World;
    use acacia_render::target_settings::RenderTargetSettings;
    use acacia_shader::{ShaderLibrary, ShaderVariantCache};

    use crate::render::gpu_draw::{GpuPipelinesState, gpu_emitter_bind_group_layout};
    use crate::render::resources::VfxRenderResources;
    use crate::render_gpu::compute::take_gpu_state;
    use crate::render_gpu::state::GpuParticlesUnavailable;

    fn gpu_shader_library(gpu: &acacia_gpu::GpuDevice) -> ShaderLibrary {
        let backend = match gpu.backend().id {
            id if id == acacia_rhi::BackendId::METAL => acacia_core::ShaderBackend::Metal,
            id if id == acacia_rhi::BackendId::WGPU => acacia_core::ShaderBackend::Wgpu,
            _ => acacia_core::ShaderBackend::Ash,
        };
        acacia_shader_aot::build_shader_library(
            &[
                ("acacia-render", &[acacia_render::shader_registry::KEYED_SORT_VARIANTS]),
                ("acacia-vfx", crate::shader_registry::SHADER_VARIANT_SETS),
            ],
            &[backend],
        )
        .expect("the particle and sort shaders bake")
    }

    #[test]
    fn ensure_gpu_pipelines_leaves_state_unbuilt_on_pending_compilation_then_builds() {
        let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
            return;
        };
        let gpu_async = gpu.clone().with_pipeline_waiting(false);
        let shaders = gpu_shader_library(&gpu);
        let settings = RenderTargetSettings::default();
        let mut resources =
            VfxRenderResources::new(&gpu_async, &shaders, settings.hdr_format, settings.depth_format, 1).unwrap();
        let emitter_layout = gpu_emitter_bind_group_layout(&gpu_async).unwrap();

        let compiler = acacia_gpu_test_support::CompilerBlock::new();
        {
            let _rendering = acacia_gpu::PipelineCache::rendering();
            resources.ensure_gpu_pipelines(&gpu_async, &shaders, &emitter_layout);
        }
        assert!(matches!(resources.gpu_pipelines, GpuPipelinesState::Unbuilt));
        compiler.release();

        resources.ensure_gpu_pipelines(&gpu, &shaders, &emitter_layout);
        assert!(matches!(resources.gpu_pipelines, GpuPipelinesState::Built(_)));

        let mut broken_resources = VfxRenderResources::new(
            &gpu,
            &ShaderLibrary::default(),
            settings.hdr_format,
            settings.depth_format,
            1,
        )
        .unwrap();
        broken_resources.ensure_gpu_pipelines(&gpu, &ShaderLibrary::default(), &emitter_layout);
        assert!(matches!(broken_resources.gpu_pipelines, GpuPipelinesState::Failed(_)));
    }

    #[test]
    fn take_gpu_state_does_not_disable_gpu_particles_while_compilation_is_pending() {
        let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
            return;
        };
        let gpu_async = gpu.clone().with_pipeline_waiting(false);
        let shaders = Arc::new(gpu_shader_library(&gpu));

        let mut world = World::new();
        world.insert_resource(ShaderVariantCache::new(shaders));

        let compiler = acacia_gpu_test_support::CompilerBlock::new();
        let pending = {
            let _rendering = acacia_gpu::PipelineCache::rendering();
            take_gpu_state(&mut world, &gpu_async, true)
        };
        assert!(pending.is_none());
        assert!(world.get_resource::<GpuParticlesUnavailable>().is_none());
        compiler.release();

        let ready = take_gpu_state(&mut world, &gpu, true);
        assert!(ready.is_some());
        assert!(world.get_resource::<GpuParticlesUnavailable>().is_none());

        let mut broken_world = World::new();
        broken_world.insert_resource(ShaderVariantCache::new(Arc::new(ShaderLibrary::default())));
        let failed = take_gpu_state(&mut broken_world, &gpu, true);
        assert!(failed.is_none());
        assert!(broken_world.get_resource::<GpuParticlesUnavailable>().is_some());
    }
}
