use super::*;
use acacia_core::engine::EntityBits;

pub(super) struct GeometryCandidate {
    pub(super) vertex_buffer: GpuBufferId,
    pub(super) index_buffer: GpuBufferId,
    pub(super) index_count: u32,
    pub(super) instance_range: std::ops::Range<u32>,
    pub(super) sort_key: u64,
    pub(super) bounds_center: Vec3,
}

pub(super) fn is_default_opaque_list(desc: &RendererListDesc) -> bool {
    *desc.pass_tag() == MaterialPassTag::OPAQUE
        && desc.sort_criteria() == RenderSortCriteria::CommonOpaque
        && desc.culling_mask().is_none()
        && desc.culling_results().is_none()
        && desc.override_material().is_none()
        && desc.override_state().is_none()
        && desc.view_matrix().is_none()
        && desc.projection_matrix().is_none()
}

/// The pass a script names by index. A surface material has none: the engine
/// composes its passes.
pub(super) fn authored_pass(asset: &AuthoredMaterialAsset, index: u32) -> Option<&MaterialPass> {
    asset.shader.render.explicit_passes()?.get(index as usize)
}

pub(super) fn resolve_target_formats(
    world: &World,
    res: &RenderResources<'_>,
    color_targets: &[acacia_render::VirtualResourceId],
    depth_target: Option<acacia_render::VirtualResourceId>,
) -> TargetFormats {
    let settings = world
        .get_resource::<RenderTargetSettings>()
        .map(|s| *s)
        .unwrap_or_default();
    let mut sample_count = settings.sample_count();
    let color = color_targets.first().and_then(|&id| {
        let handle = res.allocations.attachment_handle(id)?;
        let tex = res.textures.texture(handle).ok()?;
        sample_count = tex.sample_count();
        Some(tex.format())
    });
    let depth = depth_target.and_then(|id| {
        let handle = res.allocations.attachment_handle(id)?;
        let tex = res.textures.texture(handle).ok()?;
        if color.is_none() {
            sample_count = tex.sample_count();
        }
        Some(tex.format())
    });
    TargetFormats {
        color,
        depth,
        sample_count: sample_count.max(1),
    }
}

pub(super) fn matches_default_hdr_target(world: &World, target: TargetFormats) -> bool {
    let Some(unlit) = world.get_resource::<UnlitPipelineRes>() else {
        return true;
    };
    target.color == Some(unlit.target.hdr_format)
        && target.depth == Some(unlit.target.depth_format)
        && target.sample_count == unlit.target.sample_count
}

pub(super) fn try_default_builtin_pipeline(
    world: &World,
    kind: MaterialPipelineKind,
    shader: &crate::draw::DrawShader,
    alpha_mode: AlphaMode,
    double_sided: bool,
    target: TargetFormats,
) -> Option<RenderPipeline> {
    if !matches_default_hdr_target(world, target) {
        return None;
    }
    match kind {
        MaterialPipelineKind::Unlit => world
            .get_resource::<UnlitPipelineRes>()
            .and_then(|res| res.family(shader).ok()?.pipeline_for(alpha_mode, double_sided).ok()),
        MaterialPipelineKind::Lit => world
            .get_resource::<LitPipelineRes>()
            .and_then(|res| res.pipeline_for(alpha_mode).ok()),
        MaterialPipelineKind::Stylized => world
            .get_resource::<StylizedPipelineRes>()
            .and_then(|res| res.pipeline_for(alpha_mode).ok()),
        MaterialPipelineKind::Pbr => None,
    }
}

pub(super) fn resolve_camera_bind_group(
    res: &RenderResources<'_>,
    camera_ub: &CameraUniformBuffer,
    view_override: Option<Mat4>,
    proj_override: Option<Mat4>,
) -> Option<(BindGroup, Vec3)> {
    let base = camera_ub.snapshot().unwrap_or(CameraUniforms {
        view: Mat4::IDENTITY.to_cols_array_2d(),
        proj: Mat4::IDENTITY.to_cols_array_2d(),
        view_proj: Mat4::IDENTITY.to_cols_array_2d(),
        inv_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
        camera_position: [0.0; 3],
        near: 0.1,
        far: 1000.0,
        frame_index: 0,
        _pad_before_vec3: [0.0; 2],
        _padding: [0.0; 3],
        pre_exposure: 1.0,
        unjittered_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
        prev_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
        jitter: [0.0; 2],
        prev_jitter: [0.0; 2],
    });
    if view_override.is_none() && proj_override.is_none() {
        let bg = res.bind_groups.get_group(camera_ub.bind_group).ok()?.clone();
        return Some((bg, Vec3::from_array(base.camera_position)));
    }
    let view = view_override.unwrap_or_else(|| Mat4::from_cols_array_2d(&base.view));
    let proj = proj_override.unwrap_or_else(|| Mat4::from_cols_array_2d(&base.proj));
    let view_proj = proj * view;
    let inv_view_proj = view_proj.inverse();
    let cam_pos = view.inverse().w_axis.truncate();
    let overridden = CameraUniforms {
        view: view.to_cols_array_2d(),
        proj: proj.to_cols_array_2d(),
        view_proj: view_proj.to_cols_array_2d(),
        inv_view_proj: inv_view_proj.to_cols_array_2d(),
        camera_position: cam_pos.to_array(),
        unjittered_view_proj: view_proj.to_cols_array_2d(),
        ..base
    };
    let buffer = res
        .gpu
        .create_buffer_init(&BufferInitDescriptor {
            label: Some("render_graph_override_camera"),
            contents: bytemuck::bytes_of(&overridden),
            usage: BufferUsages::UNIFORM,
        })
        .ok()?;
    let layout = res.bind_groups.get_layout(camera_ub.layout).ok()?;
    let bg = res
        .gpu
        .create_bind_group(&BindGroupDescriptor {
            lifetime: acacia_rhi::BindGroupLifetime::Transient,
            label: Some("render_graph_override_camera_bg"),
            layout,
            entries: &[BindGroupEntry {
                binding: 0,
                resource: BindingResource::Buffer(BufferBinding {
                    buffer: &buffer,
                    offset: 0,
                    size: None,
                }),
            }],
        })
        .ok()?;
    Some((bg, cam_pos))
}

pub(super) fn matches_culling_mask(table: Option<&InstanceTable>, slot: u32, culling_mask: Option<u32>) -> bool {
    let Some(mask) = culling_mask else {
        return true;
    };
    let Some(table) = table else {
        return true;
    };
    if (slot as usize) >= table.len() {
        return false;
    }
    (table.record(slot).layer_mask & mask) != 0
}

pub(super) fn matches_culling_filter(
    table: Option<&InstanceTable>,
    slot: u32,
    entity_index: u32,
    culling_mask: Option<u32>,
    culling_results: Option<&CullingResults>,
) -> bool {
    if let Some(results) = culling_results
        && !acacia_render::engine::culling_results_contains_index(results, entity_index)
    {
        return false;
    }
    let effective_mask = culling_mask.or_else(|| culling_results.map(|results| results.culling_mask().value()));
    matches_culling_mask(table, slot, effective_mask)
}

pub(super) fn sort_indices(
    indices: &mut [usize],
    criteria: RenderSortCriteria,
    camera_pos: Vec3,
    key_of: impl Fn(usize) -> (u64, Vec3),
) {
    match criteria {
        RenderSortCriteria::None => {}
        RenderSortCriteria::CommonOpaque => {
            indices.sort_by(|&a, &b| {
                let (ka, pa) = key_of(a);
                let (kb, pb) = key_of(b);
                ka.cmp(&kb).then_with(|| {
                    let da = pa.distance_squared(camera_pos);
                    let db = pb.distance_squared(camera_pos);
                    da.total_cmp(&db)
                })
            });
        }
        RenderSortCriteria::FrontToBack => {
            indices.sort_by(|&a, &b| {
                let (_, pa) = key_of(a);
                let (_, pb) = key_of(b);
                pa.distance_squared(camera_pos)
                    .total_cmp(&pb.distance_squared(camera_pos))
            });
        }
        RenderSortCriteria::CommonTransparent | RenderSortCriteria::BackToFront => {
            indices.sort_by(|&a, &b| {
                let (_, pa) = key_of(a);
                let (_, pb) = key_of(b);
                pb.distance_squared(camera_pos)
                    .total_cmp(&pa.distance_squared(camera_pos))
            });
        }
        _ => {}
    }
}

pub(super) fn sort_geometry_candidates(
    candidates: &mut [GeometryCandidate],
    criteria: RenderSortCriteria,
    camera_pos: Vec3,
) {
    match criteria {
        RenderSortCriteria::None => {}
        RenderSortCriteria::CommonOpaque => {
            candidates.sort_by(|a, b| {
                a.sort_key.cmp(&b.sort_key).then_with(|| {
                    a.bounds_center
                        .distance_squared(camera_pos)
                        .total_cmp(&b.bounds_center.distance_squared(camera_pos))
                })
            });
        }
        RenderSortCriteria::FrontToBack => {
            candidates.sort_by(|a, b| {
                a.bounds_center
                    .distance_squared(camera_pos)
                    .total_cmp(&b.bounds_center.distance_squared(camera_pos))
            });
        }
        RenderSortCriteria::CommonTransparent | RenderSortCriteria::BackToFront => {
            candidates.sort_by(|a, b| {
                b.bounds_center
                    .distance_squared(camera_pos)
                    .total_cmp(&a.bounds_center.distance_squared(camera_pos))
            });
        }
        _ => {}
    }
}

pub(super) fn collect_override_candidates(
    draw_lists: &DrawLists,
    pass_tag: &MaterialPassTag,
    table: Option<&InstanceTable>,
    culling_mask: Option<u32>,
    culling_results: Option<&CullingResults>,
    out: &mut Vec<GeometryCandidate>,
) {
    let push_builtin = |list: &[DrawCommand], out: &mut Vec<GeometryCandidate>| {
        for cmd in list {
            if matches_culling_filter(table, cmd.slot, cmd.entity_index, culling_mask, culling_results) {
                out.push(GeometryCandidate {
                    vertex_buffer: cmd.vertex_buffer(),
                    index_buffer: cmd.gpu_mesh.index_buffer,
                    index_count: cmd.gpu_mesh.index_count,
                    instance_range: cmd.instance_range(),
                    sort_key: cmd.sort_key.0,
                    bounds_center: cmd.bounds_center,
                });
            }
        }
    };
    let push_authored =
        |list: &[AuthoredDrawCommand], filter_tag: Option<&MaterialPassTag>, out: &mut Vec<GeometryCandidate>| {
            for cmd in list {
                if filter_tag.is_some_and(|tag| cmd.tag != *tag) {
                    continue;
                }
                if matches_culling_filter(table, cmd.slot, cmd.entity.index(), culling_mask, culling_results) {
                    out.push(GeometryCandidate {
                        vertex_buffer: cmd.vertex_buffer(),
                        index_buffer: cmd.gpu_mesh.index_buffer,
                        index_count: cmd.gpu_mesh.index_count,
                        instance_range: cmd.instance_range(),
                        sort_key: cmd.sort_key.0,
                        bounds_center: cmd.bounds_center,
                    });
                }
            }
        };

    if *pass_tag == MaterialPassTag::OPAQUE {
        push_builtin(&draw_lists.unlit, out);
        push_builtin(&draw_lists.lit, out);
        push_builtin(&draw_lists.gbuffer, out);
        push_builtin(&draw_lists.stylized, out);
        push_builtin(&draw_lists.forward_pbr, out);
        push_builtin(&draw_lists.transmissive, out);
        push_authored(&draw_lists.authored_opaque, None, out);
    } else if *pass_tag == MaterialPassTag::TRANSPARENT {
        push_builtin(&draw_lists.transparent, out);
        push_authored(&draw_lists.authored_transparent, None, out);
    } else {
        push_authored(&draw_lists.authored_custom, Some(pass_tag), out);
    }
}

/// The vertex and index buffers of `mesh` and how many indices it has, or
/// `None` while the mesh is not loaded or after it is gone. A mesh that no
/// renderer has uploaded gets buffers for this draw alone.
pub(super) fn resolve_mesh_buffers(
    world: &World,
    res: &RenderResources<'_>,
    mesh: MeshRef,
) -> Option<(Buffer, Buffer, u32)> {
    let store = world.get_resource::<MeshGpuStore>();
    match mesh_ref_parts(mesh) {
        MeshRefParts::Nil => None,
        MeshRefParts::Asset(id) => {
            if let Some(gpu_mesh) = store.as_ref().and_then(|store| store.get(id)) {
                return uploaded_mesh_buffers(res, gpu_mesh);
            }
            let server = world.get_resource::<AssetServer>()?;
            let mesh = server.get_handle::<Mesh>(id)?.get()?;
            transient_mesh_buffers(res, &mesh)
        }
        MeshRefParts::Runtime(bits) => {
            let handle = RuntimeMeshHandle::from_bits(bits)?;
            let registry = world.get_resource::<RuntimeMeshRegistry>()?;
            let entry = registry.get(handle)?;
            if let Some(gpu_mesh) = store
                .as_ref()
                .and_then(|store| store.get_runtime(handle, entry.revision()))
            {
                return uploaded_mesh_buffers(res, gpu_mesh);
            }
            transient_mesh_buffers(res, entry.mesh())
        }
    }
}

fn uploaded_mesh_buffers(res: &RenderResources<'_>, gpu_mesh: &GpuMesh) -> Option<(Buffer, Buffer, u32)> {
    let vb = res.buffers.get(gpu_mesh.vertex_buffer).ok()?.clone();
    let ib = res.buffers.get(gpu_mesh.index_buffer).ok()?.clone();
    Some((vb, ib, gpu_mesh.index_count))
}

fn transient_mesh_buffers(res: &RenderResources<'_>, mesh: &Mesh) -> Option<(Buffer, Buffer, u32)> {
    let vertex_data = acacia_mesh::engine::interleaved_vertex_data(mesh);
    let index_data = bytemuck::cast_slice::<u32, u8>(acacia_mesh::engine::indices(mesh));
    let vb = res
        .gpu
        .create_buffer_init(&BufferInitDescriptor {
            label: Some("render_graph_draw_mesh_vb"),
            contents: &vertex_data,
            usage: BufferUsages::VERTEX,
        })
        .ok()?;
    let ib = res
        .gpu
        .create_buffer_init(&BufferInitDescriptor {
            label: Some("render_graph_draw_mesh_ib"),
            contents: index_data,
            usage: BufferUsages::INDEX,
        })
        .ok()?;
    Some((vb, ib, mesh.index_count() as u32))
}

/// The number of `InstanceData` records a single-mesh draw of `count`
/// instances binds, or [`RenderGraphError::InvalidInstanceCount`] when that
/// many records would not fit the device's largest storage binding. Scripts
/// choose the count, so it is checked before anything is allocated for it.
pub(super) fn draw_mesh_instance_records(limits: &GraphicsLimits, count: u32) -> Result<usize, RenderGraphError> {
    let bindable = limits.max_storage_buffer_binding_size / size_of::<InstanceData>() as u64;
    if u64::from(count) > bindable {
        return Err(RenderGraphError::InvalidInstanceCount { count });
    }
    Ok(count.max(1) as usize)
}

/// The model bind group of `count` copies of one instance at `transform`, or
/// `None` when its records or GPU objects cannot be made.
pub(super) fn create_draw_mesh_instance_group(
    gpu: &GpuDevice,
    model_layout: &acacia_gpu::api::BindGroupLayout,
    transform: Mat4,
    count: usize,
) -> Option<BindGroup> {
    let mut record = InstanceData::zeroed();
    record.model_matrix = transform.to_cols_array_2d();
    record.previous_model_matrix = transform.to_cols_array_2d();
    record.layer_mask = u32::MAX;
    let mut records = Vec::new();
    if records.try_reserve_exact(count).is_err() {
        tracing::warn!(
            count,
            "draw_mesh: the instance records need more memory than could be allocated"
        );
        return None;
    }
    records.resize(count, record);
    let buffer = gpu
        .create_buffer_init(&BufferInitDescriptor {
            label: Some("render_graph_draw_mesh_instance"),
            contents: bytemuck::cast_slice(&records),
            usage: BufferUsages::STORAGE,
        })
        .ok()?;
    gpu.create_bind_group(&BindGroupDescriptor {
        lifetime: acacia_rhi::BindGroupLifetime::Transient,
        label: Some("render_graph_draw_mesh_instance_bg"),
        layout: model_layout,
        entries: &[
            BindGroupEntry {
                binding: 0,
                resource: BindingResource::Buffer(BufferBinding {
                    buffer: &buffer,
                    offset: 0,
                    size: None,
                }),
            },
            BindGroupEntry {
                binding: 1,
                resource: BindingResource::Buffer(BufferBinding {
                    buffer: &buffer,
                    offset: 0,
                    size: None,
                }),
            },
        ],
    })
    .ok()
}

/// Group-2 binding for a renderer list drawn with a replacing built-in
/// material. When any candidate carries a per-object override slot, copies
/// only the drawn records with their override slots cleared so the replacing
/// material is not shadowed by entries packed for another material.
pub(super) enum OverrideInstanceBinding<'a> {
    Live(&'a BindGroup),
    Stripped {
        bind_group: BindGroup,
        ranges: Vec<std::ops::Range<u32>>,
    },
}

pub(super) fn resolve_override_instance_binding<'a>(
    world: &World,
    res: &RenderResources<'_>,
    candidates: &[GeometryCandidate],
    model_layout: &acacia_gpu::api::BindGroupLayout,
    table_bg: &'a BindGroup,
) -> Option<OverrideInstanceBinding<'a>> {
    if world
        .get_resource::<ObjectUniformTable>()
        .is_none_or(|table| table.is_empty())
    {
        return Some(OverrideInstanceBinding::Live(table_bg));
    }
    let Some(table) = world.get_resource::<InstanceTable>() else {
        return Some(OverrideInstanceBinding::Live(table_bg));
    };
    let source = table.records();
    let any_overridden = candidates.iter().any(|geom| {
        let start = geom.instance_range.start as usize;
        let end = geom.instance_range.end as usize;
        source
            .get(start..end)
            .is_some_and(|slice| slice.iter().any(|rec| instance_override_slot(rec.flags) != 0))
    });
    if !any_overridden {
        return Some(OverrideInstanceBinding::Live(table_bg));
    }

    let mut total: usize = 0;
    for geom in candidates {
        let len = geom.instance_range.end.saturating_sub(geom.instance_range.start) as usize;
        total = total.checked_add(len)?;
    }
    if total == 0 {
        return Some(OverrideInstanceBinding::Live(table_bg));
    }
    let max_records = (res.gpu.limits().max_storage_buffer_binding_size / size_of::<InstanceData>() as u64) as usize;
    if total > max_records {
        tracing::warn!(
            total,
            max_records,
            "override_material: drawn instances exceed max_storage_buffer_binding_size"
        );
        return None;
    }

    let mut records = Vec::new();
    if records.try_reserve_exact(total).is_err() {
        tracing::warn!(
            total,
            "override_material: stripped instance records could not be allocated"
        );
        return None;
    }
    let mut ranges = Vec::with_capacity(candidates.len());
    for geom in candidates {
        let start = geom.instance_range.start as usize;
        let end = geom.instance_range.end as usize;
        let Some(slice) = source.get(start..end) else {
            ranges.push(0..0);
            continue;
        };
        let first = records.len() as u32;
        for &record in slice {
            let mut stripped = record;
            stripped.flags = instance_low_flags(record.flags);
            records.push(stripped);
        }
        ranges.push(first..records.len() as u32);
    }
    if records.is_empty() {
        return Some(OverrideInstanceBinding::Live(table_bg));
    }

    let buffer = res
        .gpu
        .create_buffer_init(&BufferInitDescriptor {
            label: Some("render_graph_override_instances"),
            contents: bytemuck::cast_slice(&records),
            usage: BufferUsages::STORAGE,
        })
        .ok()?;
    let bind_group = res
        .gpu
        .create_bind_group(&BindGroupDescriptor {
            lifetime: acacia_rhi::BindGroupLifetime::Transient,
            label: Some("render_graph_override_instances_bg"),
            layout: model_layout,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: buffer.as_entire_binding(),
                },
            ],
        })
        .ok()?;
    Some(OverrideInstanceBinding::Stripped { bind_group, ranges })
}

/// The bind group a built-in pipeline draws `material` with.
pub(super) fn resolve_builtin_bind_group(
    world: &World,
    res: &RenderResources<'_>,
    material_id: MaterialId,
    material: &dyn crate::material::Material,
) -> Option<BindGroup> {
    if let Some(store) = world.get_resource::<MaterialBindGroupStore>()
        && let Some(bg_id) = store.get_cached(material_id)
        && let Ok(bg) = res.bind_groups.get_group(bg_id)
    {
        return Some(bg.clone());
    }
    let defaults = world.get_resource::<DefaultMaterialBindGroups>()?;
    let white_view = res.textures.view(defaults.white_texture).ok()?;
    let sampler = res.samplers.get(defaults.material_sampler).ok()?;
    let layout = res
        .bind_groups
        .get_layout(defaults.layout_for_pipeline(material.pass_info().pipeline))
        .ok()?;

    if let Some(unlit) = material.as_any().downcast_ref::<UnlitMaterial>() {
        let mut uniforms = unlit.to_uniforms();
        uniforms.has_texture = 0;
        let buffer = create_uniform_buffer(res.gpu, "rg_unlit_mat", bytemuck::bytes_of(&uniforms)).ok()?;
        return create_single_texture_bg(res.gpu, layout, &buffer, white_view, sampler).ok();
    }
    if let Some(lit) = material.as_any().downcast_ref::<LitMaterial>() {
        let mut uniforms = lit.to_uniforms();
        uniforms.has_texture = 0;
        let buffer = create_uniform_buffer(res.gpu, "rg_lit_mat", bytemuck::bytes_of(&uniforms)).ok()?;
        return create_single_texture_bg(res.gpu, layout, &buffer, white_view, sampler).ok();
    }
    if let Some(stylized) = material.as_any().downcast_ref::<StylizedMaterial>() {
        let uniforms = stylized.to_uniforms_with_texture_flags(0);
        let buffer = create_uniform_buffer(res.gpu, "rg_stylized_mat", bytemuck::bytes_of(&uniforms)).ok()?;
        let mut entries = Vec::with_capacity(17);
        entries.push(BindGroupEntry {
            binding: 0,
            resource: BindingResource::Buffer(BufferBinding {
                buffer: &buffer,
                offset: 0,
                size: None,
            }),
        });
        for slot in 0..8u32 {
            let base = slot * 2 + 1;
            entries.push(BindGroupEntry {
                binding: base,
                resource: BindingResource::TextureView(white_view),
            });
            entries.push(BindGroupEntry {
                binding: base + 1,
                resource: BindingResource::Sampler(sampler),
            });
        }
        return res
            .gpu
            .create_bind_group(&BindGroupDescriptor {
                lifetime: acacia_rhi::BindGroupLifetime::Transient,
                label: Some("rg_stylized_mat_bg"),
                layout,
                entries: &entries,
            })
            .ok();
    }
    None
}

pub(super) fn create_uniform_buffer(gpu: &GpuDevice, label: &str, bytes: &[u8]) -> Result<Buffer, GpuError> {
    gpu.create_buffer_init(&BufferInitDescriptor {
        label: Some(label),
        contents: bytes,
        usage: BufferUsages::UNIFORM,
    })
}

pub(super) fn create_single_texture_bg(
    gpu: &GpuDevice,
    layout: &acacia_gpu::api::BindGroupLayout,
    buffer: &Buffer,
    texture_view: &TextureView,
    sampler: &acacia_gpu::api::Sampler,
) -> Result<BindGroup, GpuError> {
    gpu.create_bind_group(&BindGroupDescriptor {
        lifetime: acacia_rhi::BindGroupLifetime::Transient,
        label: Some("render_graph_builtin_mat_bg"),
        layout,
        entries: &[
            BindGroupEntry {
                binding: 0,
                resource: BindingResource::Buffer(BufferBinding {
                    buffer,
                    offset: 0,
                    size: None,
                }),
            },
            BindGroupEntry {
                binding: 1,
                resource: BindingResource::TextureView(texture_view),
            },
            BindGroupEntry {
                binding: 2,
                resource: BindingResource::Sampler(sampler),
            },
        ],
    })
}

/// The group of `asset` with the pass globals, the blit source and the tint
/// over its values: those of `object` for a renderer that draws its own
/// overrides, the material's otherwise. Globals and the tint are linear.
#[expect(
    clippy::too_many_arguments,
    reason = "authored material bind group override resolves shader properties, globals, and optional blit source"
)]
pub(super) fn resolve_authored_bind_group(
    world: &World,
    res: &RenderResources<'_>,
    material_id: MaterialId,
    asset: &AuthoredMaterialAsset,
    material_layout_id: GpuBindGroupLayoutId,
    globals: &PassGlobals,
    object: Option<AuthoredObjectValues<'_>>,
    blit_source: Option<&TextureView>,
    blit_tint: Option<Vector4>,
) -> Option<BindGroup> {
    if globals.is_empty() && blit_source.is_none() && blit_tint.is_none() {
        let authored_gpu = world.get_resource::<AuthoredMaterialGpuStore>()?;
        let gpu_mat = authored_gpu.get(material_id)?;
        return res.bind_groups.get_group(gpu_mat.bind_group).ok().cloned();
    }

    let layout = res.bind_groups.get_layout(material_layout_id).ok()?;
    let defaults = world.get_resource::<DefaultMaterialBindGroups>()?;
    let fallback_view = res.textures.view(defaults.white_texture).ok()?;
    let fallback_sampler = res.samplers.get(defaults.material_sampler).ok()?;

    let words = object.map_or(
        acacia_render::engine::material_instance_uniform_words(&asset.instance),
        |object| object.words,
    );
    let mut uniform_words = asset.shader.linear_uniform_words(words);
    patch_authored_uniforms(&asset.shader.properties, &mut uniform_words, globals, blit_tint);

    let uniform_buffer = if asset.shader.uniform_size > 0 {
        let bytes = bytemuck::cast_slice(uniform_words.as_slice());
        Some(create_uniform_buffer(res.gpu, "rg_authored_override_uniform", bytes).ok()?)
    } else {
        None
    };

    let instance_textures = acacia_render::engine::material_instance_textures(&asset.instance);
    let explicit_source_binding = blit_source.and_then(|_| {
        instance_textures
            .iter()
            .find(|tex| {
                matches!(
                    tex.name.as_str(),
                    "source" | "source_texture" | "main_tex" | "_MainTex" | "input"
                )
            })
            .or_else(|| instance_textures.first())
            .map(|tex| tex.binding)
    });

    let mut entries: Vec<BindGroupEntry<'_>> = Vec::new();
    if let Some(buffer) = uniform_buffer.as_ref() {
        entries.push(BindGroupEntry {
            binding: 0,
            resource: BindingResource::Buffer(BufferBinding {
                buffer,
                offset: 0,
                size: None,
            }),
        });
    }

    let material_textures = world.get_resource::<MaterialBindGroupStore>();
    for (index, (tex_desc, handle)) in instance_textures.iter().zip(&asset.textures).enumerate() {
        let override_view = globals
            .textures
            .iter()
            .find(|(name, _)| name == &tex_desc.name)
            .and_then(|&(_, vid)| res.allocations.texture_handle(vid))
            .and_then(|gpu_tex| res.textures.view(gpu_tex).ok());
        let view = if let Some(view) = override_view {
            view
        } else if explicit_source_binding == Some(tex_desc.binding)
            && let Some(src) = blit_source
        {
            src
        } else if let Some(texture) = object.and_then(|object| object.textures.get(index))
            && let Ok(view) = res.textures.view(texture.texture)
        {
            view
        } else if let (Some(store), Some(handle)) = (material_textures.as_deref(), handle.as_ref())
            && let Some(gpu_tex) = store.cached_base_texture(handle)
            && let Ok(view) = res.textures.view(gpu_tex)
        {
            view
        } else {
            fallback_view
        };
        entries.push(BindGroupEntry {
            binding: tex_desc.binding,
            resource: BindingResource::TextureView(view),
        });
    }

    for sampler in &asset.shader.samplers {
        entries.push(BindGroupEntry {
            binding: sampler.binding,
            resource: BindingResource::Sampler(fallback_sampler),
        });
    }
    entries.sort_by_key(|entry| entry.binding);

    res.gpu
        .create_bind_group(&BindGroupDescriptor {
            lifetime: acacia_rhi::BindGroupLifetime::Transient,
            label: Some("rg_authored_override_bg"),
            layout,
            entries: &entries,
        })
        .ok()
}

pub(super) fn patch_authored_uniforms(
    properties: &[acacia_render::material::MaterialProperty],
    uniform_words: &mut [u32],
    globals: &PassGlobals,
    blit_tint: Option<Vector4>,
) {
    for prop in properties {
        let offset = (prop.offset / 4) as usize;
        match prop.kind {
            MaterialPropertyKind::Float => {
                if let Some(&(_, value)) = globals.floats.iter().find(|(k, _)| k == prop.name())
                    && let Some(slot) = uniform_words.get_mut(offset)
                {
                    *slot = value.to_bits();
                }
            }
            MaterialPropertyKind::Vec4 | MaterialPropertyKind::Color => {
                if let Some(&(_, vec)) = globals.vectors.iter().find(|(k, _)| k == prop.name())
                    && let Some(slice) = uniform_words.get_mut(offset..offset + 4)
                {
                    let arr = vec.to_array();
                    for (dst, src) in slice.iter_mut().zip(arr) {
                        *dst = src.to_bits();
                    }
                } else if let Some(tint) = blit_tint
                    && matches!(prop.name(), "tint" | "color" | "base_color")
                    && let Some(slice) = uniform_words.get_mut(offset..offset + 4)
                {
                    let arr = tint.to_array();
                    for (dst, src) in slice.iter_mut().zip(arr) {
                        *dst = src.to_bits();
                    }
                }
            }
            MaterialPropertyKind::Vec3 => {
                if let Some(&(_, vec)) = globals.vectors.iter().find(|(k, _)| k == prop.name())
                    && let Some(slice) = uniform_words.get_mut(offset..offset + 3)
                {
                    let arr = vec.to_array();
                    for (dst, src) in slice.iter_mut().zip(&arr[..3]) {
                        *dst = src.to_bits();
                    }
                }
            }
            MaterialPropertyKind::Vec2 => {
                if let Some(&(_, vec)) = globals.vectors.iter().find(|(k, _)| k == prop.name())
                    && let Some(slice) = uniform_words.get_mut(offset..offset + 2)
                {
                    let arr = vec.to_array();
                    for (dst, src) in slice.iter_mut().zip(&arr[..2]) {
                        *dst = src.to_bits();
                    }
                }
            }
            MaterialPropertyKind::Int
            | MaterialPropertyKind::UInt
            | MaterialPropertyKind::Bool
            | MaterialPropertyKind::Texture => {}
        }
    }
}
