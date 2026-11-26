/// Create a 1x1 white texture + a bind group for it (the default particle
/// texture). Returns `(view, bind_group)`. The view is kept alive by being
/// owned in [`VfxRenderResources`]; the bind group references it.
///
/// `Rgba8UnormSrgb` so the sampled value decodes to linear `1.0` white — the
/// shader multiplies it by the (linear) instance color, so colored billboards
/// come out at their authored color.
fn create_default_white_texture(
    gpu: &GpuDevice,
    texture_bgl: &acacia_gpu::api::BindGroupLayout,
    sampler: &acacia_gpu::api::Sampler,
) -> Result<(acacia_gpu::api::TextureView, acacia_gpu::api::BindGroup), GpuError> {
    let texture = gpu.create_texture(&acacia_gpu::api::TextureDescriptor {
        label: Some("acacia.particles.default_white"),
        size: acacia_gpu::api::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: acacia_gpu::api::TextureDimension::D2,
        format: acacia_gpu::api::TextureFormat::Rgba8UnormSrgb,
        usage: acacia_gpu::api::TextureUsages::TEXTURE_BINDING
            | acacia_gpu::api::TextureUsages::COPY_DST,
        view_formats: &[],
    })?;
    gpu.write_texture(
        acacia_gpu::api::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: acacia_gpu::api::Origin3d::default(),
            aspect: acacia_gpu::api::TextureAspect::All,
        },
        &[255u8, 255, 255, 255],
        acacia_gpu::api::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4),
            rows_per_image: Some(1),
        },
        acacia_gpu::api::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    )?;
    let view = texture.create_view(&acacia_gpu::api::TextureViewDescriptor::default());
    let bind_group = gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
        label: Some("acacia.particles.default_white_bg"),
        layout: texture_bgl,
        entries: &[
            acacia_gpu::api::BindGroupEntry {
                binding: 0,
                resource: acacia_gpu::api::BindingResource::TextureView(&view),
            },
            acacia_gpu::api::BindGroupEntry {
                binding: 1,
                resource: acacia_gpu::api::BindingResource::Sampler(sampler),
            },
        ],
    })?;
    Ok((view, bind_group))
}

// ---------------------------------------------------------------------------
// View buffer (per-frame uniform + bind group)
// ---------------------------------------------------------------------------

/// GPU uniform buffers + bind groups for the particle passes'
/// view-projection and basis, streamed through idle copies for each output
/// and recreated when their layout changes.
pub struct VfxViewBuffer {
    layout: acacia_gpu::api::BindGroupLayout,
    entries: HashMap<ParticleDimension, VfxViewEntry>,
}

struct VfxViewEntry {
    buffer: acacia_gpu::StreamedBuffer,
    bind_group: Option<acacia_gpu::api::BindGroup>,
}

impl Resource for VfxViewBuffer {}

impl VfxViewBuffer {
    fn new(layout: &acacia_gpu::api::BindGroupLayout) -> Self {
        Self { layout: layout.clone(), entries: HashMap::new() }
    }

    fn bind_group(&self, dimension: ParticleDimension) -> Option<&acacia_gpu::api::BindGroup> {
        self.entries.get(&dimension)?.bind_group.as_ref()
    }
}

fn upload_view(
    gpu: &GpuDevice,
    buffer: &acacia_gpu::StreamedBuffer,
    layout: &acacia_gpu::api::BindGroupLayout,
    uniform: &VfxViewUniform,
) -> Result<acacia_gpu::api::BindGroup, GpuError> {
    buffer.upload_bound(gpu, bytemuck::bytes_of(uniform), |buffer| {
        gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            label: Some("acacia.particles.view_bg"),
            layout,
            entries: &[acacia_gpu::api::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        })
    })
}

// ---------------------------------------------------------------------------
// Camera3D selection + view uniform math
// ---------------------------------------------------------------------------

/// Whether an emitter on `entity` shows through a camera whose culling mask is
/// `mask`. An entity without a [`RenderLayers`](acacia_ecs::RenderLayers)
/// component sits on the default layer, exactly like a mesh renderer.
pub(crate) fn emitter_on_camera_layers(world: &World, entity: Entity, mask: u32) -> bool {
    world
        .get_component::<acacia_ecs::RenderLayers>(entity)
        .map(|layers| *layers)
        .unwrap_or_default()
        .intersects(mask)
}

/// The squared camera distance an emitter sorts by against other emitters, or
/// `None` when its effect sorts nothing.
fn emitter_sort_depth(sorting: SortMode, emitter_pos: Vec3, camera_pos: Vec3) -> Option<f32> {
    match sorting {
        SortMode::None => None,
        SortMode::ByDistance | SortMode::OldestFirst | SortMode::YoungestFirst => {
            Some(emitter_pos.distance_squared(camera_pos))
        }
    }
}

// ---------------------------------------------------------------------------
// Effect resolution helpers
// ---------------------------------------------------------------------------

/// Resolve an effect reference through the asset server, `None` when the
/// reference is nil, unknown, or still loading. Simulation uses this (an
/// emitter without a loaded effect spawns nothing on either backend); drawing
/// falls back to [`default_effect`].
pub(crate) fn try_resolve_effect_ref(
    world: &World,
    effect_ref: AssetRef<ParticleEffect>,
) -> Option<Arc<ParticleEffect>> {
    if effect_ref.is_nil() {
        return None;
    }
    let id = effect_ref.id();
    let server = world.get_resource::<AssetServer>()?;
    let handle = server
        .get_handle::<ParticleEffect>(id)
        .or_else(|| server.has_catalog_entry(id).then(|| server.load(id)))?;
    handle.get()
}

/// The shared default effect drawn for an unresolved reference, built once so
/// a missing effect costs no allocation per emitter per frame.
fn default_effect() -> Arc<ParticleEffect> {
    static DEFAULT: std::sync::OnceLock<Arc<ParticleEffect>> = std::sync::OnceLock::new();
    Arc::clone(DEFAULT.get_or_init(|| Arc::new(ParticleEffect::default())))
}

/// The particle texture an effect authored, `None` when it authored none (a
/// nil reference).
///
/// The pure counterpart of [`sheet_grid`] — both read a render input straight
/// off a resolved effect, so both are testable without an asset server.
fn effect_texture(effect: &ParticleEffect) -> Option<AssetId> {
    let texture = effect.render.texture;
    (!texture.is_nil()).then(|| texture.id())
}

/// The particle texture an effect *reference* authored, resolved through the
/// same canonical asset handle as [`try_resolve_effect_ref`] but without cloning the
/// whole effect. `None` when the reference is nil, the effect has not resolved
/// yet, or it authored no texture — all of which mean "draw the default white".
/// Used by the texture upload prep and by the GPU indirect draw, which has no
/// per-emitter CPU prep to piggyback on.
pub(crate) fn resolve_effect_texture(
    world: &World,
    effect_ref: AssetRef<ParticleEffect>,
) -> Option<AssetId> {
    if effect_ref.is_nil() {
        return None;
    }
    let server = world.get_resource::<AssetServer>()?;
    let id = effect_ref.id();
    let handle = server
        .get_handle::<ParticleEffect>(id)
        .or_else(|| server.has_catalog_entry(id).then(|| server.load(id)))?;
    let effect = handle.get()?;
    effect_texture(&effect)
}

/// Pull the `(columns, rows)` sprite-sheet grid out of an effect's
/// `TextureSheetAnimation` modifier, if any.
fn sheet_grid(effect: &ParticleEffect) -> Option<(u32, u32)> {
    effect.modifiers.iter().find_map(|m| match m {
        ModifierDesc::TextureSheetAnimation(sheet) => {
            let grid = sheet.grid.max(glam::UVec2::ONE);
            Some((grid.x, grid.y))
        }
        _ => None,
    })
}

/// The mesh an effect authored for [`RenderMode::Mesh`], `None` when it
/// authored none. A nil id counts as none, exactly like [`effect_texture`].
///
/// Always `None` without the 3D feature: `Mesh` only exists when
/// `acacia-mesh` is in the build.
fn effect_mesh(effect: &ParticleEffect) -> Option<AssetId> {
    #[cfg(feature = "particles3d")]
    {
        let mesh = effect.render.mesh;
        (!mesh.is_nil()).then(|| mesh.id())
    }
    #[cfg(not(feature = "particles3d"))]
    {
        let _ = effect;
        None
    }
}

/// The draw an emitter issues for its effect's `mode`, given the `mesh` that
/// effect authored (see [`effect_mesh`]).
///
/// The one place the authored render mode is turned into a draw shape, so the
/// prep, the upload, and the draw loop cannot disagree about what an emitter
/// renders as. Pure, so the mapping is unit-testable without a device.
fn emitter_draw_for_mode(mode: RenderMode, mesh: Option<AssetId>) -> EmitterDraw {
    match mode {
        RenderMode::Billboard | RenderMode::StretchedBillboard => EmitterDraw::Billboard,
        RenderMode::Trail => EmitterDraw::Trail,
        // Nothing to instance: keep the emitter visible as billboards rather
        // than dropping it, and let the caller warn about the authoring hole.
        RenderMode::Mesh => mesh.map_or(EmitterDraw::Billboard, EmitterDraw::Mesh),
    }
}

/// [`emitter_draw_for_mode`] for a resolved effect, warning **once** per effect
/// when it renders as `Mesh` but authored no mesh to instance.
///
/// The warn-once set is owned by the prep scratch and never cleared, so the
/// authoring hole is reported the first time the effect is drawn instead of
/// every frame it is on screen.
fn draw_for_effect(
    effect: &ParticleEffect,
    effect_id: AssetId,
    warned: &mut HashSet<AssetId>,
) -> EmitterDraw {
    let draw = emitter_draw_for_mode(effect.render.mode, effect_mesh(effect));
    if effect.render.mode == RenderMode::Mesh
        && draw == EmitterDraw::Billboard
        && warned.insert(effect_id)
    {
        tracing::warn!(
            effect = %effect_id,
            "particle effect renders as Mesh but authors no mesh to instance; drawing billboards instead"
        );
    }
    draw
}

/// Resolve `mesh` through the [`AssetServer`] and build its instanced geometry.
///
/// Returns `false` (leaving the buffers empty) when the mesh id is unknown or
/// still loading, so the emitter simply draws nothing this frame and the upload
/// is retried next — the same "wait for the asset" behaviour the particle
/// texture path has. Mirrors [`resolve_effect_texture`]'s resolution chain:
/// prefer an existing handle, else start a load that lands on a later frame.
#[cfg(feature = "particles3d")]
pub(crate) fn resolve_mesh_geometry(
    world: &World,
    mesh: AssetId,
    vertices: &mut Vec<VfxGeometryVertex>,
    indices: &mut Vec<u32>,
) -> bool {
    vertices.clear();
    indices.clear();
    let Some(server) = world.get_resource::<AssetServer>() else {
        return false;
    };
    let Some(handle) = server.get_handle::<Mesh>(mesh).or_else(|| {
        server
            .has_catalog_entry(mesh)
            .then(|| server.load::<Mesh>(mesh))
    }) else {
        return false;
    };
    let Some(asset) = handle.get() else {
        return false;
    };
    crate::geometry::build_mesh_geometry(&asset, vertices, indices);
    !indices.is_empty()
}

#[inline]
fn dist2(p: [f32; 3], c: Vec3) -> f32 {
    let dx = p[0] - c.x;
    let dy = p[1] - c.y;
    let dz = p[2] - c.z;
    dx * dx + dy * dy + dz * dz
}

/// Fill `order` with the order an emitter's particles draw in for `sort`, as
/// indices into `instances` (one per particle, in storage order, positions in
/// world space). Returns `false`, leaving `order` empty, for storage order.
///
/// * `ByDistance`: farthest from the camera first.
/// * `OldestFirst`: largest age first, so newer particles draw on top.
/// * `YoungestFirst`: smallest age first, so older particles draw on top.
///
/// The sort is stable, so ties keep storage order, and compares with
/// [`f32::total_cmp`], so a NaN cannot scramble it.
fn particle_draw_order(
    sort: SortMode,
    instances: &[ParticleInstance3D],
    ages: &[f32],
    camera_pos: Vec3,
    order: &mut Vec<u32>,
) -> bool {
    order.clear();
    if sort == SortMode::None {
        return false;
    }
    order.extend(0..instances.len() as u32);
    let age = |i: u32| ages.get(i as usize).copied().unwrap_or(0.0);
    let distance = |i: u32| dist2(instances[i as usize].position, camera_pos);
    match sort {
        SortMode::ByDistance => order.sort_by(|&a, &b| distance(b).total_cmp(&distance(a))),
        SortMode::OldestFirst => order.sort_by(|&a, &b| age(b).total_cmp(&age(a))),
        SortMode::YoungestFirst => order.sort_by(|&a, &b| age(a).total_cmp(&age(b))),
        SortMode::None => {}
    }
    true
}

/// Rearrange `instances` into `order` (see [`particle_draw_order`]), using
/// `spare` as the destination so no allocation survives the frame.
fn apply_draw_order(
    instances: &mut Vec<ParticleInstance3D>,
    order: &[u32],
    spare: &mut Vec<ParticleInstance3D>,
) {
    spare.clear();
    spare.extend(order.iter().map(|&i| instances[i as usize]));
    std::mem::swap(instances, spare);
}

// ---------------------------------------------------------------------------
// Prepare systems (lazy init + per-frame uploads)
// ---------------------------------------------------------------------------

/// Selected color/depth/sample formats for the billboard pipeline. The color
/// format follows the configured [`VfxBillboardTarget`] (default: the swapchain
/// graph output) via [`billboard_color_format`], so the cached pipeline matches
/// whatever attachment the pass writes. Depth format follows the settings;
/// intermediate targets retain scene MSAA while the frame is single-sampled.
fn target_formats(
    world: &World,
) -> (
    acacia_gpu::api::TextureFormat,
    acacia_gpu::api::TextureFormat,
    u32,
) {
    let settings = world
        .get_resource::<RenderTargetSettings>()
        .map(|settings| *settings)
        .unwrap_or_default();
    let target = world
        .get_resource::<VfxBillboardTarget>()
        .map(|t| t.target.clone())
        .unwrap_or_else(|| VFX_COLOR_TARGET.into());
    (
        billboard_color_format(world, &target),
        settings.depth_format,
        if target == acacia_render::FRAME_TARGET_GRAPH_OUTPUT { 1 } else { settings.sample_count() },
    )
}
