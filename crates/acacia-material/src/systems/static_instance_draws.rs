use super::*;
use acacia_core::Frustum;
use acacia_render::sort_key::bias_order;
use acacia_render3d::{RuntimeMeshRegistry, StaticInstanceBatches};

pub(super) struct ShadowCollection<'a> {
    pub owners: &'a HashSet<Entity>,
    pub casters: &'a mut crate::shadow_feature::ShadowCasters,
}

pub(super) struct StaticDrawResources<'a> {
    pub gpu: &'a GpuDevice,
    pub buffers: &'a mut BufferStore,
    pub bind_groups: &'a mut BindGroupStore,
    pub textures: &'a mut TextureStore,
    pub samplers: &'a mut SamplerCache,
    pub meshes: &'a mut MeshGpuStore,
    pub runtime_meshes: Option<&'a RuntimeMeshRegistry>,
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
        let casts_shadows = acacia_core::engine::shadow_casting_mode_casts_shadows(batch.shadow_casting_mode);
        let draws_in_scene = acacia_core::engine::shadow_casting_mode_draws_in_scene(batch.shadow_casting_mode);
        let shadow_owner = casts_shadows
            && resources
                .shadows
                .as_ref()
                .is_some_and(|shadows| shadows.owners.contains(&draw.owner.entity));
        if batch.range.count == 0 || ((!draws_in_scene || !owners.contains(&draw.owner.entity)) && !shadow_owner) {
            continue;
        }
        let center = batch.bounds.center();
        let radius = batch.bounds.half_extents().length();
        let visible = draws_in_scene && owners.contains(&draw.owner.entity) && cull.admits(center, radius);
        if !visible && !shadow_owner {
            continue;
        }
        let material = resources
            .material_store
            .and_then(|store| store.material(batch.material));
        let authored = resources.authored_materials.and_then(|store| store.get(batch.material));
        let authored_has_custom = resources
            .authored_materials
            .is_some_and(|store| !store.custom_tags(batch.material).is_empty());
        let info = match &authored {
            Some(authored) => authored.surface.as_ref().map(|surface| surface.info),
            None => material.map(|material| material.pass_info()),
        };
        // Static batches do not prepare graph pipelines or reflected bindings.
        let is_graph =
            material.is_some_and(|material| material.as_any().is::<crate::shader_graph::ShaderGraphMaterial>());
        if is_graph {
            if resources.materials.report_unsupported_static_material(batch.material) {
                tracing::warn!(
                    material = ?batch.material,
                    "static instance batches require a supported opaque or alpha-cutoff material"
                );
            }
            continue;
        }
        if !admit_static_material(
            batch.material,
            info,
            authored.as_ref(),
            authored_has_custom,
            resources.materials,
        ) {
            continue;
        }
        let Some(prepared) = prepare_material_draw(
            "static instances",
            draw.owner.entity,
            batch.material,
            resources.material_store,
            resources.profiles,
            resources.authored_materials,
            None,
            resources.materials,
            resources.gpu,
            resources.buffers,
            resources.bind_groups,
            resources.textures,
            resources.samplers,
            resources.defaults,
            None,
        ) else {
            continue;
        };
        let gpu_mesh = if let Some(runtime_handle) = batch.runtime_mesh {
            let Some(registry) = resources.runtime_meshes else {
                continue;
            };
            let Some(mesh) = resources
                .meshes
                .get_or_upload_runtime(runtime_handle, registry, resources.gpu, resources.buffers)
                .cloned()
            else {
                continue;
            };
            mesh
        } else {
            let Some(mesh) = resources
                .meshes
                .get_or_upload(&batch.mesh, resources.gpu, resources.buffers)
                .cloned()
            else {
                continue;
            };
            mesh
        };
        live_materials.insert(batch.material);
        let sort_key = SortKey::encode(
            batch.sort_layer.index(),
            bias_order(batch.sort_order),
            0,
            draw.owner.entity.index(),
        );
        match prepared {
            PreparedRendererMaterial::Builtin(prepared) => {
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
                    moving: batch.moving,
                    alpha_mode: prepared.alpha_mode,
                    pipeline_kind: prepared.pipeline_kind,
                    shader: prepared.shader,
                    pipeline_override: None,
                    material_passes: prepared.material_passes,
                    shadow_casting_mode: batch.shadow_casting_mode,
                    sort_key,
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
            PreparedRendererMaterial::Authored(mut prepared) => {
                if !visible {
                    continue;
                }
                prepared.pipelines.transparent = Arc::from([]);
                push_authored_draws(
                    draw_lists,
                    prepared,
                    AuthoredDrawSource {
                        entity: draw.owner.entity,
                        material_id: batch.material,
                        gpu_mesh,
                        vertex_buffer_override: None,
                        model_matrix: Mat4::IDENTITY,
                        bounds_center: center,
                        bounds_radius: radius,
                        slot: draw.instances().first,
                        sort_layer: batch.sort_layer.index(),
                        sort_order: bias_order(batch.sort_order),
                        crossfade: false,
                        instances: Some(draw.instances()),
                    },
                );
            }
        }
    }
}

pub(super) fn admit_static_material(
    material_id: MaterialId,
    info: Option<crate::MaterialPassInfo>,
    authored: Option<&crate::AuthoredMaterialGpu>,
    authored_has_custom: bool,
    materials: &mut MaterialBindGroupStore,
) -> bool {
    let authored_has_transparent = authored.is_some_and(|material| !material.pipelines.transparent.is_empty());
    let supported_authored =
        authored.is_some_and(|material| !material.pipelines.opaque.is_empty() || authored_has_custom);
    let has_engine_surface = authored.is_none_or(|material| material.surface.is_some());
    let supported_builtin = has_engine_surface
        && info.is_some_and(|info| {
            matches!(
                info.pipeline,
                MaterialPipelineKind::Unlit
                    | MaterialPipelineKind::Lit
                    | MaterialPipelineKind::Pbr
                    | MaterialPipelineKind::Stylized
            ) && !matches!(info.alpha_mode, AlphaMode::Blend)
                && !info.passes.contains(MaterialPassMask::TRANSPARENT)
                && !info.passes.contains(MaterialPassMask::FORWARD_TRANSMISSIVE)
        });
    if authored_has_transparent && materials.report_unsupported_static_material(material_id) {
        tracing::warn!(
            material = ?material_id,
            "static instance batches do not support transparent passes; skipping transparent pass"
        );
    }
    if !supported_authored && !supported_builtin {
        // A surface whose program is not ready yet is skipped quietly.
        let known = info.is_some()
            || authored.is_some_and(|authored| {
                !authored.pipelines.opaque.is_empty() || !authored.pipelines.transparent.is_empty()
            })
            || authored_has_custom;
        if known && materials.report_unsupported_static_material(material_id) {
            tracing::warn!(
                material = ?material_id,
                "static instance batches require a supported opaque or alpha-cutoff material"
            );
        }
        return false;
    }
    true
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
