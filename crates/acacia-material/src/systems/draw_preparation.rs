use super::*;

pub(super) type CollectDrawGpuResources<'a> = (
    Option<Res<'a, GpuDevice>>,
    Option<ResMut<'a, BufferStore>>,
    Option<ResMut<'a, FrameUploadBatch>>,
    Option<ResMut<'a, BindGroupStore>>,
    Option<ResMut<'a, TextureStore>>,
    Option<ResMut<'a, Tex2DRegistry>>,
    Option<ResMut<'a, SamplerCache>>,
    Option<ResMut<'a, MeshGpuStore>>,
    Option<ResMut<'a, ModelBindGroupStore>>,
    Option<ResMut<'a, MaterialBindGroupStore>>,
    Option<Res<'a, DefaultMaterialBindGroups>>,
    Option<Res<'a, InstanceGpuBuffer>>,
);

pub(super) type CollectDrawSceneResources<'a> = (
    Option<Res<'a, MaterialStore>>,
    Option<Res<'a, crate::DiffusionProfileTable>>,
    Option<Res<'a, AuthoredMaterialGpuStore>>,
    Option<Res<'a, AuthoredMaterialStore>>,
    Option<Res<'a, MeshVertexOverrideStore>>,
    Option<ResMut<'a, SkinnedMeshGpuStore>>,
    Option<ResMut<'a, InstanceBuffer>>,
    Option<ResMut<'a, IndirectDrawBuffer>>,
    Option<Res<'a, acacia_render3d::StaticInstanceBatches>>,
    Option<ResMut<'a, acacia_ecs::TransformMotionResets>>,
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
            MaterialPipelineKind::Pbr
                if passes.contains(MaterialPassMask::FORWARD_TRANSMISSIVE) =>
            {
                Self::ForwardTransmissive
            }
            MaterialPipelineKind::Pbr if passes.contains(MaterialPassMask::FORWARD_PBR) => {
                Self::ForwardPbr
            }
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

#[derive(Clone, Copy)]
pub(super) struct PreparedMaterialDraw {
    pub(super) material_bind_groups: MaterialPassBindGroups,
    pub(super) alpha_mode: AlphaMode,
    pub(super) pipeline_kind: MaterialPipelineKind,
    pub(super) material_passes: MaterialPassMask,
    pub(super) list: DrawListKind,
    pub(super) is_transparent: bool,
    pub(super) double_sided: bool,
}

#[derive(Clone)]
pub(super) struct PreparedAuthoredDraw {
    pub(super) material_bind_group: BindGroupHandle,
    pub(super) pipelines: AuthoredMaterialPipelines,
}

#[derive(Clone)]
pub(super) enum PreparedRendererMaterial {
    Builtin(PreparedMaterialDraw),
    Authored(PreparedAuthoredDraw),
}

pub(super) struct AuthoredDrawSource {
    pub(super) entity_index: u32,
    pub(super) material_id: MaterialId,
    pub(super) gpu_mesh: GpuMesh,
    pub(super) vertex_buffer_override: Option<acacia_gpu::BufferHandle>,
    pub(super) model_matrix: Mat4,
    pub(super) bounds_center: Vec3,
    pub(super) bounds_radius: f32,
    pub(super) model_bind_group: BindGroupHandle,
    pub(super) sort_layer: u8,
    pub(super) sort_order: u16,
    pub(super) camera_distance: f32,
    pub(super) crossfade: bool,
}

impl AuthoredDrawSource {
    fn command(
        &self,
        prepared: &PreparedAuthoredDraw,
        pipelines: Arc<[acacia_gpu::RenderPipelineHandle]>,
        phase: crate::MaterialPassPhase,
        sort_key: SortKey,
    ) -> AuthoredDrawCommand {
        AuthoredDrawCommand {
            entity_index: self.entity_index,
            material_id: self.material_id,
            gpu_mesh: self.gpu_mesh.clone(),
            vertex_buffer_override: self.vertex_buffer_override,
            model_matrix: self.model_matrix,
            bounds_center: self.bounds_center,
            bounds_radius: self.bounds_radius,
            material_bind_group: prepared.material_bind_group,
            model_bind_group: self.model_bind_group,
            pipelines,
            phase,
            indirect_args_offset: None,
            sort_key,
            crossfade: self.crossfade,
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
            crate::MaterialPassPhase::Opaque,
            SortKey::encode(source.sort_layer, source.sort_order, 0, source.entity_index),
        ));
    }
    if !prepared.pipelines.transparent.is_empty() {
        draw_lists.push_authored(source.command(
            &prepared,
            prepared.pipelines.transparent.clone(),
            crate::MaterialPassPhase::Transparent,
            SortKey::encode_transparent(
                source.sort_layer,
                source.sort_order,
                source.camera_distance,
                source.entity_index,
            ),
        ));
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn prepare_material_draw(
    label: &str,
    entity: Entity,
    material_id: MaterialId,
    material_store: Option<&MaterialStore>,
    profiles: Option<&crate::DiffusionProfileTable>,
    authored_materials: Option<&AuthoredMaterialGpuStore>,
    material_bind_groups: &mut MaterialBindGroupStore,
    gpu: &GpuDevice,
    buffers: &mut BufferStore,
    bind_groups: &mut BindGroupStore,
    textures: &mut TextureStore,
    runtime_textures: &mut Tex2DRegistry,
    samplers: &mut SamplerCache,
    default_materials: &DefaultMaterialBindGroups,
) -> Option<PreparedRendererMaterial> {
    if let Some(material) = authored_materials.and_then(|store| store.get(material_id)) {
        return Some(PreparedRendererMaterial::Authored(PreparedAuthoredDraw {
            material_bind_group: material.bind_group,
            pipelines: material.pipelines,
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
    let list = DrawListKind::for_material(material_info.pipeline, material_info.passes);
    let is_transparent = material_info.passes.contains(MaterialPassMask::TRANSPARENT);
    if !is_transparent && !material_info.passes.contains(list.required_pass()) {
        return None;
    }

    let Some(material_bind_group) = material_bind_groups.get_or_update(
        material_id,
        material,
        profiles,
        gpu,
        buffers,
        bind_groups,
        textures,
        runtime_textures,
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

    Some(PreparedRendererMaterial::Builtin(PreparedMaterialDraw {
        material_bind_groups: MaterialPassBindGroups::for_passes(
            material_info.passes,
            material_bind_group,
        ),
        alpha_mode: material_info.alpha_mode,
        pipeline_kind: material_info.pipeline,
        material_passes: material_info.passes,
        list,
        is_transparent,
        double_sided: material.double_sided(),
    }))
}

/// Resolve the GPU mesh for `mesh_filter` at the selected LOD `level`,
/// uploading on demand. Falls back to the primary mesh when the selected LOD
/// mesh asset is not yet loaded/uploaded (the no-LOD case already resolves to
/// the primary via `MeshFilter3D::lod_mesh`).
pub(super) fn resolve_lod_gpu_mesh(
    mesh_filter: &MeshFilter3D,
    level: u8,
    mesh_gpu_store: &mut MeshGpuStore,
    gpu: &GpuDevice,
    buffers: &mut BufferStore,
) -> Option<GpuMesh> {
    let selected = mesh_filter.lod_mesh(level);
    if let Some(mesh) = mesh_gpu_store
        .get_or_upload(selected, gpu, buffers)
        .cloned()
    {
        return Some(mesh);
    }
    if selected.id() == mesh_filter.mesh.id() {
        return None;
    }
    mesh_gpu_store
        .get_or_upload(&mesh_filter.mesh, gpu, buffers)
        .cloned()
}

pub(super) fn safe_normalize(value: Vec3, fallback: Vec3) -> Vec3 {
    let len = value.length();
    if len.is_finite() && len > f32::EPSILON {
        value / len
    } else {
        fallback
    }
}

pub(super) fn billboard_basis(
    camera_transform: &GlobalTransform3D,
    center: Vec3,
) -> (Vec3, Vec3, Vec3) {
    let camera_forward = camera_transform.rotation * Vec3::Z;
    let normal = safe_normalize(
        camera_transform.position - center,
        safe_normalize(-camera_forward, Vec3::Z),
    );
    let up_hint = camera_transform.rotation * Vec3::Y;
    let fallback_up = if normal.y.abs() < 0.95 {
        Vec3::Y
    } else {
        Vec3::X
    };
    let fallback_right = safe_normalize(fallback_up.cross(normal), Vec3::X);
    let right = safe_normalize(up_hint.cross(normal), fallback_right);
    let up = safe_normalize(normal.cross(right), Vec3::Y);
    (right, up, normal)
}

pub(super) fn sanitized_size(size: Vec2) -> Vec2 {
    Vec2::new(
        if size.x.is_finite() {
            size.x.abs()
        } else {
            1.0
        },
        if size.y.is_finite() {
            size.y.abs()
        } else {
            1.0
        },
    )
    .max(Vec2::splat(0.001))
}

pub(super) fn billboard_model_matrix(
    center: Vec3,
    size: Vec2,
    transform_scale: Vec3,
    camera_transform: &GlobalTransform3D,
) -> Mat4 {
    let (right, up, normal) = billboard_basis(camera_transform, center);
    let size = sanitized_size(size);
    let scale_x = size.x * transform_scale.x.abs().max(0.001);
    let scale_y = size.y * transform_scale.y.abs().max(0.001);

    Mat4::from_cols(
        (right * scale_x).extend(0.0),
        (up * scale_y).extend(0.0),
        normal.extend(0.0),
        center.extend(1.0),
    )
}

pub(super) fn push_draw_command(
    draw_lists: &mut DrawLists,
    command: DrawCommand,
    list: DrawListKind,
) {
    if command
        .material_passes
        .contains(MaterialPassMask::TRANSPARENT)
    {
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
    transform: &GlobalTransform3D,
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
        camera_position: transform.position.to_array(),
        near: camera.near(),
        far: camera.far(),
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
