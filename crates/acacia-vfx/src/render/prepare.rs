/// `PreRender`: build (or rebuild on format change) [`VfxRenderResources`].
/// Silent no-op without a `GpuDevice`. Runs before the view-uniform and
/// instance-upload prep systems (which depend on these resources) and before
/// the `Render` phase that executes the billboard pass.
pub fn prepare_vfx_render_resources_system(world: &mut World) {
    let (color_format, depth_format, sample_count) = target_formats(world);

    if let Some(existing) = world.get_resource::<VfxRenderResources>() {
        if existing.matches(color_format, depth_format, sample_count) {
            return;
        }
    }
    let Some(gpu) = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone()) else {
        return;
    };
    let Some(shaders) = world
        .get_resource::<ShaderVariantCache>()
        .map(|cache| Arc::clone(cache.library()))
    else {
        return;
    };
    match VfxRenderResources::new(&gpu, &shaders, color_format, depth_format, sample_count) {
        Ok(resources) => world.insert_resource(resources),
        Err(error) => tracing::error!(%error, "failed to initialize VFX render resources"),
    }
}

/// `PreRender`: pick the active 3D and 2D cameras and write their view
/// uniforms. Creates [`VfxViewBuffer`] lazily once [`VfxRenderResources`]
/// exists.
pub fn prepare_vfx_view_uniform_system(world: &mut World) {
    if world.get_resource::<VfxViewBuffer>().is_none() {
        let Some(gpu) = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone()) else {
            return;
        };
        let buffer = {
            let Some(resources) = world.get_resource::<VfxRenderResources>() else {
                return;
            };
            VfxViewBuffer::new(&gpu, &resources.view_bgl)
        };
        match buffer {
            Ok(buffer) => world.insert_resource(buffer),
            Err(error) => {
                tracing::error!(%error, "failed to initialize VFX view buffer");
                return;
            }
        }
    }

    let Some(gpu) = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone()) else {
        return;
    };
    let Some(view) = world.get_resource::<VfxViewBuffer>() else {
        return;
    };

    #[cfg(feature = "particles3d")]
    if let Some((_, camera, transform)) = main_camera3d(world) {
        let uniform = build_view_uniform(&camera, &transform);
        if let Err(error) = gpu.write_buffer(&view.buffer_3d, 0, bytemuck::bytes_of(&uniform)) {
            tracing::warn!(%error, "failed to update VFX 3D view buffer");
        }
    }

    #[cfg(feature = "particles2d")]
    {
        if let Some((camera, camera_pos)) = active_camera_2d(world) {
            let screen = world
                .get_resource::<ScreenSize>()
                .map(|screen| *screen)
                .unwrap_or_default();
            let ppu = world
                .get_resource::<PixelsPerUnit>()
                .map(|ppu| *ppu)
                .unwrap_or_default();
            let uniform = build_view_uniform_2d(&camera, camera_pos, &screen, &ppu);
            if let Err(error) = gpu.write_buffer(&view.buffer_2d, 0, bytemuck::bytes_of(&uniform)) {
                tracing::warn!(%error, "failed to update VFX 2D view buffer");
            }
        }
    }
}

/// The camera an emitter's dimension renders through, as the prep needs it.
#[derive(Clone, Copy)]
struct PrepCamera {
    /// World-space position (sorting).
    position: Vec3,
    /// View axis (trail ribbons widen across it).
    facing: Vec3,
}

/// One particle buffer to stage for drawing: an emitter's own particles or
/// one sub-emitter's.
struct EmitterStage<'a, V: SimVec> {
    key: EmitterKey,
    particles: &'a ParticleBuffer<V>,
    /// The emitter whose frame `particles` may be stored in; `None` for
    /// sub-emitter particles, which always live in world space.
    core: Option<&'a EmitterCore<V>>,
    effect: &'a ParticleEffect,
    effect_id: AssetId,
    /// The compiled effect, when the draw needs it (trail width).
    compiled: Option<&'a CompiledEffect>,
    /// The parameters the effect's values read.
    parameters: &'a [glam::Vec4],
    emitter_pos: Vec3,
    sorting_order: i32,
    /// The instance count the emitter's buffer is allocated for.
    capacity: u32,
}

/// Move the instances of an emitter whose particles live in its own frame
/// into world space, using the emitter's transform at its last step.
fn instances_to_world<V: SimVec>(core: &EmitterCore<V>, instances: &mut [ParticleInstance3D]) {
    if !core.local {
        return;
    }
    for instance in instances {
        let position = V::from_vec3(Vec3::from_array(instance.position));
        let velocity = V::from_vec3(Vec3::from_array(instance.velocity));
        instance.position = core.position_to_world(position).to_vec3().to_array();
        instance.velocity = core.vector_to_world(velocity).to_vec3().to_array();
    }
}

/// The compiled form of a resolved effect whose draw needs one (a trail's
/// width along the ribbon), `None` for every other draw.
fn trail_program(
    cache: &mut CompiledEffectCache,
    id: AssetId,
    resolved: Option<&Arc<ParticleEffect>>,
) -> Option<Arc<CompiledEffect>> {
    let effect = resolved?;
    (effect.render.mode == RenderMode::Trail).then(|| cache.get(id, effect))
}

/// Build one particle buffer's instances (and ribbon), in the effect's draw
/// order, and record how it draws.
fn stage_emitter<V: SimVec>(
    scratch: &mut VfxInstancePrepScratch,
    stage: &EmitterStage<'_, V>,
    camera: PrepCamera,
) {
    let render = &stage.effect.render;
    let draw = draw_for_effect(stage.effect, stage.effect_id, &mut scratch.warned_meshless);
    let mut order = std::mem::take(&mut scratch.order);
    let mut spare = std::mem::take(&mut scratch.spare);
    let upload = scratch.next_upload(stage.key);
    instance::build_instances_into(
        stage.particles,
        sheet_grid(stage.effect),
        &mut upload.instances,
    );
    if let Some(core) = stage.core {
        instances_to_world(core, &mut upload.instances);
    }
    let ages = stage.particles.ages();
    if particle_draw_order(
        render.sort,
        &upload.instances,
        ages,
        camera.position,
        &mut order,
    ) {
        apply_draw_order(&mut upload.instances, &order, &mut spare);
    }
    upload.draw = draw;
    upload.blend = render.blend;
    upload.uniform = VfxDrawUniform::for_render(render);
    upload.rank = DrawRank {
        sorting_order: stage.sorting_order,
        depth: emitter_sort_depth(render.sort, stage.emitter_pos, camera.position),
    };
    // The authored texture the draw loop binds for this emitter (uploaded
    // separately by the texture prep system).
    upload.texture = effect_texture(stage.effect);
    // Buffer capacity tracks the emitter's effective cap, so a single
    // allocation serves the emitter's lifetime.
    upload.max_particles = stage.capacity.max(upload.instances.len() as u32);
    if draw == EmitterDraw::Trail {
        let seeds = stage.particles.seeds();
        let width = |p: usize, t: f32| match stage.compiled {
            Some(compiled) => compiled.trail_width.eval(
                t,
                ParticleRandom::new(seeds[p]),
                channel::TRAIL_WIDTH,
                EvalContext {
                    luts: &compiled.luts,
                    parameters: stage.parameters,
                },
            ),
            None => 1.0,
        };
        let to_world = |sample: V| {
            stage
                .core
                .map_or(sample, |core| core.position_to_world(sample))
        };
        let style = TrailStyle {
            facing: camera.facing,
            width: &width,
            order: &order,
            to_world: &to_world,
        };
        build_trail_ribbons(
            stage.particles,
            &style,
            &mut upload.vertices,
            &mut upload.indices,
        );
    }
    scratch.order = order;
    scratch.spare = spare;
    scratch.live.insert(stage.key);
}

/// Stage every CPU emitter of one dimension, and its sub-emitters.
///
/// A macro rather than a generic function because the 3D and 2D components
/// share no trait: both are generated by the same `define_emitter!`, so the
/// calls below resolve on either.
macro_rules! stage_emitters {
    (
        $world:expr, $scratch:expr, $cache:expr, $component:ty,
        key: $key:path, sub_key: $sub_key:path,
        camera: $camera:expr, mask: $mask:expr, position: $position:expr $(,)?
    ) => {{
        let world: &World = $world;
        let emitter_tid = ComponentTypeId::of::<$component>();
        for table in world.archetypes().tables(IncludeInactive) {
            if !table.has_component(emitter_tid) {
                continue;
            }
            for (_, entity) in table.rows(IncludeInactive) {
                let Some(emitter) = world.get_component::<$component>(entity) else {
                    continue;
                };
                if emitter.backend != ParticleBackend::Cpu {
                    continue;
                }
                // The emitter exists (it's a CPU emitter we track), so it must
                // not be dropped from the cache even if it has nothing to
                // draw. Its sub-emitter buffers are cached the same way.
                let key = $key(entity);
                $scratch.existing.insert(key);
                let subs = emitter.sub_emitter_states();
                for index in 0..subs.len() as u32 {
                    $scratch.existing.insert($sub_key(entity, index));
                }
                // Inactive or disabled emitters, and emitters on a layer the
                // particle camera does not show, keep their cached buffers but
                // draw nothing.
                if emitter.state() == EmitterState::Stopped
                    || !world.is_active_in_hierarchy(entity)
                    || !world.is_component_enabled::<$component>(entity)
                    || !emitter_on_camera_layers(world, entity, $mask)
                {
                    continue;
                }
                let emitter_pos: Vec3 = $position(entity);
                if emitter.particle_count() > 0 {
                    let resolved = try_resolve_effect_ref(world, emitter.effect);
                    let effect = resolved.clone().unwrap_or_else(default_effect);
                    let id = emitter.effect.id();
                    let compiled = trail_program($cache, id, resolved.as_ref());
                    let stage = EmitterStage {
                        key,
                        particles: emitter.particles(),
                        core: Some(emitter.core()),
                        effect: &effect,
                        effect_id: id,
                        compiled: compiled.as_deref(),
                        parameters: &emitter.core().parameters,
                        emitter_pos,
                        sorting_order: emitter.sorting_order,
                        capacity: emitter
                            .particles()
                            .capacity()
                            .max(emitter.effective_capacity(&effect)),
                    };
                    stage_emitter(&mut $scratch, &stage, $camera);
                }
                // Released sub-emitter particles draw from their own child
                // effect: its texture, its sheet grid, its blend and sort.
                for (index, sub) in subs.iter().enumerate() {
                    if sub.particles().count() == 0 {
                        continue;
                    }
                    let resolved = try_resolve_effect_ref(world, sub.effect());
                    let child = resolved.clone().unwrap_or_else(default_effect);
                    let id = sub.effect().id();
                    let compiled = trail_program($cache, id, resolved.as_ref());
                    let stage = EmitterStage {
                        key: $sub_key(entity, index as u32),
                        particles: sub.particles(),
                        core: None,
                        effect: &child,
                        effect_id: id,
                        compiled: compiled.as_deref(),
                        parameters: compiled
                            .as_deref()
                            .map_or(&[][..], |compiled| &compiled.default_parameters[..]),
                        emitter_pos,
                        sorting_order: emitter.sorting_order,
                        capacity: sub.particles().capacity(),
                    };
                    stage_emitter(&mut $scratch, &stage, $camera);
                }
            }
        }
    }};
}

/// `PreRender`: for every CPU 3D or 2D particle emitter that is playing,
/// finishing or paused with live particles, build its instance list in the
/// effect's draw order and upload it into that emitter's cached GPU buffer.
///
/// Runs in `PreRender`, after the `Update`-phase simulation systems, so the
/// uploaded instance buffers reflect *this* frame's particle state (positions,
/// counts) rather than the previous frame's — particles spawned this frame are
/// visible the same frame instead of one frame late.
///
/// Emitters on a render layer the particle camera's culling mask excludes
/// draw nothing (see [`emitter_on_camera_layers`]).
pub fn prepare_vfx_instances_system(world: &mut World) {
    if world.get_resource::<VfxRenderResources>().is_none() {
        return;
    }
    let Some(gpu) = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone()) else {
        return;
    };

    // Collect the work first (immutable world borrow), then upload (needs the
    // resources mutably + the queue). The scratch resource keeps the upload
    // lists and per-emitter instance vectors allocated across frames; the
    // compiled-effect cache is shared with the simulation.
    let mut scratch = world
        .remove_resource::<VfxInstancePrepScratch>()
        .unwrap_or_default();
    let mut cache = world
        .remove_resource::<CompiledEffectCache>()
        .unwrap_or_default();
    scratch.begin_frame();

    #[cfg(feature = "particles3d")]
    {
        let camera = main_camera3d(world).map_or(
            PrepCamera {
                position: Vec3::ZERO,
                facing: Vec3::Z,
            },
            |(_, _, xf)| PrepCamera {
                position: camera_world_position(&xf),
                facing: camera_facing(&xf),
            },
        );
        let mask = vfx_camera_mask_3d(world);
        let position = |entity| {
            world
                .get_component::<GlobalTransform3D>(entity)
                .map_or(Vec3::ZERO, |transform| transform.position)
        };
        stage_emitters!(
            world, scratch, &mut cache, ParticleSystem3D,
            key: EmitterKey::three_d, sub_key: EmitterKey::three_d_sub,
            camera: camera, mask: mask, position: position,
        );
        let view = GpuStageView {
            dimension: ParticleDimension::D3,
            key: EmitterKey::three_d,
            sub_key: EmitterKey::three_d_sub,
            camera: camera.position,
        };
        stage_gpu_draws(world, &mut scratch, &view);
    }

    #[cfg(feature = "particles2d")]
    {
        // The 2D view uniform pins right = +X and up = +Y, so the 2D view
        // axis is always +Z and ribbons widen inside the z = 0 sprite plane.
        let camera = PrepCamera {
            position: active_camera_2d(world)
                .map(|(_, pos)| camera2d_world_position(pos))
                .unwrap_or(Vec3::ZERO),
            facing: Vec3::Z,
        };
        let mask = vfx_camera_mask_2d(world);
        let position = |entity| {
            world
                .get_component::<acacia_ecs::GlobalTransform2D>(entity)
                .map_or(Vec3::ZERO, |transform| {
                    camera2d_world_position(transform.position)
                })
        };
        stage_emitters!(
            world, scratch, &mut cache, ParticleSystem2D,
            key: EmitterKey::two_d, sub_key: EmitterKey::two_d_sub,
            camera: camera, mask: mask, position: position,
        );
        let view = GpuStageView {
            dimension: ParticleDimension::D2,
            key: EmitterKey::two_d,
            sub_key: EmitterKey::two_d_sub,
            camera: camera.position,
        };
        stage_gpu_draws(world, &mut scratch, &view);
    }
    world.insert_resource(cache);

    // Upload phase: take the resources out, write buffers, reconcile stale
    // draw counts, put them back. We must run even when `uploads` is empty:
    // an emitter that just stopped or drained this frame leaves a non-zero
    // cached count whose buffer the draw loop would otherwise replay forever
    // (ghost particles). Skip only when there is genuinely nothing cached and
    // nothing to upload.
    let mut resources = world
        .remove_resource::<VfxRenderResources>()
        .expect("VfxRenderResources confirmed present above");
    #[cfg(any(feature = "particles2d", feature = "particles3d"))]
    {
        if !scratch.gpu.is_empty() {
            if let Some(shaders) = world
                .get_resource::<ShaderVariantCache>()
                .map(|cache| Arc::clone(cache.library()))
            {
                resources.ensure_gpu_pipelines(&gpu, &shaders);
            }
        }
        resources.set_gpu_draws(&scratch.gpu);
    }
    if scratch.active_uploads_empty()
        && resources.emitter_instances.is_empty()
        && !resources.has_staged_gpu_draws()
    {
        resources.draw_order.clear();
        world.insert_resource(resources);
        world.insert_resource(scratch);
        return;
    }
    // Reused across the mesh uploads in this loop; a mesh is copied out of its
    // asset only when the emitter's mesh id actually changes, so these stay
    // empty on the common frame.
    #[cfg(feature = "particles3d")]
    let mut mesh_vertices: Vec<VfxGeometryVertex> = Vec::new();
    #[cfg(feature = "particles3d")]
    let mut mesh_indices: Vec<u32> = Vec::new();
    for up in scratch.active_uploads() {
        match resources.ensure_emitter_buffer(&gpu, up.key, up.max_particles) {
            Ok(entry) => {
                entry.texture = up.texture;
                entry.draw = up.draw;
                entry.blend = up.blend;
                match gpu.write_buffer(&entry.buffer, 0, bytemuck::cast_slice(&up.instances)) {
                    Ok(_) => entry.count = up.instances.len() as u32,
                    Err(error) => tracing::warn!(%error, "failed to upload VFX instances"),
                }
            }
            Err(error) => {
                tracing::warn!(%error, "failed to allocate VFX instance buffer");
                continue;
            }
        }
        match up.draw {
            EmitterDraw::Billboard => resources.clear_geometry(up.key),
            // Ribbons follow live particle history, so they are rebuilt and
            // re-uploaded every frame.
            EmitterDraw::Trail => {
                resources.upload_geometry(&gpu, up.key, &up.vertices, &up.indices, None)
            }
            // A mesh is static: upload it the first time this emitter names it
            // (and again only if it names a different one).
            EmitterDraw::Mesh(mesh) => {
                #[cfg(feature = "particles3d")]
                if resources.geometry_source(up.key) != Some(mesh)
                    && resolve_mesh_geometry(world, mesh, &mut mesh_vertices, &mut mesh_indices)
                {
                    resources.upload_geometry(
                        &gpu,
                        up.key,
                        &mesh_vertices,
                        &mesh_indices,
                        Some(mesh),
                    );
                }
                #[cfg(not(feature = "particles3d"))]
                {
                    let _ = mesh;
                }
            }
        }
    }
    // Record the draw order with each emitter's draw uniform, then zero draw
    // counts for stopped/drained emitters and drop entries for emitters that
    // no longer exist, so the draw loop only ever issues draws for buffers
    // uploaded this frame.
    resources.set_draw_order(&gpu, &scratch.draw_order());
    resources.reconcile_draw_counts(&scratch.live, &scratch.existing);
    world.insert_resource(resources);
    world.insert_resource(scratch);
}
