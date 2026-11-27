/// Build [`VfxRenderResources`] lazily or when the output format changes.
/// Silent no-op without a `GpuDevice`. Runs before the view-uniform and
/// instance-upload prep systems (which depend on these resources) and before
/// the `Render` phase that executes the billboard pass.
pub fn prepare_vfx_render_resources_system(world: &mut World) {
    let (color_format, depth_format, sample_count) = target_formats(world);

    if let Some(existing) = world.get_resource::<VfxRenderResources>()
        && existing.matches(color_format, depth_format, sample_count)
    {
        return;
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

/// Write particle view uniforms for the output being prepared. Creates
/// [`VfxViewBuffer`] once [`VfxRenderResources`] is ready.
pub fn prepare_vfx_view_uniform_system(world: &mut World) {
    let Some(gpu) = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone()) else {
        return;
    };
    let Some(layout) = world.get_resource::<VfxRenderResources>()
        .map(|resources| resources.view_bgl.clone()) else {
        return;
    };
    let mut view = world.remove_resource::<VfxViewBuffer>()
        .filter(|view| view.layout == layout)
        .unwrap_or_else(|| VfxViewBuffer::new(&layout));
    if let Some(registry) = world.get_resource::<VfxViewRegistry>() {
        for registered in &registry.entries {
            let entry = view.entries.entry(registered.dimension).or_insert_with(|| VfxViewEntry {
                buffer: acacia_gpu::StreamedBuffer::new(
                    "acacia.particles.view_uniform", acacia_gpu::api::BufferUsages::UNIFORM,
                ),
                bind_group: None,
            });
            let uniform = (registered.descriptor.uniform)(world)
                .or_else(|| entry.bind_group.is_none().then(VfxViewUniform::zeroed));
            if let Some(uniform) = uniform {
                match upload_view(&gpu, &entry.buffer, &layout, &uniform) {
                    Ok(group) => entry.bind_group = Some(group),
                    Err(error) => tracing::warn!(%error, "failed to update VFX view buffer"),
                }
            }
        }
    }
    world.insert_resource(view);
}

/// One particle buffer to stage for drawing: an emitter's own particles or
/// one sub-emitter's.
struct EmitterStage<'a, V: SimVec, E: ParticleEvents> {
    key: EmitterKey,
    particles: &'a ParticleBuffer<V>,
    /// The emitter whose frame `particles` may be stored in; `None` for
    /// sub-emitter particles, which always live in world space.
    core: Option<&'a EmitterCore<V, E>>,
    effect: &'a ParticleEffect,
    effect_id: AssetId,
    /// The compiled effect, when the draw needs it (trail width).
    compiled: Option<&'a CompiledEffect>,
    /// The parameters the effect's values read.
    parameters: &'a [glam::Vec4],
    emitter_pos: Vec3,
    sorting_order: i32,
}

/// Move the instances of an emitter whose particles live in its own frame
/// into world space, using the emitter's transform at its last step.
fn instances_to_world<V: SimVec, E: ParticleEvents>(core: &EmitterCore<V, E>, instances: &mut [ParticleInstance3D]) {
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
fn stage_emitter<V: SimVec, E: ParticleEvents>(
    scratch: &mut VfxInstancePrepScratch,
    stage: &EmitterStage<'_, V, E>,
    camera: VfxViewCamera,
    mesh_source: Option<&VfxMeshSource>,
) {
    let render = &stage.effect.render;
    let draw = draw_for_effect(
        stage.effect,
        stage.effect_id,
        mesh_source,
        &mut scratch.warned_meshless,
    );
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

fn stage_emitters<C: ParticleSystemComponent>(
    world: &World,
    scratch: &mut VfxInstancePrepScratch,
    cache: &mut CompiledEffectCache,
    camera: VfxViewCamera,
    position: fn(&World, Entity) -> Vec3,
) {
    world.query_each::<(Entity, &C), IncludeInactive, ()>(|(activity, (entity, emitter))| {
        let key = EmitterKey::new(entity, C::Vec::DIMENSION);
        scratch.existing.insert(key);
        let subs = emitter.sub_emitter_states();
        for index in 0..subs.len() as u32 {
            scratch.existing.insert(key.with_sub(index));
        }
        if crate::emitter::system::state(emitter) == EmitterState::Stopped
            || !activity.is_active()
            || !emitter_on_camera_layers(world, entity, camera.mask)
        {
            return;
        }
        let emitter_pos = position(world, entity);
        if crate::emitter::system::particle_count(emitter) > 0 {
            let effect_ref = emitter.effect_ref();
            let resolved = try_resolve_effect_ref(world, effect_ref);
            let effect = resolved.clone().unwrap_or_else(default_effect);
            let id = effect_ref.id();
            let compiled = trail_program(cache, id, resolved.as_ref());
            let stage = EmitterStage::<C::Vec, C::Events> {
                key,
                particles: emitter.particles(),
                core: Some(emitter.core()),
                effect: &effect,
                effect_id: id,
                compiled: compiled.as_deref(),
                parameters: &emitter.core().parameters,
                emitter_pos,
                sorting_order: emitter.sorting_order(),
            };
            stage_emitter(
                scratch,
                &stage,
                camera,
                world.get_resource::<VfxMeshSource>().as_deref(),
            );
        }
        for (index, sub) in subs.iter().enumerate() {
            if sub.particles().count() == 0 {
                continue;
            }
            let resolved = try_resolve_effect_ref(world, sub.effect());
            let child = resolved.clone().unwrap_or_else(default_effect);
            let id = sub.effect().id();
            let compiled = trail_program(cache, id, resolved.as_ref());
            let stage = EmitterStage::<C::Vec, C::Events> {
                key: key.with_sub(index as u32),
                particles: sub.particles(),
                core: None,
                effect: &child,
                effect_id: id,
                compiled: compiled.as_deref(),
                parameters: compiled.as_deref()
                    .map_or(&[][..], |compiled| &compiled.default_parameters[..]),
                emitter_pos,
                sorting_order: emitter.sorting_order(),
            };
            stage_emitter(
                scratch,
                &stage,
                camera,
                world.get_resource::<VfxMeshSource>().as_deref(),
            );
        }
    });
}

/// For every CPU 3D or 2D particle emitter that is playing,
/// finishing or paused with live particles, build its instance list in the
/// effect's draw order and upload it into that emitter's cached GPU buffer.
///
/// Runs for each output after this frame's simulation, so its instances use
/// current particle state and the camera's draw order.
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

    if let Some(registry) = world.get_resource::<VfxViewRegistry>() {
        for view in &registry.entries {
            (view.stage)(world, &mut scratch, &mut cache, view);
        }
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
    {
        if !scratch.gpu.is_empty()
            && let Some(shaders) = world
                .get_resource::<ShaderVariantCache>()
                .map(|cache| Arc::clone(cache.library()))
            && let Some(state) = world.get_resource::<GpuParticleState>()
        {
            resources.ensure_gpu_pipelines(&gpu, &shaders, state.draw_layout());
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
    let mut mesh_vertices: Vec<VfxGeometryVertex> = Vec::new();
    let mut mesh_indices: Vec<u32> = Vec::new();
    for up in scratch.active_uploads() {
        let entry = resources.ensure_emitter_buffer(up.key);
        entry.count = 0;
        entry.texture = up.texture;
        entry.draw = up.draw;
        entry.blend = up.blend;
        match entry
            .streamed
            .upload(&gpu, bytemuck::cast_slice(&up.instances))
        {
            Ok(buffer) => {
                entry.buffer = Some(buffer);
                entry.count = up.instances.len() as u32;
            }
            Err(error) => {
                tracing::warn!(%error, "failed to upload VFX instances");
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
