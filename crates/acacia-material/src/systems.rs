use std::collections::HashSet;

use acacia_core::Entity;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, GlobalTransform3D, Layers};
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, SamplerCache, Tex2DRegistry, TextureStore,
};
use acacia_render::camera::{
    Camera3D, CameraClearMode, CameraOverlayStack, CameraRenderType, CameraViewport,
    CameraViewportPixels, CurrentRenderCameraOutput, RenderViewSpace,
};
use acacia_render::components::{
    BillboardQuadGpuMesh, BillboardRenderer, MeshFilter, MeshRenderer, SkinnedMeshGpuStore,
    SkinnedMeshRenderer,
};
use acacia_render::gpu_mesh::GpuMesh;
use acacia_render::visibility::{bounding_sphere, VisibilityBitset};
use acacia_render::{
    IndirectDrawBuffer, InstanceBuffer, LodCrossfade, LodIndex, MaterialId, MeshGpuStore,
    MeshVertexOverrideStore,
};
use glam::{Mat4, Vec2, Vec3};

use crate::camera_uniforms::{CameraUniformBuffer, CameraUniforms};
use crate::draw::{
    DefaultMaterialBindGroups, DrawCommand, DrawLists, MaterialBindGroupStore,
    MaterialPassBindGroups, ModelBindGroupStore,
};
use crate::material::{AlphaMode, MaterialPassMask, MaterialPipelineKind, MaterialStore};
use crate::sort_key::SortKey;
use crate::unlit::UnlitPipelineRes;

mod material_assets;

pub use material_assets::sync_referenced_material_assets;

type CollectDrawGpuResources<'a> = (
    Option<Res<'a, GpuDevice>>,
    Option<ResMut<'a, BufferStore>>,
    Option<ResMut<'a, BindGroupStore>>,
    Option<ResMut<'a, TextureStore>>,
    Option<ResMut<'a, Tex2DRegistry>>,
    Option<ResMut<'a, SamplerCache>>,
    Option<ResMut<'a, MeshGpuStore>>,
    Option<ResMut<'a, ModelBindGroupStore>>,
    Option<ResMut<'a, MaterialBindGroupStore>>,
    Option<Res<'a, DefaultMaterialBindGroups>>,
);

type CollectDrawSceneResources<'a> = (
    Option<Res<'a, MaterialStore>>,
    Option<Res<'a, MeshVertexOverrideStore>>,
    Option<ResMut<'a, SkinnedMeshGpuStore>>,
    Option<ResMut<'a, InstanceBuffer>>,
    Option<ResMut<'a, IndirectDrawBuffer>>,
);

#[derive(Clone, Copy)]
enum DrawListKind {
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
    /// that declares only other extension lobes carries `FORWARD_PBR` (never
    /// `GBUFFER`) and lands in the forward-extended bucket; every other
    /// material keeps its historical bucket, so plain PBR still routes to
    /// `GBuffer` with byte-identical output. The transmissive arm is checked
    /// first because a transmissive material's mask never carries
    /// `FORWARD_PBR`, but its other lobes still shade in the transmissive pass.
    fn for_material(pipeline: MaterialPipelineKind, passes: MaterialPassMask) -> Self {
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

    fn required_pass(self) -> MaterialPassMask {
        match self {
            Self::Unlit | Self::Lit | Self::Stylized => MaterialPassMask::FORWARD,
            Self::GBuffer => MaterialPassMask::GBUFFER,
            Self::ForwardPbr => MaterialPassMask::FORWARD_PBR,
            Self::ForwardTransmissive => MaterialPassMask::FORWARD_TRANSMISSIVE,
        }
    }
}

#[derive(Clone, Copy)]
struct PreparedMaterialDraw {
    material_bind_groups: MaterialPassBindGroups,
    alpha_mode: AlphaMode,
    pipeline_kind: MaterialPipelineKind,
    material_passes: MaterialPassMask,
    list: DrawListKind,
    is_transparent: bool,
    double_sided: bool,
}

#[allow(clippy::too_many_arguments)]
fn prepare_material_draw(
    label: &str,
    entity: Entity,
    material_id: MaterialId,
    material_store: &MaterialStore,
    material_bind_groups: &mut MaterialBindGroupStore,
    gpu: &GpuDevice,
    buffers: &mut BufferStore,
    bind_groups: &mut BindGroupStore,
    textures: &mut TextureStore,
    runtime_textures: &mut Tex2DRegistry,
    samplers: &mut SamplerCache,
    default_materials: &DefaultMaterialBindGroups,
) -> Option<PreparedMaterialDraw> {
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

    Some(PreparedMaterialDraw {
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
    })
}

/// Resolve the GPU mesh for `mesh_filter` at the selected LOD `level`,
/// uploading on demand. Falls back to the primary mesh when the selected LOD
/// mesh asset is not yet loaded/uploaded (the no-LOD case already resolves to
/// the primary via `MeshFilter::lod_mesh`).
fn resolve_lod_gpu_mesh(
    mesh_filter: &MeshFilter,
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

fn safe_normalize(value: Vec3, fallback: Vec3) -> Vec3 {
    let len = value.length();
    if len.is_finite() && len > f32::EPSILON {
        value / len
    } else {
        fallback
    }
}

fn billboard_basis(camera_transform: &GlobalTransform3D, center: Vec3) -> (Vec3, Vec3, Vec3) {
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

fn sanitized_size(size: Vec2) -> Vec2 {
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

fn billboard_model_matrix(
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

fn push_draw_command(draw_lists: &mut DrawLists, command: DrawCommand, list: DrawListKind) {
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

fn camera_uniforms(camera: &Camera3D, transform: &GlobalTransform3D) -> CameraUniforms {
    let view = camera.view_matrix(transform);
    let proj = camera.projection_matrix();
    let view_proj = proj * view;

    CameraUniforms {
        view: view.to_cols_array_2d(),
        proj: proj.to_cols_array_2d(),
        view_proj: view_proj.to_cols_array_2d(),
        inv_view_proj: view_proj.inverse().to_cols_array_2d(),
        camera_position: transform.position.to_array(),
        near: camera.near(),
        far: camera.far(),
        _pad_before_vec3: [0.0; 3],
        _padding: [0.0; 4],
    }
}

/// Runs in PreRender. Selects the highest-priority enabled camera and uploads
/// its view/projection matrices to the GPU uniform buffer.
pub fn prepare_camera_uniforms(
    cameras: Query<'_, (&Camera3D, &GlobalTransform3D), Active>,
    gpu: Option<Res<GpuDevice>>,
    buffers: Option<Res<BufferStore>>,
    camera_buf: Option<ResMut<CameraUniformBuffer>>,
) {
    let (Some(gpu), Some(buffers), Some(camera_buf)) = (gpu, buffers, camera_buf) else {
        return;
    };

    let Some((camera, transform)) = cameras
        .iter()
        .filter(|(c, _)| c.enabled)
        .max_by_key(|(c, _)| c.priority)
    else {
        return;
    };

    camera_buf.upload(&gpu, &buffers, &camera_uniforms(camera, transform));
}

/// Runs in PreRender after frustum culling. Iterates visible entities, checks
/// material type, and builds sorted draw lists for each pass.
///
/// Routes known material types to their draw lists. Entities without a loaded
/// mesh, GPU mesh, or known material are skipped.
#[allow(clippy::type_complexity)]
pub fn collect_draw_lists(
    renderables: Query<
        '_,
        (
            Entity,
            &GlobalTransform3D,
            &MeshFilter,
            &MeshRenderer,
            Option<&SkinnedMeshRenderer>,
            Option<&LodCrossfade>,
            Option<&LodIndex>,
        ),
        Active,
    >,
    skinned_renderables: Query<
        '_,
        (
            Entity,
            &GlobalTransform3D,
            &MeshFilter,
            &MeshRenderer,
            &SkinnedMeshRenderer,
            Option<&LodCrossfade>,
        ),
        Active,
    >,
    visibility: Res<VisibilityBitset>,
    mut draw_lists: ResMut<DrawLists>,
    gpu_resources: CollectDrawGpuResources<'_>,
    scene_resources: CollectDrawSceneResources<'_>,
) {
    draw_lists.clear();
    let (
        gpu,
        buffers,
        bind_groups,
        textures,
        runtime_textures,
        samplers,
        mesh_gpu_store,
        model_bind_groups,
        material_bind_groups,
        default_materials,
    ) = gpu_resources;
    let (material_store, vertex_overrides, skinned_gpu_store, instance_buffer, indirect_draws) =
        scene_resources;
    let (
        Some(gpu),
        Some(mut buffers),
        Some(mut bind_groups),
        Some(mut textures),
        Some(mut runtime_textures),
        Some(mut samplers),
        Some(mut mesh_gpu_store),
        Some(mut model_bind_groups),
        Some(mut material_bind_groups),
        Some(default_materials),
    ) = (
        gpu,
        buffers,
        bind_groups,
        textures,
        runtime_textures,
        samplers,
        mesh_gpu_store,
        model_bind_groups,
        material_bind_groups,
        default_materials,
    )
    else {
        return;
    };
    let mut live_entities: HashSet<Entity> = HashSet::new();
    let mut live_materials = HashSet::new();
    let mut live_skinned_entities: HashSet<Entity> = HashSet::new();

    for (entity, transform, mesh_filter, renderer, skinned_renderer, crossfade, lod_index) in
        renderables.iter()
    {
        if skinned_renderer.is_some() {
            continue;
        }
        if !renderer.enabled {
            continue;
        }
        if !visibility.test(entity.index()) {
            continue;
        }

        let Some(material_store) = material_store.as_ref() else {
            tracing::warn!(
                "collect_draw_lists: skipping entity {:?} because MaterialStore is missing",
                entity
            );
            continue;
        };

        let Some(material) = material_store.material(renderer.material) else {
            // Fires every frame while a referenced material has not finished
            // loading; trace keeps it off the editor console.
            tracing::trace!(
                "collect_draw_lists: skipping entity {:?} with missing or unsupported material {:?}",
                entity,
                renderer.material
            );
            continue;
        };
        let material_info = material.pass_info();
        let list = DrawListKind::for_material(material_info.pipeline, material_info.passes);
        let is_transparent = material_info.passes.contains(MaterialPassMask::TRANSPARENT);
        if !is_transparent && !material_info.passes.contains(list.required_pass()) {
            continue;
        }
        let Some(material_bind_group) = material_bind_groups.get_or_update(
            renderer.material,
            material,
            &gpu,
            &mut buffers,
            &mut bind_groups,
            &mut textures,
            &mut runtime_textures,
            &mut samplers,
            default_materials.layout_for_pipeline(material_info.pipeline),
            default_materials.white_texture,
        ) else {
            tracing::debug!(
                "collect_draw_lists: skipping entity {:?} because material {:?} has no GPU binding",
                entity,
                renderer.material
            );
            continue;
        };
        let material_bind_groups =
            MaterialPassBindGroups::for_passes(material_info.passes, material_bind_group);

        let lod_level = lod_index.map(|l| l.0).unwrap_or(0);
        let selected_mesh = mesh_filter.lod_mesh(lod_level);
        let bounds_mesh = selected_mesh.get().or_else(|| mesh_filter.mesh.get());
        let Some(bounds_mesh) = bounds_mesh else {
            continue;
        };
        let (bounds_center, bounds_radius) = bounding_sphere(&bounds_mesh.bounds, transform);
        let Some(gpu_mesh) = resolve_lod_gpu_mesh(
            mesh_filter,
            lod_level,
            &mut mesh_gpu_store,
            &gpu,
            &mut buffers,
        ) else {
            continue;
        };
        let model_matrix = Mat4::from_scale_rotation_translation(
            transform.scale,
            transform.rotation,
            transform.position,
        );
        let model_bind_group = model_bind_groups.get_or_update(
            entity,
            &gpu,
            &mut buffers,
            &mut bind_groups,
            default_materials.model_layout,
            &model_matrix,
        );
        let vertex_buffer_override = vertex_overrides
            .as_ref()
            .and_then(|overrides| overrides.get(entity));
        live_entities.insert(entity);
        live_materials.insert(renderer.material);

        let command = DrawCommand {
            entity_index: entity.index(),
            material_id: renderer.material,
            gpu_mesh,
            vertex_buffer_override,
            model_matrix,
            bounds_center,
            bounds_radius,
            material_bind_groups,
            model_bind_group,
            alpha_mode: material_info.alpha_mode,
            pipeline_kind: material_info.pipeline,
            material_passes: material_info.passes,
            casts_shadows: renderer.casts_shadows,
            indirect_args_offset: None,
            sort_key: if is_transparent {
                SortKey::encode_transparent(
                    renderer.sort_layer,
                    renderer.sort_order,
                    0.0,
                    entity.index(),
                )
            } else {
                SortKey::encode(renderer.sort_layer, renderer.sort_order, 0, entity.index())
            },
            crossfade: crossfade.map(|c| c.0 != 0.0).unwrap_or(false),
            double_sided: material.double_sided(),
        };

        push_draw_command(&mut draw_lists, command, list);
    }
    if let Some(mut skinned_gpu_store) = skinned_gpu_store {
        for (entity, transform, mesh_filter, renderer, skinned_renderer, crossfade) in
            skinned_renderables.iter()
        {
            if !renderer.enabled {
                continue;
            }
            if !visibility.test(entity.index()) {
                continue;
            }

            let Some(material_store) = material_store.as_ref() else {
                tracing::warn!(
                    "collect_draw_lists: skipping skinned entity {:?} because MaterialStore is missing",
                    entity
                );
                continue;
            };

            let Some(material) = material_store.material(renderer.material) else {
                // Per-frame while the skinned material is still loading.
                tracing::debug!(
                    "collect_draw_lists: skipping skinned entity {:?} with missing or unsupported material {:?}",
                    entity,
                    renderer.material
                );
                continue;
            };
            let material_info = material.pass_info();
            let list = DrawListKind::for_material(material_info.pipeline, material_info.passes);
            let is_transparent = material_info.passes.contains(MaterialPassMask::TRANSPARENT);
            if !is_transparent && !material_info.passes.contains(list.required_pass()) {
                continue;
            }
            let Some(material_bind_group) = material_bind_groups.get_or_update(
                renderer.material,
                material,
                &gpu,
                &mut buffers,
                &mut bind_groups,
                &mut textures,
                &mut runtime_textures,
                &mut samplers,
                default_materials.layout_for_pipeline(material_info.pipeline),
                default_materials.white_texture,
            ) else {
                // Per-frame until the skinned material acquires a GPU binding.
                tracing::debug!(
                    "collect_draw_lists: skipping skinned entity {:?} because material {:?} has no GPU binding",
                    entity,
                    renderer.material
                );
                continue;
            };
            let material_bind_groups =
                MaterialPassBindGroups::for_passes(material_info.passes, material_bind_group);

            let Some(mesh) = mesh_filter.mesh.get() else {
                continue;
            };
            let (bounds_center, bounds_radius) = bounding_sphere(&mesh.bounds, transform);
            let Some(vertex_bytes) = skinned_renderer.build_vertex_bytes(mesh.as_ref()) else {
                skinned_gpu_store.remove(entity, &mut buffers);
                tracing::warn!(
                    "collect_draw_lists: skipping skinned entity {:?} because skinning data does not match the mesh",
                    entity
                );
                continue;
            };
            let Some(skinned_vertex_buffer) =
                skinned_gpu_store.upload(entity, &vertex_bytes, &gpu, &mut buffers)
            else {
                continue;
            };
            live_skinned_entities.insert(entity);

            let Some(gpu_mesh) = mesh_gpu_store
                .get_or_upload(&mesh_filter.mesh, &gpu, &mut buffers)
                .cloned()
            else {
                continue;
            };
            let model_matrix = Mat4::from_scale_rotation_translation(
                transform.scale,
                transform.rotation,
                transform.position,
            );
            let model_bind_group = model_bind_groups.get_or_update(
                entity,
                &gpu,
                &mut buffers,
                &mut bind_groups,
                default_materials.model_layout,
                &model_matrix,
            );
            live_entities.insert(entity);
            live_materials.insert(renderer.material);

            let command = DrawCommand {
                entity_index: entity.index(),
                material_id: renderer.material,
                gpu_mesh,
                vertex_buffer_override: Some(skinned_vertex_buffer),
                model_matrix,
                bounds_center,
                bounds_radius,
                material_bind_groups,
                model_bind_group,
                alpha_mode: material_info.alpha_mode,
                pipeline_kind: material_info.pipeline,
                material_passes: material_info.passes,
                casts_shadows: renderer.casts_shadows,
                indirect_args_offset: None,
                sort_key: if is_transparent {
                    SortKey::encode_transparent(
                        renderer.sort_layer,
                        renderer.sort_order,
                        0.0,
                        entity.index(),
                    )
                } else {
                    SortKey::encode(renderer.sort_layer, renderer.sort_order, 0, entity.index())
                },
                crossfade: crossfade.map(|c| c.0 != 0.0).unwrap_or(false),
                double_sided: material.double_sided(),
            };

            push_draw_command(&mut draw_lists, command, list);
        }
        skinned_gpu_store.cleanup_stale(&live_skinned_entities, &mut buffers);
    }
    model_bind_groups.cleanup_stale(&live_entities, &mut buffers, &mut bind_groups);
    material_bind_groups.cleanup_stale(
        &live_materials,
        material_store.as_deref(),
        &mut buffers,
        &mut bind_groups,
        &mut textures,
    );
    draw_lists.sort();
    if let Some(mut instance_buffer) = instance_buffer {
        draw_lists.rebuild_instance_buffer(&mut instance_buffer);
        let _ = instance_buffer.upload(&gpu, &mut buffers);
    }
    // The indirect args buffer is allocated with INDIRECT usage, which requires
    // the INDIRECT_EXECUTION downlevel flag. On devices that lack it (e.g. the
    // iOS Simulator) skip building it; the draw features fall back to direct
    // draws under the same capability check.
    if let Some(mut indirect_draws) = indirect_draws {
        if gpu.supports_multi_draw_indirect() {
            draw_lists.rebuild_indirect_draws(&mut indirect_draws);
            let _ = indirect_draws.upload(&gpu, &mut buffers);
        }
    }
}

struct ActiveCameraOutput {
    viewport: CameraViewportPixels,
    color_clear: Option<wgpu::Color>,
    clear_depth: bool,
    draws_skybox: bool,
}

#[derive(Clone, Copy)]
struct ActiveCameraSettings {
    viewport: CameraViewport,
    clear_mode: CameraClearMode,
    color_clear: Option<wgpu::Color>,
    clear_depth: bool,
    draws_skybox: bool,
    target_texture: Option<u64>,
}

#[derive(Clone)]
struct CameraRenderJob {
    entity: Entity,
    camera: Camera3D,
    transform: GlobalTransform3D,
    settings: ActiveCameraSettings,
    is_main: bool,
}

impl ActiveCameraSettings {
    fn output_for_target(self, target_width: u32, target_height: u32) -> ActiveCameraOutput {
        ActiveCameraOutput {
            viewport: self
                .viewport
                .pixel_rect(target_width.max(1), target_height.max(1)),
            color_clear: self.color_clear,
            clear_depth: self.clear_depth,
            draws_skybox: self.draws_skybox,
        }
    }
}

fn clear_component(value: f32, default: f64) -> f64 {
    if value.is_finite() {
        value.clamp(0.0, 1.0) as f64
    } else {
        default
    }
}

fn camera_settings(camera: &Camera3D) -> ActiveCameraSettings {
    let (color_clear, clear_depth, draws_skybox) = match camera.clear_mode {
        CameraClearMode::Skybox => (Some(wgpu::Color::BLACK), true, true),
        CameraClearMode::SolidColor => (
            Some(wgpu::Color {
                r: clear_component(camera.clear_color[0], 0.0),
                g: clear_component(camera.clear_color[1], 0.0),
                b: clear_component(camera.clear_color[2], 0.0),
                a: clear_component(camera.clear_color[3], 1.0),
            }),
            true,
            false,
        ),
        CameraClearMode::DepthOnly => (None, true, false),
        CameraClearMode::DontClear => (None, false, false),
    };

    ActiveCameraSettings {
        viewport: camera.viewport,
        clear_mode: camera.clear_mode,
        color_clear,
        clear_depth,
        draws_skybox,
        target_texture: (camera.target_texture != 0).then_some(camera.target_texture),
    }
}

fn overlay_camera_settings(camera: &Camera3D) -> ActiveCameraSettings {
    let clear_depth = camera.clear_mode != CameraClearMode::DontClear;
    ActiveCameraSettings {
        viewport: camera.viewport,
        clear_mode: camera.clear_mode,
        color_clear: None,
        clear_depth,
        draws_skybox: false,
        target_texture: (camera.target_texture != 0).then_some(camera.target_texture),
    }
}

fn active_camera_settings(world: &acacia_ecs::World) -> ActiveCameraSettings {
    let mut best: Option<(i32, ActiveCameraSettings)> = None;
    world.query_each::<(&Camera3D, &GlobalTransform3D), ()>(|(camera, _)| {
        if camera.enabled
            && camera.render_type == CameraRenderType::Base
            && best
                .as_ref()
                .is_none_or(|(priority, _)| camera.priority > *priority)
        {
            best = Some((camera.priority, camera_settings(camera)));
        }
    });

    best.map(|(_, output)| output)
        .unwrap_or(ActiveCameraSettings {
            viewport: CameraViewport::FULL,
            clear_mode: CameraClearMode::SolidColor,
            color_clear: Some(wgpu::Color::BLACK),
            clear_depth: true,
            draws_skybox: false,
            target_texture: None,
        })
}

fn camera_render_jobs(world: &acacia_ecs::World) -> Vec<CameraRenderJob> {
    let mut base_cameras = Vec::new();
    let mut overlay_cameras = Vec::new();
    world.query_each::<(Entity, &Camera3D, &GlobalTransform3D), ()>(
        |(entity, camera, transform)| {
            if !camera.enabled {
                return;
            }

            let job = CameraRenderJob {
                entity,
                camera: camera.clone(),
                transform: *transform,
                settings: camera_settings(camera),
                is_main: false,
            };

            match camera.render_type {
                CameraRenderType::Base => base_cameras.push(job),
                CameraRenderType::Overlay => overlay_cameras.push((
                    entity,
                    CameraRenderJob {
                        settings: overlay_camera_settings(camera),
                        ..job
                    },
                )),
            }
        },
    );

    base_cameras.sort_by_key(|job| job.camera.priority);
    let main_base = base_cameras.last().map(|job| job.entity);

    let overlay_stack = world.get_resource::<CameraOverlayStack>();
    let mut jobs = Vec::new();
    for mut base in base_cameras {
        base.is_main = Some(base.entity) == main_base;
        let base_entity = base.entity;
        jobs.push(base);

        if let Some(stack) = overlay_stack {
            for overlay_entity in stack.overlays(base_entity) {
                if let Some((_, overlay_job)) = overlay_cameras
                    .iter()
                    .find(|(entity, _)| entity == overlay_entity)
                {
                    jobs.push(overlay_job.clone());
                }
            }
        }
    }

    jobs
}

fn ensure_camera_render_texture_target(
    world: &mut acacia_ecs::World,
    handle_bits: u64,
) -> Option<acacia_gpu::RenderTextureTarget> {
    use acacia_gpu::{Handle, RenderTexture, RenderTextureRegistry};

    if world.get_resource::<GpuDevice>().is_none()
        || world.get_resource::<TextureStore>().is_none()
        || world.get_resource::<RenderTextureRegistry>().is_none()
    {
        tracing::error!(
            "camera render target requires GpuDevice, TextureStore, and RenderTextureRegistry"
        );
        return None;
    }

    let gpu = world.remove_resource::<GpuDevice>().unwrap();
    let mut textures = world.remove_resource::<TextureStore>().unwrap();
    let mut render_textures = world.remove_resource::<RenderTextureRegistry>().unwrap();
    let handle: Handle<RenderTexture> = unsafe { Handle::from_bits(handle_bits) };
    let target = render_textures.ensure_gpu_target(handle, &gpu, &mut textures);
    if target.is_none() {
        tracing::error!("camera render target handle {handle_bits} is invalid");
    }
    world.insert_resource(gpu);
    world.insert_resource(textures);
    world.insert_resource(render_textures);
    target
}

fn upload_camera_uniforms_for_job(world: &mut acacia_ecs::World, job: &CameraRenderJob) -> bool {
    if world.get_resource::<GpuDevice>().is_none()
        || world.get_resource::<BufferStore>().is_none()
        || world.get_resource::<CameraUniformBuffer>().is_none()
    {
        return false;
    }

    let camera_buf = world.remove_resource::<CameraUniformBuffer>().unwrap();
    {
        let gpu = world.resource::<GpuDevice>();
        let buffers = world.resource::<BufferStore>();
        camera_buf.upload(gpu, buffers, &camera_uniforms(&job.camera, &job.transform));
    }
    world.insert_resource(camera_buf);
    true
}

fn rebuild_visibility_for_camera(world: &mut acacia_ecs::World, job: &CameraRenderJob) {
    let frustum = job.camera.frustum(&job.transform);
    let mut visibility = world
        .remove_resource::<VisibilityBitset>()
        .unwrap_or_default();
    visibility.clear();

    let entities = world.all_entities().collect::<Vec<_>>();
    for entity in entities {
        let Some(transform) = world.get_component::<GlobalTransform3D>(entity) else {
            continue;
        };
        let Some(mesh_filter) = world.get_component::<MeshFilter>(entity) else {
            continue;
        };
        let entity_layers = world
            .get_component::<Layers>(entity)
            .copied()
            .unwrap_or_default();
        if !entity_layers.intersects(job.camera.culling_mask) {
            continue;
        }
        let Some(mesh) = mesh_filter.mesh.get() else {
            continue;
        };
        let (center, radius) = bounding_sphere(&mesh.bounds, transform);
        visibility.set(entity.index(), frustum.contains_sphere(center, radius));
    }

    world.insert_resource(visibility);
}

fn collect_draw_lists_for_camera(world: &mut acacia_ecs::World, job: &CameraRenderJob) -> bool {
    if world.get_resource::<GpuDevice>().is_none()
        || world.get_resource::<BufferStore>().is_none()
        || world.get_resource::<BindGroupStore>().is_none()
        || world.get_resource::<TextureStore>().is_none()
        || world.get_resource::<Tex2DRegistry>().is_none()
        || world.get_resource::<SamplerCache>().is_none()
        || world.get_resource::<MeshGpuStore>().is_none()
        || world.get_resource::<ModelBindGroupStore>().is_none()
        || world.get_resource::<MaterialBindGroupStore>().is_none()
        || world.get_resource::<UnlitPipelineRes>().is_none()
        || world.get_resource::<DefaultMaterialBindGroups>().is_none()
        || world.get_resource::<MaterialStore>().is_none()
        || world.get_resource::<VisibilityBitset>().is_none()
    {
        return false;
    }

    let gpu = world.remove_resource::<GpuDevice>().unwrap();
    let mut buffers = world.remove_resource::<BufferStore>().unwrap();
    let mut bind_groups = world.remove_resource::<BindGroupStore>().unwrap();
    let mut textures = world.remove_resource::<TextureStore>().unwrap();
    let mut runtime_textures = world.remove_resource::<Tex2DRegistry>().unwrap();
    let mut samplers = world.remove_resource::<SamplerCache>().unwrap();
    let mut mesh_gpu_store = world.remove_resource::<MeshGpuStore>().unwrap();
    let mut model_bind_groups = world.remove_resource::<ModelBindGroupStore>().unwrap();
    let mut material_bind_groups = world.remove_resource::<MaterialBindGroupStore>().unwrap();
    let mut draw_lists = world.remove_resource::<DrawLists>().unwrap_or_default();
    let mut skinned_gpu_store = world.remove_resource::<SkinnedMeshGpuStore>();
    let mut billboard_quad = world
        .remove_resource::<BillboardQuadGpuMesh>()
        .unwrap_or_else(BillboardQuadGpuMesh::new);
    let mut instance_buffer = world.remove_resource::<InstanceBuffer>();
    let mut indirect_draws = world.remove_resource::<IndirectDrawBuffer>();
    draw_lists.clear();

    let mut live_entities: HashSet<Entity> = HashSet::new();
    let mut live_materials = HashSet::new();
    let mut live_skinned_entities: HashSet<Entity> = HashSet::new();
    {
        let visibility = world.resource::<VisibilityBitset>();
        let unlit_pipeline = world.resource::<UnlitPipelineRes>();
        let default_materials = world.resource::<DefaultMaterialBindGroups>();
        let material_store = world.resource::<MaterialStore>();
        let vertex_overrides = world.get_resource::<MeshVertexOverrideStore>();
        let entities = world.all_entities().collect::<Vec<_>>();
        let frustum = job.camera.frustum(&job.transform);

        for entity in &entities {
            let entity = *entity;
            let Some(transform) = world.get_component::<GlobalTransform3D>(entity) else {
                continue;
            };
            let Some(mesh_filter) = world.get_component::<MeshFilter>(entity) else {
                continue;
            };
            let Some(renderer) = world.get_component::<MeshRenderer>(entity) else {
                continue;
            };
            if world.get_component::<SkinnedMeshRenderer>(entity).is_some() {
                continue;
            }
            if !renderer.enabled || !visibility.test(entity.index()) {
                continue;
            }

            let Some(material) = material_store.material(renderer.material) else {
                // Per-frame while the referenced material is still loading.
                tracing::trace!(
                    "collect_draw_lists: skipping entity {:?} with missing or unsupported material {:?}",
                    entity,
                    renderer.material
                );
                continue;
            };
            let material_info = material.pass_info();
            let list = DrawListKind::for_material(material_info.pipeline, material_info.passes);
            let is_transparent = material_info.passes.contains(MaterialPassMask::TRANSPARENT);
            if !is_transparent && !material_info.passes.contains(list.required_pass()) {
                continue;
            }
            let Some(material_bind_group) = material_bind_groups.get_or_update(
                renderer.material,
                material,
                &gpu,
                &mut buffers,
                &mut bind_groups,
                &mut textures,
                &mut runtime_textures,
                &mut samplers,
                default_materials.layout_for_pipeline(material_info.pipeline),
                default_materials.white_texture,
            ) else {
                tracing::debug!(
                    "collect_draw_lists: skipping entity {:?} because material {:?} has no GPU binding",
                    entity,
                    renderer.material
                );
                continue;
            };
            let material_bind_groups =
                MaterialPassBindGroups::for_passes(material_info.passes, material_bind_group);

            let lod_level = world
                .get_component::<LodIndex>(entity)
                .map(|l| l.0)
                .unwrap_or(0);
            let selected_mesh = mesh_filter.lod_mesh(lod_level);
            let bounds_mesh = selected_mesh.get().or_else(|| mesh_filter.mesh.get());
            let Some(bounds_mesh) = bounds_mesh else {
                continue;
            };
            let (bounds_center, bounds_radius) = bounding_sphere(&bounds_mesh.bounds, transform);
            let Some(gpu_mesh) = resolve_lod_gpu_mesh(
                mesh_filter,
                lod_level,
                &mut mesh_gpu_store,
                &gpu,
                &mut buffers,
            ) else {
                continue;
            };
            let model_matrix = Mat4::from_scale_rotation_translation(
                transform.scale,
                transform.rotation,
                transform.position,
            );
            let model_bind_group = model_bind_groups.get_or_update(
                entity,
                &gpu,
                &mut buffers,
                &mut bind_groups,
                unlit_pipeline.model_bg_layout,
                &model_matrix,
            );
            let vertex_buffer_override =
                vertex_overrides.and_then(|overrides| overrides.get(entity));
            live_entities.insert(entity);
            live_materials.insert(renderer.material);

            let crossfade = world
                .get_component::<LodCrossfade>(entity)
                .map(|c| c.0 != 0.0)
                .unwrap_or(false);
            let camera_distance = transform.position.distance(job.transform.position);
            let command = DrawCommand {
                entity_index: entity.index(),
                material_id: renderer.material,
                gpu_mesh,
                vertex_buffer_override,
                model_matrix,
                bounds_center,
                bounds_radius,
                material_bind_groups,
                model_bind_group,
                alpha_mode: material_info.alpha_mode,
                pipeline_kind: material_info.pipeline,
                material_passes: material_info.passes,
                casts_shadows: renderer.casts_shadows,
                indirect_args_offset: None,
                sort_key: if is_transparent {
                    SortKey::encode_transparent(
                        renderer.sort_layer,
                        renderer.sort_order,
                        camera_distance,
                        entity.index(),
                    )
                } else {
                    SortKey::encode(renderer.sort_layer, renderer.sort_order, 0, entity.index())
                },
                crossfade,
                double_sided: material.double_sided(),
            };

            push_draw_command(&mut draw_lists, command, list);
        }

        if let Some(store) = skinned_gpu_store.as_mut() {
            for entity in &entities {
                let entity = *entity;
                let Some(transform) = world.get_component::<GlobalTransform3D>(entity) else {
                    continue;
                };
                let Some(mesh_filter) = world.get_component::<MeshFilter>(entity) else {
                    continue;
                };
                let Some(renderer) = world.get_component::<MeshRenderer>(entity) else {
                    continue;
                };
                let Some(skinned_renderer) = world.get_component::<SkinnedMeshRenderer>(entity)
                else {
                    continue;
                };
                if !renderer.enabled || !visibility.test(entity.index()) {
                    continue;
                }

                let Some(material) = material_store.material(renderer.material) else {
                    tracing::debug!(
                        "collect_draw_lists: skipping skinned entity {:?} with missing or unsupported material {:?}",
                        entity,
                        renderer.material
                    );
                    continue;
                };
                let material_info = material.pass_info();
                let list = DrawListKind::for_material(material_info.pipeline, material_info.passes);
                let is_transparent = material_info.passes.contains(MaterialPassMask::TRANSPARENT);
                if !is_transparent && !material_info.passes.contains(list.required_pass()) {
                    continue;
                }
                let Some(material_bind_group) = material_bind_groups.get_or_update(
                    renderer.material,
                    material,
                    &gpu,
                    &mut buffers,
                    &mut bind_groups,
                    &mut textures,
                    &mut runtime_textures,
                    &mut samplers,
                    default_materials.layout_for_pipeline(material_info.pipeline),
                    default_materials.white_texture,
                ) else {
                    tracing::debug!(
                        "collect_draw_lists: skipping skinned entity {:?} because material {:?} has no GPU binding",
                        entity,
                        renderer.material
                    );
                    continue;
                };
                let material_bind_groups =
                    MaterialPassBindGroups::for_passes(material_info.passes, material_bind_group);

                let Some(mesh) = mesh_filter.mesh.get() else {
                    continue;
                };
                let (bounds_center, bounds_radius) = bounding_sphere(&mesh.bounds, transform);
                let Some(vertex_bytes) = skinned_renderer.build_vertex_bytes(mesh.as_ref()) else {
                    store.remove(entity, &mut buffers);
                    tracing::warn!(
                        "collect_draw_lists: skipping skinned entity {:?} because skinning data does not match the mesh",
                        entity
                    );
                    continue;
                };
                let Some(skinned_vertex_buffer) =
                    store.upload(entity, &vertex_bytes, &gpu, &mut buffers)
                else {
                    continue;
                };
                live_skinned_entities.insert(entity);

                let Some(gpu_mesh) = mesh_gpu_store
                    .get_or_upload(&mesh_filter.mesh, &gpu, &mut buffers)
                    .cloned()
                else {
                    continue;
                };
                let model_matrix = Mat4::from_scale_rotation_translation(
                    transform.scale,
                    transform.rotation,
                    transform.position,
                );
                let model_bind_group = model_bind_groups.get_or_update(
                    entity,
                    &gpu,
                    &mut buffers,
                    &mut bind_groups,
                    unlit_pipeline.model_bg_layout,
                    &model_matrix,
                );
                live_entities.insert(entity);
                live_materials.insert(renderer.material);

                let crossfade = world
                    .get_component::<LodCrossfade>(entity)
                    .map(|c| c.0 != 0.0)
                    .unwrap_or(false);
                let camera_distance = transform.position.distance(job.transform.position);
                let command = DrawCommand {
                    entity_index: entity.index(),
                    material_id: renderer.material,
                    gpu_mesh,
                    vertex_buffer_override: Some(skinned_vertex_buffer),
                    model_matrix,
                    bounds_center,
                    bounds_radius,
                    material_bind_groups,
                    model_bind_group,
                    alpha_mode: material_info.alpha_mode,
                    pipeline_kind: material_info.pipeline,
                    material_passes: material_info.passes,
                    casts_shadows: renderer.casts_shadows,
                    indirect_args_offset: None,
                    sort_key: if is_transparent {
                        SortKey::encode_transparent(
                            renderer.sort_layer,
                            renderer.sort_order,
                            camera_distance,
                            entity.index(),
                        )
                    } else {
                        SortKey::encode(renderer.sort_layer, renderer.sort_order, 0, entity.index())
                    },
                    crossfade,
                    double_sided: material.double_sided(),
                };

                push_draw_command(&mut draw_lists, command, list);
            }
            store.cleanup_stale(&live_skinned_entities, &mut buffers);
        }

        for entity in &entities {
            let entity = *entity;
            let Some(transform) = world.get_component::<GlobalTransform3D>(entity) else {
                continue;
            };
            let Some(renderer) = world.get_component::<BillboardRenderer>(entity) else {
                continue;
            };
            if !renderer.enabled {
                continue;
            }
            let entity_layers = world
                .get_component::<Layers>(entity)
                .copied()
                .unwrap_or_default();
            if !entity_layers.intersects(job.camera.culling_mask) {
                continue;
            }
            let size = sanitized_size(renderer.size);
            let radius = size.x.max(size.y) * transform.scale.length().max(1.0) * 0.5;
            if !frustum.contains_sphere(transform.position, radius) {
                continue;
            }

            let Some(prepared) = prepare_material_draw(
                "billboard",
                entity,
                renderer.material,
                material_store,
                &mut material_bind_groups,
                &gpu,
                &mut buffers,
                &mut bind_groups,
                &mut textures,
                &mut runtime_textures,
                &mut samplers,
                default_materials,
            ) else {
                continue;
            };
            let Some(gpu_mesh) = billboard_quad.get_or_upload(&gpu, &mut buffers).cloned() else {
                continue;
            };
            let model_matrix = billboard_model_matrix(
                transform.position,
                renderer.size,
                transform.scale,
                &job.transform,
            );
            let model_bind_group = model_bind_groups.get_or_update(
                entity,
                &gpu,
                &mut buffers,
                &mut bind_groups,
                unlit_pipeline.model_bg_layout,
                &model_matrix,
            );
            live_entities.insert(entity);
            live_materials.insert(renderer.material);

            let crossfade = world
                .get_component::<LodCrossfade>(entity)
                .map(|c| c.0 != 0.0)
                .unwrap_or(false);
            let camera_distance = transform.position.distance(job.transform.position);
            let command = DrawCommand {
                entity_index: entity.index(),
                material_id: renderer.material,
                gpu_mesh,
                vertex_buffer_override: None,
                model_matrix,
                bounds_center: transform.position,
                bounds_radius: radius,
                material_bind_groups: prepared.material_bind_groups,
                model_bind_group,
                alpha_mode: prepared.alpha_mode,
                pipeline_kind: prepared.pipeline_kind,
                material_passes: prepared.material_passes,
                casts_shadows: false,
                indirect_args_offset: None,
                sort_key: if prepared.is_transparent {
                    SortKey::encode_transparent(
                        renderer.sort_layer,
                        renderer.sort_order,
                        camera_distance,
                        entity.index(),
                    )
                } else {
                    SortKey::encode(renderer.sort_layer, renderer.sort_order, 0, entity.index())
                },
                crossfade,
                double_sided: prepared.double_sided,
            };
            push_draw_command(&mut draw_lists, command, prepared.list);
        }
    }

    model_bind_groups.cleanup_stale(&live_entities, &mut buffers, &mut bind_groups);
    material_bind_groups.cleanup_stale(
        &live_materials,
        Some(world.resource::<MaterialStore>()),
        &mut buffers,
        &mut bind_groups,
        &mut textures,
    );
    draw_lists.sort();
    if let Some(instances) = instance_buffer.as_mut() {
        draw_lists.rebuild_instance_buffer(instances);
        // Reconcile the hash `material_id` packed by `rebuild_instance_buffer`
        // with the dense bindless slots the GPU-driven unlit fragment indexes,
        // for the draws routed through that path this frame (no-op otherwise).
        if let Some(slots) = world.get_resource::<crate::gpu_driven_unlit::BindlessInstanceSlots>()
        {
            instances.remap_material_ids(&slots.0);
        }
        let _ = instances.upload(&gpu, &mut buffers);
    }
    if let Some(indirect) = indirect_draws.as_mut() {
        if gpu.supports_multi_draw_indirect() {
            draw_lists.rebuild_indirect_draws(indirect);
            let _ = indirect.upload(&gpu, &mut buffers);
        }
    }

    world.insert_resource(gpu);
    world.insert_resource(buffers);
    world.insert_resource(bind_groups);
    world.insert_resource(textures);
    world.insert_resource(runtime_textures);
    world.insert_resource(samplers);
    world.insert_resource(mesh_gpu_store);
    world.insert_resource(model_bind_groups);
    world.insert_resource(material_bind_groups);
    world.insert_resource(draw_lists);
    world.insert_resource(billboard_quad);
    if let Some(instances) = instance_buffer {
        world.insert_resource(instances);
    }
    if let Some(store) = skinned_gpu_store {
        world.insert_resource(store);
    }
    if let Some(indirect) = indirect_draws {
        world.insert_resource(indirect);
    }
    true
}

fn prepare_camera_render_job(world: &mut acacia_ecs::World, job: &CameraRenderJob) {
    let _ = upload_camera_uniforms_for_job(world, job);
    rebuild_visibility_for_camera(world, job);
    let _ = collect_draw_lists_for_camera(world, job);
}

fn viewport_covers_target(
    viewport: CameraViewportPixels,
    target_width: u32,
    target_height: u32,
) -> bool {
    viewport.x == 0
        && viewport.y == 0
        && viewport.width == target_width.max(1)
        && viewport.height == target_height.max(1)
}

fn render_one_camera_output(
    world: &mut acacia_ecs::World,
    graph: &mut acacia_render::graph::RenderGraph,
    frame_target: &acacia_render::frame_target::FrameTarget,
    target_settings: &acacia_render::RenderTargetSettings,
    camera_settings: ActiveCameraSettings,
    current_camera: acacia_render::CurrentRenderCamera,
    current_view: Option<acacia_render::CurrentRenderView>,
) {
    use acacia_gpu::{BufferPool, PipelineCache, SamplerCache, TexturePool};
    use acacia_render::pipeline::RenderPipeline;

    let mut output_texture = frame_target.texture;
    let mut output_width = frame_target.width;
    let mut output_height = frame_target.height;

    if let Some(target_handle) = camera_settings.target_texture {
        let Some(target) = ensure_camera_render_texture_target(world, target_handle) else {
            return;
        };
        output_texture = target.color_texture;
        output_width = target.width;
        output_height = target.height;
    }
    world.insert_resource(current_camera);
    match current_view {
        Some(view) => world.insert_resource(view),
        None => {
            if world
                .get_resource::<acacia_render::CurrentRenderView>()
                .is_some_and(|view| view.space == RenderViewSpace::World3D)
            {
                world.remove_resource::<acacia_render::CurrentRenderView>();
            }
        }
    }

    graph.clear();
    let output = camera_settings.output_for_target(output_width, output_height);
    graph.set_viewport_rect(
        output.viewport.x,
        output.viewport.y,
        output.viewport.width,
        output.viewport.height,
    );
    graph.set_sample_count(target_settings.valid_sample_count());
    let color_clear = if viewport_covers_target(output.viewport, output_width, output_height) {
        output.color_clear
    } else {
        None
    };
    if let Some(color) = color_clear {
        graph.set_clear_color(color);
    } else {
        graph.set_color_load();
    }
    graph.set_depth_clear(output.clear_depth);
    graph.import_texture(frame_target.output_resource(), output_texture);
    world.insert_resource(CurrentRenderCameraOutput {
        clear_mode: camera_settings.clear_mode,
        clears_color: color_clear.is_some(),
        clears_depth: output.clear_depth,
        draws_skybox: output.draws_skybox,
    });

    // Seed the build-time multiview capability flag from the device *before*
    // building the graph. Shadow/lighting features read this to pick the
    // multiview cascade-array path vs the single-atlas fallback; `GpuDevice`
    // is still present here but is removed below before graph execution.
    let multiview_support = world
        .get_resource::<GpuDevice>()
        .map(|gpu| gpu.supports_multiview())
        .unwrap_or(false);
    world.insert_resource(acacia_render::MultiviewSupport(multiview_support));

    let pipeline = world.resource::<RenderPipeline>();
    pipeline.build_graph(graph, world);
    graph.set_output(frame_target.output_resource());

    let has_textures = world.get_resource::<TextureStore>().is_some();
    let has_buffers = world.get_resource::<BufferStore>().is_some();
    let has_buffer_pool = world.get_resource::<BufferPool>().is_some();
    let has_pool = world.get_resource::<TexturePool>().is_some();

    if has_textures && has_buffers && has_buffer_pool && has_pool {
        let gpu = world.remove_resource::<GpuDevice>().unwrap();
        let mut pool = world.remove_resource::<TexturePool>().unwrap();
        let mut buffer_pool = world.remove_resource::<BufferPool>().unwrap();
        let mut textures = world.remove_resource::<TextureStore>().unwrap();
        let mut buffers = world.remove_resource::<BufferStore>().unwrap();
        let pipelines = world.remove_resource::<PipelineCache>().unwrap_or_default();
        let bind_groups = world
            .remove_resource::<BindGroupStore>()
            .unwrap_or_default();
        let samplers = world.remove_resource::<SamplerCache>().unwrap_or_default();

        // With `profiler-gpu`, route through the profiled execute so the render
        // graph stamps each pass with GPU timestamps. The previous frame's
        // timestamps are read back first (1-frame latency) and deposited into
        // PendingGpuPassTimings, which acacia-app's profiler_finalize drains into
        // the next FrameRecord. Assumes a single profiled execute per frame (the
        // editor viewport, the only build that enables this feature, is
        // single-camera); a no-op when no GpuProfiler resource is present.
        #[cfg(feature = "profiler-gpu")]
        let result = {
            if let Some(mut profiler) = world.remove_resource::<acacia_render::GpuProfiler>() {
                let previous = profiler.resolve(&gpu);
                if !previous.is_empty() {
                    if let Some(pending) =
                        world.get_resource_mut::<acacia_app::PendingGpuPassTimings>()
                    {
                        pending.0 = previous;
                    }
                }
                profiler.begin_frame(0);
                let mut pass_names = Vec::new();
                let r = graph.execute_with_world_profiled(
                    &gpu,
                    &mut pool,
                    &mut buffer_pool,
                    &mut textures,
                    &mut buffers,
                    &pipelines,
                    &bind_groups,
                    &samplers,
                    world,
                    Some(profiler.pool()),
                    Some(&mut pass_names),
                );
                profiler.record_passes(pass_names);
                world.insert_resource(profiler);
                r
            } else {
                graph.execute_with_world(
                    &gpu,
                    &mut pool,
                    &mut buffer_pool,
                    &mut textures,
                    &mut buffers,
                    &pipelines,
                    &bind_groups,
                    &samplers,
                    world,
                )
            }
        };
        #[cfg(not(feature = "profiler-gpu"))]
        let result = graph.execute_with_world(
            &gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
            world,
        );

        if let Err(e) = result {
            tracing::error!("render graph execution failed: {e}");
        }

        world.insert_resource(gpu);
        world.insert_resource(pool);
        world.insert_resource(buffer_pool);
        world.insert_resource(textures);
        world.insert_resource(buffers);
        world.insert_resource(pipelines);
        world.insert_resource(bind_groups);
        world.insert_resource(samplers);
    }
}

/// Exclusive system that runs in Phase::Render. Clears the render graph,
/// builds it from the pipeline's active features, then compiles and executes.
///
/// This replaces per-plugin render-phase systems. All rendering work is now
/// expressed as RenderFeature instances added to the RenderPipeline resource.
pub fn render_pipeline_system(world: &mut acacia_ecs::World) {
    use acacia_render::frame_target::FrameTarget;
    use acacia_render::graph::RenderGraph;
    use acacia_render::pipeline::RenderPipeline;
    use acacia_render::RenderTargetSettings;

    let has_gpu = world.get_resource::<GpuDevice>().is_some();
    let has_graph = world.get_resource::<RenderGraph>().is_some();
    let has_pipeline = world.get_resource::<RenderPipeline>().is_some();
    let frame_target = world.get_resource::<FrameTarget>().cloned();

    if !has_gpu || !has_graph || !has_pipeline || frame_target.is_none() {
        return;
    }
    let frame_target = frame_target.unwrap();
    let target_settings = world
        .get_resource::<RenderTargetSettings>()
        .copied()
        .unwrap_or_default();
    {
        let pipeline = world.resource::<RenderPipeline>();
        if let Err(errors) = pipeline.validate() {
            for error in errors {
                tracing::error!("render pipeline validation failed: {error}");
            }
            return;
        }
    }

    // Build the graph from features. We must temporarily remove resources to
    // avoid borrow conflicts (RenderPipeline::build_graph needs &World but
    // we also need &mut RenderGraph).
    let mut graph = world.remove_resource::<RenderGraph>().unwrap();

    let jobs = camera_render_jobs(world);
    if jobs.is_empty() {
        let camera_settings = active_camera_settings(world);
        render_one_camera_output(
            world,
            &mut graph,
            &frame_target,
            &target_settings,
            camera_settings,
            acacia_render::CurrentRenderCamera {
                entity: None,
                is_main: true,
                target_texture: camera_settings.target_texture,
            },
            None,
        );
    } else {
        for job in jobs {
            prepare_camera_render_job(world, &job);
            let current_view = acacia_render::CurrentRenderView::from_camera3d(
                job.entity,
                &job.camera,
                &job.transform,
            );
            render_one_camera_output(
                world,
                &mut graph,
                &frame_target,
                &target_settings,
                job.settings,
                acacia_render::CurrentRenderCamera {
                    entity: Some(job.entity),
                    is_main: job.is_main,
                    target_texture: job.settings.target_texture,
                },
                Some(current_view),
            );
        }
    }

    world.insert_resource(graph);
}

#[cfg(test)]
mod camera_job_tests;
#[cfg(test)]
mod tests;
