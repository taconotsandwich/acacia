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

/// `PreRender`: pick the active 3D camera and write the view uniform.
/// Creates [`VfxViewBuffer`] lazily once [`VfxRenderResources`] exists. Runs
/// in `PreRender` (after `Update`-phase simulation) so the per-frame stretch
/// factor reflects this frame's live particle state.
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
        let uniform = build_view_uniform(&camera, &transform, max_active_stretch_3d(world));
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
            let uniform = build_view_uniform_2d(
                &camera,
                camera_pos,
                &screen,
                &ppu,
                max_active_stretch_2d(world),
            );
            if let Err(error) = gpu.write_buffer(&view.buffer_2d, 0, bytemuck::bytes_of(&uniform)) {
                tracing::warn!(%error, "failed to update VFX 2D view buffer");
            }
        }
    }
}

/// Record what an emitter draws and, for a ribbon, build this frame's strip
/// from its particles' recorded position history.
///
/// A mesh draw stages nothing here: its vertices come from the asset, not from
/// per-frame particle state, so the upload phase reads them straight out of the
/// resolved mesh instead of copying them through the scratch buffers.
fn stage_geometry<V: ParticleVec>(
    upload: &mut VfxInstanceUpload,
    draw: EmitterDraw,
    particles: &ParticleBuffer<V>,
    facing: Vec3,
) {
    upload.draw = draw;
    if draw == EmitterDraw::Trail {
        crate::geometry::build_trail_geometry(
            particles,
            facing,
            &mut upload.vertices,
            &mut upload.indices,
        );
    }
}

/// Move the instances of an emitter whose particles live in its own frame
/// into world space, using the emitter's transform at its last step.
fn instances_to_world<V: SimVec>(core: &EmitterCore<V>, instances: &mut [ParticleInstance3D]) {
    if !core.local {
        return;
    }
    for instance in instances {
        let position = V::from_vec3(Vec3::from_array(instance.position));
        instance.position = core.position_to_world(position).to_vec3().to_array();
    }
}

/// `PreRender`: for every CPU 3D or 2D particle emitter that is playing/paused with
/// live particles, build a (optionally sorted) instance list and upload it
/// into that emitter's cached GPU buffer.
///
/// Runs in `PreRender`, after the `Update`-phase simulation systems, so the
/// uploaded instance buffers reflect *this* frame's particle state (positions,
/// counts) rather than the previous frame's — particles spawned this frame are
/// visible the same frame instead of one frame late.
///
/// Sorting:
/// * [`SortMode::ByDistance`] → particles back-to-front by camera distance
///   (correct alpha blending), and the emitter sorts against the other sorted
///   emitters by its own distance.
/// * `OldestFirst` / `YoungestFirst` → the emitter sorts against the other
///   sorted emitters by its own distance; its particles keep storage order.
/// * `None` → drawn before every sorted emitter, in a stable order.
///
/// Emitters on a render layer the particle camera's culling mask excludes
/// draw nothing (see [`emitter_on_camera_layers`]).
pub fn prepare_vfx_instances_system(world: &mut World) {
    if world.get_resource::<VfxRenderResources>().is_none() {
        return;
    }
    if world.get_resource::<GpuDevice>().is_none() {
        return;
    }

    let gpu = world
        .get_resource::<GpuDevice>()
        .expect("GpuDevice confirmed present above")
        .clone();
    #[cfg(feature = "particles3d")]
    let (camera_pos_3d, camera_facing_3d) = main_camera3d(world)
        .map(|(_, _, xf)| (camera_world_position(&xf), camera_facing(&xf)))
        .unwrap_or((Vec3::ZERO, Vec3::Z));
    #[cfg(feature = "particles2d")]
    let camera_pos_2d = active_camera_2d(world)
        .map(|(_, pos)| camera2d_world_position(pos))
        .unwrap_or(Vec3::ZERO);
    #[cfg(feature = "particles3d")]
    let camera_mask_3d = vfx_camera_mask_3d(world);
    #[cfg(feature = "particles2d")]
    let camera_mask_2d = vfx_camera_mask_2d(world);
    // The 2D view uniform pins right = +X and up = +Y, so the 2D view axis is
    // always +Z and ribbons widen inside the z = 0 sprite plane.
    #[cfg(feature = "particles2d")]
    let camera_facing_2d = Vec3::Z;

    let mut scratch = world
        .remove_resource::<VfxInstancePrepScratch>()
        .unwrap_or_default();
    scratch.begin_frame();

    // Collect the work first (immutable world borrow), then upload (needs the
    // resources mutably + the queue). Two-phase to satisfy the borrow checker
    // and keep the world reads cheap. The scratch resource keeps the upload
    // lists and per-emitter instance vectors allocated across frames.
    // Every CPU emitter that still exists this frame (any state). Used to drop
    // cache entries for despawned / component-removed emitters so their GPU
    // buffers don't leak.
    // Emitters that produced instances this frame (the only ones that should
    // be drawn). Everything cached but absent here gets its draw count zeroed.

    #[cfg(feature = "particles3d")]
    {
        let emitter_tid = ComponentTypeId::of::<ParticleSystem3D>();
        for table in world.archetypes().tables(IncludeInactive) {
            if !table.has_component(emitter_tid) {
                continue;
            }
            for (_, entity) in table.rows(IncludeInactive) {
                let Some(emitter) = world.get_component::<ParticleSystem3D>(entity) else {
                    continue;
                };
                if emitter.effective_backend() != ParticleBackend::Cpu {
                    continue;
                }
                let key = EmitterKey::three_d(entity);
                // The emitter exists (it's a CPU emitter we track), so it must not
                // be dropped from the cache even if it has nothing to draw. Its
                // sub-emitter buffers are cached per emitter the same way.
                scratch.existing.insert(key);
                for index in 0..emitter.sub_emitter_states().len() as u32 {
                    scratch
                        .existing
                        .insert(EmitterKey::three_d_sub(entity, index));
                }
                // Inactive or disabled emitters, and emitters on a layer the
                // particle camera does not show, keep their cached buffers but
                // draw nothing.
                if emitter.state() == EmitterState::Stopped
                    || !world.is_active_in_hierarchy(entity)
                    || !world.is_component_enabled::<ParticleSystem3D>(entity)
                    || !emitter_on_camera_layers(world, entity, camera_mask_3d)
                {
                    continue;
                }

                let emitter_pos = world
                    .get_component::<GlobalTransform3D>(entity)
                    .map_or(Vec3::ZERO, |transform| transform.position);
                if emitter.particle_count() > 0 {
                    let effect = resolve_effect(world, &emitter);
                    let grid = sheet_grid(&effect);
                    let draw =
                        draw_for_effect(&effect, emitter.effect.id(), &mut scratch.warned_meshless);
                    {
                        let upload = scratch.next_upload(key);
                        instance::build_instances_into(
                            emitter.particles(),
                            grid,
                            &mut upload.instances,
                        );
                        instances_to_world(emitter.core(), &mut upload.instances);
                        if effect.render.sort == SortMode::ByDistance {
                            sort_back_to_front(&mut upload.instances, camera_pos_3d);
                        }
                        upload.depth = emitter_sort_depth(effect.render.sort, emitter_pos, camera_pos_3d);
                        stage_geometry(upload, draw, emitter.particles(), camera_facing_3d);
                        // The authored texture the draw loop binds for this emitter
                        // (uploaded separately by the texture prep system).
                        upload.texture = effect_texture(&effect);

                        // Buffer capacity tracks the emitter's effective cap (its
                        // particle buffer capacity), so a single allocation serves
                        // the emitter's lifetime.
                        upload.max_particles = emitter
                            .particles()
                            .capacity()
                            .max(emitter.effective_capacity(&effect))
                            .max(upload.instances.len() as u32);
                    }
                    scratch.live.insert(key);
                }

                // Released sub-emitter particles draw from their own child
                // effect: its texture, its sheet grid, its sort mode.
                for (index, sub) in emitter.sub_emitter_states().iter().enumerate() {
                    if sub.particles().count() == 0 {
                        continue;
                    }
                    let sub_key = EmitterKey::three_d_sub(entity, index as u32);
                    let child = resolve_effect_ref(world, sub.effect());
                    let grid = sheet_grid(&child);
                    let draw =
                        draw_for_effect(&child, sub.effect().id(), &mut scratch.warned_meshless);
                    {
                        let upload = scratch.next_upload(sub_key);
                        instance::build_instances_into(
                            sub.particles(),
                            grid,
                            &mut upload.instances,
                        );
                        if child.render.sort == SortMode::ByDistance {
                            sort_back_to_front(&mut upload.instances, camera_pos_3d);
                        }
                        upload.depth = emitter_sort_depth(child.render.sort, emitter_pos, camera_pos_3d);
                        stage_geometry(upload, draw, sub.particles(), camera_facing_3d);
                        upload.texture = effect_texture(&child);
                        upload.max_particles = sub
                            .particles()
                            .capacity()
                            .max(upload.instances.len() as u32);
                    }
                    scratch.live.insert(sub_key);
                }
            }
        }
    }

    #[cfg(feature = "particles2d")]
    {
        let emitter2d_tid = ComponentTypeId::of::<ParticleSystem2D>();
        for table in world.archetypes().tables(IncludeInactive) {
            if !table.has_component(emitter2d_tid) {
                continue;
            }
            for (_, entity) in table.rows(IncludeInactive) {
                let Some(emitter) = world.get_component::<ParticleSystem2D>(entity) else {
                    continue;
                };
                if emitter.effective_backend() != ParticleBackend::Cpu {
                    continue;
                }
                let key = EmitterKey::two_d(entity);
                scratch.existing.insert(key);
                for index in 0..emitter.sub_emitter_states().len() as u32 {
                    scratch
                        .existing
                        .insert(EmitterKey::two_d_sub(entity, index));
                }
                // Inactive or disabled emitters, and emitters on a layer the
                // particle camera does not show, keep their cached buffers but
                // draw nothing.
                if emitter.state() == EmitterState::Stopped
                    || !world.is_active_in_hierarchy(entity)
                    || !world.is_component_enabled::<ParticleSystem2D>(entity)
                    || !emitter_on_camera_layers(world, entity, camera_mask_2d)
                {
                    continue;
                }

                let emitter_pos = world
                    .get_component::<acacia_ecs::GlobalTransform2D>(entity)
                    .map_or(Vec3::ZERO, |transform| camera2d_world_position(transform.position));
                if emitter.particle_count() > 0 {
                    let effect = resolve_effect_2d(world, &emitter);
                    let grid = sheet_grid(&effect);
                    let draw =
                        draw_for_effect(&effect, emitter.effect.id(), &mut scratch.warned_meshless);
                    {
                        let upload = scratch.next_upload(key);
                        instance::build_instances_into(
                            emitter.particles(),
                            grid,
                            &mut upload.instances,
                        );
                        instances_to_world(emitter.core(), &mut upload.instances);
                        if effect.render.sort == SortMode::ByDistance {
                            sort_back_to_front(&mut upload.instances, camera_pos_2d);
                        }
                        upload.depth = emitter_sort_depth(effect.render.sort, emitter_pos, camera_pos_2d);
                        stage_geometry(upload, draw, emitter.particles(), camera_facing_2d);
                        upload.texture = effect_texture(&effect);

                        upload.max_particles = emitter
                            .particles()
                            .capacity()
                            .max(emitter.effective_capacity(&effect))
                            .max(upload.instances.len() as u32);
                    }
                    scratch.live.insert(key);
                }

                for (index, sub) in emitter.sub_emitter_states().iter().enumerate() {
                    if sub.particles().count() == 0 {
                        continue;
                    }
                    let sub_key = EmitterKey::two_d_sub(entity, index as u32);
                    let child = resolve_effect_ref(world, sub.effect());
                    let grid = sheet_grid(&child);
                    let draw =
                        draw_for_effect(&child, sub.effect().id(), &mut scratch.warned_meshless);
                    {
                        let upload = scratch.next_upload(sub_key);
                        instance::build_instances_into(
                            sub.particles(),
                            grid,
                            &mut upload.instances,
                        );
                        if child.render.sort == SortMode::ByDistance {
                            sort_back_to_front(&mut upload.instances, camera_pos_2d);
                        }
                        upload.depth = emitter_sort_depth(child.render.sort, emitter_pos, camera_pos_2d);
                        stage_geometry(upload, draw, sub.particles(), camera_facing_2d);
                        upload.texture = effect_texture(&child);
                        upload.max_particles = sub
                            .particles()
                            .capacity()
                            .max(upload.instances.len() as u32);
                    }
                    scratch.live.insert(sub_key);
                }
            }
        }
    }

    // Upload phase: take the resources out, write buffers, reconcile stale
    // draw counts, put them back. We must run even when `uploads` is empty:
    // an emitter that just stopped or drained this frame leaves a non-zero
    // cached count whose buffer the draw loop would otherwise replay forever
    // (ghost particles). Skip only when there is genuinely nothing cached and
    // nothing to upload.
    let mut resources = world
        .remove_resource::<VfxRenderResources>()
        .expect("VfxRenderResources confirmed present above");
    if scratch.active_uploads_empty() && resources.emitter_instances.is_empty() {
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
    // Zero draw counts for stopped/drained emitters and drop entries for
    // emitters that no longer exist, so the draw loop only ever issues draws
    // for buffers uploaded this frame.
    resources.draw_order = scratch.draw_order();
    resources.reconcile_draw_counts(&scratch.live, &scratch.existing);
    world.insert_resource(resources);
    world.insert_resource(scratch);
}
