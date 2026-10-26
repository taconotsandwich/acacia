use super::*;
use acacia_render3d::{Frustum, StaticInstanceBatches};

pub(super) struct ShadowCollection<'a> {
    pub owners: &'a HashSet<Entity>,
    pub casters: &'a mut crate::shadow_feature::ShadowCasters,
}

pub(super) struct StaticDrawResources<'a> {
    pub gpu: &'a GpuDevice,
    pub buffers: &'a mut BufferStore,
    pub bind_groups: &'a mut BindGroupStore,
    pub textures: &'a mut TextureStore,
    pub runtime_textures: &'a mut Tex2DRegistry,
    pub samplers: &'a mut SamplerCache,
    pub meshes: &'a mut MeshGpuStore,
    pub materials: &'a mut MaterialBindGroupStore,
    pub material_store: Option<&'a MaterialStore>,
    pub profiles: Option<&'a crate::DiffusionProfileTable>,
    pub authored_materials: Option<&'a AuthoredMaterialGpuStore>,
    pub defaults: &'a DefaultMaterialBindGroups,
    pub shadows: Option<ShadowCollection<'a>>,
}

pub(super) fn collect_static_instance_draws(
    batches: &StaticInstanceBatches,
    frustum: Option<&Frustum>,
    owners: &HashSet<Entity>,
    draw_lists: &mut DrawLists,
    mut resources: StaticDrawResources<'_>,
    live_materials: &mut HashSet<MaterialId>,
) {
    for draw in batches.draws() {
        let batch = draw.batch;
        let shadow_owner = resources
            .shadows
            .as_ref()
            .is_some_and(|shadows| shadows.owners.contains(&draw.owner.entity));
        if batch.range.count == 0 || (!owners.contains(&draw.owner.entity) && !shadow_owner) {
            continue;
        }
        let min = Vec3::from_array(batch.bounds.min);
        let max = Vec3::from_array(batch.bounds.max);
        let center = (min + max) * 0.5;
        let radius = (max - min).length() * 0.5;
        let visible = owners.contains(&draw.owner.entity)
            && frustum.is_some_and(|frustum| frustum.contains_sphere(center, radius));
        if !visible && !shadow_owner {
            continue;
        }
        let material = resources
            .material_store
            .and_then(|store| store.material(batch.material));
        let info = material.map(|material| material.pass_info());
        let authored = resources
            .authored_materials
            .is_some_and(|store| store.get(batch.material).is_some());
        let supported = !authored
            && info.is_some_and(|info| {
                matches!(
                    info.pipeline,
                    MaterialPipelineKind::Unlit
                        | MaterialPipelineKind::Lit
                        | MaterialPipelineKind::Pbr
                ) && !matches!(info.alpha_mode, AlphaMode::Blend)
                    && !info.passes.contains(MaterialPassMask::TRANSPARENT)
                    && !info.passes.contains(MaterialPassMask::FORWARD_TRANSMISSIVE)
            });
        if !supported {
            let known = info.is_some()
                || resources
                    .authored_materials
                    .is_some_and(|store| store.get(batch.material).is_some());
            if known
                && resources
                    .materials
                    .report_unsupported_static_material(batch.material)
            {
                tracing::warn!(material = ?batch.material, "static instance batches require a supported opaque or alpha-cutoff material");
            }
            continue;
        }
        let Some(PreparedRendererMaterial::Builtin(prepared)) = prepare_material_draw(
            "static instances",
            draw.owner.entity,
            batch.material,
            resources.material_store,
            resources.profiles,
            resources.authored_materials,
            resources.materials,
            resources.gpu,
            resources.buffers,
            resources.bind_groups,
            resources.textures,
            resources.runtime_textures,
            resources.samplers,
            resources.defaults,
        ) else {
            continue;
        };
        let Some(gpu_mesh) = resources
            .meshes
            .get_or_upload(&batch.mesh, resources.gpu, resources.buffers)
            .cloned()
        else {
            continue;
        };
        live_materials.insert(batch.material);
        let command = DrawCommand {
            entity_index: draw.owner.entity.index(),
            material_id: batch.material,
            gpu_mesh,
            vertex_buffer_override: None,
            model_matrix: Mat4::IDENTITY,
            bounds_center: center,
            bounds_radius: radius,
            material_bind_groups: prepared.material_bind_groups,
            model_bind_group: draw.model_bind_group,
            previous_vertex_buffer: None,
            moving: false,
            alpha_mode: prepared.alpha_mode,
            pipeline_kind: prepared.pipeline_kind,
            material_passes: prepared.material_passes,
            casts_shadows: batch.casts_shadows,
            indirect_args_offset: None,
            sort_key: SortKey::encode(0, 0, 0, draw.owner.entity.index()),
            crossfade: false,
            double_sided: prepared.double_sided,
            instances: Some(batch.range),
        };
        if shadow_owner {
            resources
                .shadows
                .as_mut()
                .unwrap()
                .casters
                .capture(&command);
        }
        if visible {
            push_draw_command(draw_lists, command, prepared.list);
        }
    }
}

pub(crate) fn prepare_static_instance_layout(
    gpu: Option<Res<'_, GpuDevice>>,
    buffers: Option<ResMut<'_, BufferStore>>,
    pipeline: Option<Res<'_, UnlitPipelineRes>>,
    batches: Option<ResMut<'_, StaticInstanceBatches>>,
) {
    if let (Some(gpu), Some(mut buffers), Some(pipeline), Some(mut batches)) =
        (gpu, buffers, pipeline, batches)
    {
        if !batches.is_empty() {
            batches.initialize_gpu(&gpu, &mut buffers, pipeline.model_bg_layout);
        }
    }
}
