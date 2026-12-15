use super::*;
use acacia_core::Frustum;
use acacia_render3d::StaticInstanceBatches;

pub(super) struct ShadowCollection<'a> {
    pub owners: &'a HashSet<Entity>,
    pub casters: &'a mut crate::shadow_feature::ShadowCasters,
}

pub(super) struct StaticDrawResources<'a> {
    pub gpu: &'a GpuDevice,
    pub buffers: &'a mut BufferStore,
    pub bind_groups: &'a mut BindGroupStore,
    pub textures: &'a mut TextureStore,
    pub runtime_textures: &'a mut RuntimeTextureRegistry,
    pub samplers: &'a mut SamplerCache,
    pub meshes: &'a mut MeshGpuStore,
    pub materials: &'a mut MaterialBindGroupStore,
    pub material_store: Option<&'a MaterialStore>,
    pub profiles: Option<&'a crate::DiffusionProfileTable>,
    pub authored_materials: Option<&'a AuthoredMaterialGpuStore>,
    pub defaults: &'a DefaultMaterialBindGroups,
    pub shadows: Option<ShadowCollection<'a>>,
}

pub(super) enum StaticCullMode<'a> {
    Frustum(Option<&'a Frustum>),
    Unculled,
}

impl StaticCullMode<'_> {
    fn admits(&self, center: Vec3, radius: f32) -> bool {
        match self {
            Self::Frustum(frustum) => frustum.is_some_and(|frustum| frustum.contains_sphere(center, radius)),
            Self::Unculled => true,
        }
    }
}

pub(super) fn collect_static_instance_draws(
    batches: &StaticInstanceBatches,
    cull: StaticCullMode<'_>,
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
        let center = batch.bounds.center();
        let radius = batch.bounds.half_extents().length();
        let visible = owners.contains(&draw.owner.entity) && cull.admits(center, radius);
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
                    MaterialPipelineKind::Unlit | MaterialPipelineKind::Lit | MaterialPipelineKind::Pbr
                ) && !matches!(info.alpha_mode, AlphaMode::Blend)
                    && !info.passes.contains(MaterialPassMask::TRANSPARENT)
                    && !info.passes.contains(MaterialPassMask::FORWARD_TRANSMISSIVE)
            });
        if !supported {
            let known = info.is_some()
                || resources
                    .authored_materials
                    .is_some_and(|store| store.get(batch.material).is_some());
            if known && resources.materials.report_unsupported_static_material(batch.material) {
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
            slot: draw.instances().first,
            previous_vertex_buffer: None,
            moving: false,
            alpha_mode: prepared.alpha_mode,
            pipeline_kind: prepared.pipeline_kind,
            material_passes: prepared.material_passes,
            casts_shadows: batch.casts_shadows,
            sort_key: SortKey::encode(0, 0, 0, draw.owner.entity.index()),
            crossfade: false,
            double_sided: prepared.double_sided,
            instances: Some(draw.instances()),
            #[cfg(test)]
            lod_fade: 0.0,
        };
        if shadow_owner {
            resources.shadows.as_mut().unwrap().casters.capture(&command);
        }
        if visible {
            push_draw_command(draw_lists, command, prepared.list);
        }
    }
}

/// Create the instance table's GPU buffer and bind group with the material
/// pipelines' model layout, before the first upload.
pub(crate) fn prepare_instance_table(
    gpu: Option<Res<'_, GpuDevice>>,
    buffers: Option<ResMut<'_, BufferStore>>,
    bind_groups: Option<ResMut<'_, BindGroupStore>>,
    defaults: Option<Res<'_, DefaultMaterialBindGroups>>,
    table: Option<ResMut<'_, InstanceTable>>,
) {
    if let (Some(gpu), Some(mut buffers), Some(mut bind_groups), Some(defaults), Some(mut table)) =
        (gpu, buffers, bind_groups, defaults, table)
    {
        table
            .initialize_gpu(&gpu, &mut buffers, &mut bind_groups, defaults.model_layout)
            .expect("failed to create the instance table buffer");
    }
}
