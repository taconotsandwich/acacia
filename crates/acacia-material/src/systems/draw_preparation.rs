use super::*;

pub(super) type CollectDrawGpuResources<'a> = (
    Option<Res<'a, GpuDevice>>,
    Option<ResMut<'a, BufferStore>>,
    Option<ResMut<'a, FrameUploadBatch>>,
    Option<ResMut<'a, BindGroupStore>>,
    Option<ResMut<'a, TextureStore>>,
    Option<ResMut<'a, SamplerCache>>,
    Option<ResMut<'a, MeshGpuStore>>,
    Option<ResMut<'a, InstanceTable>>,
    Option<ResMut<'a, MaterialBindGroupStore>>,
    Option<Res<'a, DefaultMaterialBindGroups>>,
);

pub(super) type CollectShaderGraphGpuResources<'a> = (
    Option<ResMut<'a, ShaderVariantCache>>,
    Option<ResMut<'a, ShaderModuleStore>>,
    Option<ResMut<'a, PipelineCache>>,
    Option<Res<'a, RenderTargetSettings>>,
);

pub(super) type CollectDrawSceneResources<'a> = (
    Option<Res<'a, MaterialStore>>,
    Option<Res<'a, crate::DiffusionProfileTable>>,
    Option<Res<'a, AuthoredMaterialGpuStore>>,
    Option<Res<'a, AuthoredMaterialStore>>,
    Option<Res<'a, ObjectMaterialStore>>,
    Option<Res<'a, MeshVertexOverrideStore>>,
    Option<ResMut<'a, SkinnedMeshGpuStore>>,
    Option<Res<'a, acacia_render3d::StaticInstanceBatches>>,
    Option<Res<'a, acacia_render3d::RuntimeMeshRegistry>>,
);

#[derive(Clone, Copy)]
pub(super) enum DrawListKind {
    Unlit,
    Lit,
    GBuffer,
    Stylized,
    ForwardPbr,
    ForwardTransmissive,
}

impl DrawListKind {
    /// Select the opaque draw-list bucket for a material from its pipeline kind
    /// and resolved pass mask. A PBR material that declares a transmission lobe
    /// carries `FORWARD_TRANSMISSIVE` and lands in the transmissive bucket; one
    /// whose other lobes the G-buffer cannot hold carries `FORWARD_PBR` (never
    /// `GBUFFER`) and lands in the forward-extended bucket; every other
    /// material keeps its historical bucket, so plain PBR and PBR with one
    /// slab lobe route to `GBuffer`. The transmissive arm is checked
    /// first because a transmissive material's mask never carries
    /// `FORWARD_PBR`, but its other lobes still shade in the transmissive pass.
    pub(super) fn for_material(pipeline: MaterialPipelineKind, passes: MaterialPassMask) -> Self {
        match pipeline {
            MaterialPipelineKind::Unlit => Self::Unlit,
            MaterialPipelineKind::Lit => Self::Lit,
            MaterialPipelineKind::Stylized => Self::Stylized,
            MaterialPipelineKind::Pbr if passes.contains(MaterialPassMask::FORWARD_TRANSMISSIVE) => {
                Self::ForwardTransmissive
            }
            MaterialPipelineKind::Pbr if passes.contains(MaterialPassMask::FORWARD_PBR) => Self::ForwardPbr,
            MaterialPipelineKind::Pbr => Self::GBuffer,
        }
    }

    pub(super) fn required_pass(self) -> MaterialPassMask {
        match self {
            Self::Unlit | Self::Lit | Self::Stylized => MaterialPassMask::FORWARD,
            Self::GBuffer => MaterialPassMask::GBUFFER,
            Self::ForwardPbr => MaterialPassMask::FORWARD_PBR,
            Self::ForwardTransmissive => MaterialPassMask::FORWARD_TRANSMISSIVE,
        }
    }
}

#[derive(Clone)]
pub(super) struct PreparedMaterialDraw {
    pub(super) material_bind_groups: MaterialPassBindGroups,
    pub(super) alpha_mode: AlphaMode,
    pub(super) pipeline_kind: MaterialPipelineKind,
    pub(super) material_passes: MaterialPassMask,
    pub(super) list: DrawListKind,
    pub(super) double_sided: bool,
    pub(super) pipeline_override: Option<GpuRenderPipelineId>,
    pub(super) shader: DrawShader,
}

/// Where a material's draws go: its opaque list and whether it also draws
/// transparent. `None` when the material lacks the pass its list needs.
#[derive(Clone, Copy)]
struct MaterialRoute {
    info: MaterialPassInfo,
    list: DrawListKind,
}

impl MaterialRoute {
    fn new(info: MaterialPassInfo) -> Option<Self> {
        let list = DrawListKind::for_material(info.pipeline, info.passes);
        let is_transparent = info.passes.contains(MaterialPassMask::TRANSPARENT);
        (is_transparent || info.passes.contains(list.required_pass())).then_some(Self { info, list })
    }

    fn prepared(
        self,
        bind_group: GpuBindGroupId,
        double_sided: bool,
        pipeline_override: Option<GpuRenderPipelineId>,
        shader: DrawShader,
    ) -> PreparedMaterialDraw {
        PreparedMaterialDraw {
            material_bind_groups: MaterialPassBindGroups::for_passes(self.info.passes, bind_group),
            alpha_mode: self.info.alpha_mode,
            pipeline_kind: self.info.pipeline,
            material_passes: self.info.passes,
            list: self.list,
            double_sided,
            pipeline_override,
            shader,
        }
    }
}

pub(super) struct GraphDrawPreparation<'a> {
    pub(super) variants: &'a mut ShaderVariantCache,
    pub(super) modules: &'a mut ShaderModuleStore,
    pub(super) pipelines: &'a mut PipelineCache,
    pub(super) target: RenderTargetSettings,
}

#[derive(Clone)]
pub(super) struct PreparedAuthoredDraw {
    pub(super) material_bind_group: GpuBindGroupId,
    pub(super) pipelines: AuthoredMaterialPipelines,
    pub(super) custom_tags: Arc<[acacia_render::material::MaterialPassTag]>,
}

#[derive(Clone)]
pub(super) enum PreparedRendererMaterial {
    Builtin(PreparedMaterialDraw),
    Authored(PreparedAuthoredDraw),
}

pub(super) struct AuthoredDrawSource {
    pub(super) entity: Entity,
    pub(super) material_id: MaterialId,
    pub(super) gpu_mesh: GpuMesh,
    pub(super) vertex_buffer_override: Option<acacia_gpu::GpuBufferId>,
    pub(super) model_matrix: Mat4,
    pub(super) bounds_center: Vec3,
    pub(super) bounds_radius: f32,
    pub(super) slot: u32,
    pub(super) sort_layer: u8,
    pub(super) sort_order: u16,
    pub(super) crossfade: bool,
    pub(super) instances: Option<acacia_render3d::InstanceRange>,
}

impl AuthoredDrawSource {
    fn command(
        &self,
        prepared: &PreparedAuthoredDraw,
        pipelines: Arc<[acacia_gpu::GpuRenderPipelineId]>,
        tag: acacia_render::material::MaterialPassTag,
        sort_key: SortKey,
    ) -> AuthoredDrawCommand {
        AuthoredDrawCommand {
            entity: self.entity,
            material_id: self.material_id,
            gpu_mesh: self.gpu_mesh.clone(),
            vertex_buffer_override: self.vertex_buffer_override,
            model_matrix: self.model_matrix,
            bounds_center: self.bounds_center,
            bounds_radius: self.bounds_radius,
            material_bind_group: prepared.material_bind_group,
            slot: self.slot,
            pipelines,
            tag,
            sort_key,
            crossfade: self.crossfade,
            instances: self.instances,
        }
    }
}

pub(super) fn push_authored_draws(
    draw_lists: &mut DrawLists,
    prepared: PreparedAuthoredDraw,
    source: AuthoredDrawSource,
) {
    if !prepared.pipelines.opaque.is_empty() {
        draw_lists.push_authored(source.command(
            &prepared,
            prepared.pipelines.opaque.clone(),
            acacia_render::material::MaterialPassTag::OPAQUE,
            SortKey::encode(source.sort_layer, source.sort_order, 0, source.entity.index()),
        ));
    }
    if !prepared.pipelines.transparent.is_empty() {
        draw_lists.push_authored(source.command(
            &prepared,
            prepared.pipelines.transparent.clone(),
            acacia_render::material::MaterialPassTag::TRANSPARENT,
            SortKey::encode(source.sort_layer, source.sort_order, 0, source.entity.index()),
        ));
    }
    for tag in prepared.custom_tags.iter() {
        draw_lists.push_authored(source.command(
            &prepared,
            Arc::from([]),
            tag.clone(),
            SortKey::encode(source.sort_layer, source.sort_order, 0, source.entity.index()),
        ));
    }
}

/// Resolve what `entity` draws `material_id` with. The entity's own bind
/// group in `object_materials` stands in for the material's; the pipelines,
/// passes and draw list are always the material's.
#[allow(clippy::too_many_arguments)]
pub(super) fn prepare_material_draw(
    label: &str,
    entity: Entity,
    material_id: MaterialId,
    material_store: Option<&MaterialStore>,
    profiles: Option<&crate::DiffusionProfileTable>,
    authored_materials: Option<&AuthoredMaterialGpuStore>,
    object_materials: Option<&ObjectMaterialStore>,
    material_bind_groups: &mut MaterialBindGroupStore,
    gpu: &GpuDevice,
    buffers: &mut BufferStore,
    bind_groups: &mut BindGroupStore,
    textures: &mut TextureStore,
    samplers: &mut SamplerCache,
    default_materials: &DefaultMaterialBindGroups,
    graph_resources: Option<&mut GraphDrawPreparation<'_>>,
) -> Option<PreparedRendererMaterial> {
    let object_bind_group = object_materials.and_then(|store| store.bind_group(entity, material_id));
    if let Some(store) = authored_materials
        && let Some(material) = store.get(material_id)
    {
        // Surface materials draw through the engine's passes, routed like
        // built-in materials; explicit passes keep their own pipelines.
        if let Some(surface) = material.surface {
            let route = MaterialRoute::new(surface.info)?;
            return Some(PreparedRendererMaterial::Builtin(route.prepared(
                object_bind_group.unwrap_or(material.bind_group),
                surface.double_sided,
                None,
                surface.shader,
            )));
        }
        return Some(PreparedRendererMaterial::Authored(PreparedAuthoredDraw {
            material_bind_group: object_bind_group.unwrap_or(material.bind_group),
            pipelines: material.pipelines,
            custom_tags: store.custom_tags(material_id),
        }));
    }
    let material_store = material_store?;
    let Some(material) = material_store.material(material_id) else {
        tracing::debug!(
            "collect_draw_lists: skipping {label} entity {:?} with missing or unsupported material {:?}",
            entity,
            material_id
        );
        return None;
    };
    let material_info = material.pass_info();
    let route = MaterialRoute::new(material_info)?;

    let (material_bind_group, pipeline_override) =
        if let Some(material) = material.as_any().downcast_ref::<ShaderGraphMaterial>() {
            let Some(graph_resources) = graph_resources else {
                tracing::debug!(
                    "collect_draw_lists: skipping {label} entity {:?} because shader graph GPU caches are unavailable",
                    entity
                );
                return None;
            };
            let binding = match material_bind_groups.get_or_update_reflected(
                material_id,
                material,
                gpu,
                buffers,
                bind_groups,
                textures,
                samplers,
                default_materials.white_texture,
                default_materials.material_sampler,
            ) {
                Ok(binding) => binding,
                Err(error) => {
                    tracing::error!(?entity, ?material_id, %error, "shader graph material binding failed");
                    return None;
                }
            };
            let pipeline = match prepare_graph_pipeline(
                gpu,
                graph_resources.variants,
                graph_resources.modules,
                graph_resources.pipelines,
                bind_groups,
                material,
                binding.layout,
                GraphPipelineLayouts {
                    camera: if material.uses_blend_pipeline() {
                        default_materials.media_camera_layout
                    } else {
                        default_materials.camera_layout
                    },
                    empty: default_materials.empty_layout,
                    model: default_materials.model_layout,
                },
                graph_resources.target,
            ) {
                Ok(pipeline) => pipeline,
                Err(error) => {
                    tracing::error!(?entity, ?material_id, %error, "shader graph pipeline preparation failed");
                    return None;
                }
            };
            (binding.bind_group, Some(pipeline))
        } else {
            let Some(bind_group) = material_bind_groups.get_or_update(
                material_id,
                material,
                profiles,
                gpu,
                buffers,
                bind_groups,
                textures,
                samplers,
                default_materials.layout_for_pipeline(material_info.pipeline),
                default_materials.white_texture,
            ) else {
                tracing::debug!(
                    "collect_draw_lists: skipping {label} entity {:?} because material {:?} has no GPU binding",
                    entity,
                    material_id
                );
                return None;
            };
            (bind_group, None)
        };

    Some(PreparedRendererMaterial::Builtin(route.prepared(
        object_bind_group.unwrap_or(material_bind_group),
        material.double_sided(),
        pipeline_override,
        DrawShader::Builtin,
    )))
}

/// Resolve the GPU mesh for `mesh_filter` at the selected LOD `level`,
/// uploading on demand. Falls back to the primary mesh when the selected LOD
/// mesh asset is not yet loaded/uploaded (the no-LOD case already resolves to
/// the primary via `MeshFilter::lod_mesh`).
pub(super) fn resolve_lod_gpu_mesh(
    mesh_filter: &MeshFilter,
    level: u8,
    mesh_gpu_store: &mut MeshGpuStore,
    gpu: &GpuDevice,
    buffers: &mut BufferStore,
) -> Option<GpuMesh> {
    let primary = acacia_render3d::engine::mesh_filter_handle(mesh_filter);
    let selected = acacia_render3d::engine::mesh_filter_lod_mesh(mesh_filter, level);
    if let Some(mesh) = mesh_gpu_store.get_or_upload(selected, gpu, buffers).cloned() {
        return Some(mesh);
    }
    if selected.id() == primary.id() {
        return None;
    }
    mesh_gpu_store.get_or_upload(primary, gpu, buffers).cloned()
}

pub(super) fn push_draw_command(draw_lists: &mut DrawLists, command: DrawCommand, list: DrawListKind) {
    if command.material_passes.contains(MaterialPassMask::TRANSPARENT) {
        draw_lists.transparent.push(command);
        return;
    }

    match list {
        DrawListKind::Unlit => draw_lists.unlit.push(command),
        DrawListKind::Lit => draw_lists.lit.push(command),
        DrawListKind::GBuffer => draw_lists.gbuffer.push(command),
        DrawListKind::Stylized => draw_lists.stylized.push(command),
        DrawListKind::ForwardPbr => draw_lists.forward_pbr.push(command),
        DrawListKind::ForwardTransmissive => draw_lists.transmissive.push(command),
    }
}

/// The view uniforms for `camera` seen as `view`, the view the driver resolved
/// for this frame, at the pre-exposure its render job resolved and the
/// `frame_index` of the view's history.
pub(super) fn camera_uniforms(
    camera: &Camera3D,
    transform: &WorldTransform3D,
    pre_exposure: f32,
    view: &CurrentRenderView,
    frame_index: u64,
) -> CameraUniforms {
    let view_matrix = camera.view_matrix(transform);
    let proj = view.jitter_projection(camera.projection_matrix());
    let view_proj = proj * view_matrix;

    CameraUniforms {
        view: view_matrix.to_cols_array_2d(),
        proj: proj.to_cols_array_2d(),
        view_proj: view_proj.to_cols_array_2d(),
        inv_view_proj: view_proj.inverse().to_cols_array_2d(),
        camera_position: transform.position().to_array(),
        near: camera.lens().near_clip,
        far: camera.lens().far_clip,
        // The index wraps after 2^32 frames, as the shaders read it.
        frame_index: frame_index as u32,
        _pad_before_vec3: [0.0; 2],
        _padding: [0.0; 3],
        pre_exposure,
        unjittered_view_proj: view.unjittered_view_projection.to_cols_array_2d(),
        prev_view_proj: view.previous_view_projection.to_cols_array_2d(),
        jitter: view.jitter.to_array(),
        prev_jitter: view.previous_jitter.to_array(),
    }
}
