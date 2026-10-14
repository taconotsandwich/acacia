// ---------------------------------------------------------------------------
// Authored particle textures
// ---------------------------------------------------------------------------

/// Side-table cache mapping an effect's authored `texture` asset id to the
/// [`TextureHandle`] its image was uploaded into.
///
/// The same bridge `acacia_render2d`'s `SpriteAtlasTextures` provides for sprite
/// atlases (and `acacia_tilemap` reuses for tilesets): a loaded
/// [`acacia_image::Texture`] is shared through an `Arc`, so the GPU handle it was
/// uploaded into has to live beside the asset in a resource rather than inside
/// it.
///
/// Deliberately kept OUT of [`VfxRenderResources`]: those are dropped and
/// rebuilt whenever the target formats change (swapchain resize, MSAA change),
/// and re-uploading every particle image on such a rebuild would strand the
/// previous textures in the [`TextureStore`] forever. The bind groups built over
/// these textures *do* live in `VfxRenderResources`, because they reference that
/// rebuild's bind-group layout and sampler.
#[derive(Debug, Default)]
pub struct VfxParticleTextures {
    entries: HashMap<AssetId, TextureHandle>,
}

impl Resource for VfxParticleTextures {}

impl VfxParticleTextures {
    /// An empty cache.
    pub fn new() -> Self {
        Self::default()
    }

    /// The texture uploaded for `texture_id`, or `None` while its image is
    /// still loading (or if it never went through this bridge).
    pub fn get(&self, texture_id: AssetId) -> Option<TextureHandle> {
        self.entries.get(&texture_id).copied()
    }

    /// True iff `texture_id` already has an uploaded texture.
    pub fn contains(&self, texture_id: AssetId) -> bool {
        self.entries.contains_key(&texture_id)
    }

    /// Number of authored particle textures currently on the GPU.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Collect every authored particle-texture asset id referenced by an emitter in
/// the world (its own effect and its released sub-emitters' child effects),
/// deduplicated, into `out`.
///
/// Both emitter components are walked regardless of backend: the GPU indirect
/// path binds the same cached texture bind groups the CPU billboard path does,
/// so both need their images uploaded. Each dimension is gated on its own
/// feature, like the instance-upload walk, so a build with neither emitter
/// dimension compiled in has nothing to collect.
#[cfg_attr(
    not(any(feature = "particles2d", feature = "particles3d")),
    allow(unused_variables)
)]
fn collect_authored_texture_ids(world: &World, out: &mut Vec<AssetId>) {
    out.clear();

    #[cfg(feature = "particles3d")]
    {
        let emitter_tid = ComponentTypeId::of::<ParticleSystem3D>();
        for table in world.archetypes().tables(IncludeInactive) {
            if !table.has_component(emitter_tid) {
                continue;
            }
            for (_, entity) in table.rows(IncludeInactive) {
                if let Some(emitter) = world.get_component::<ParticleSystem3D>(entity) {
                    push_texture_id(out, resolve_effect_texture(world, emitter.effect));
                    // Released sub-emitter particles draw with their child
                    // effect's texture, so those images are needed too.
                    for sub in emitter.sub_emitter_states() {
                        push_texture_id(out, resolve_effect_texture(world, sub.effect()));
                    }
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
                if let Some(emitter) = world.get_component::<ParticleSystem2D>(entity) {
                    push_texture_id(out, resolve_effect_texture(world, emitter.effect));
                    // Released sub-emitter particles draw with their child
                    // effect's texture, so those images are needed too.
                    for sub in emitter.sub_emitter_states() {
                        push_texture_id(out, resolve_effect_texture(world, sub.effect()));
                    }
                }
            }
        }
    }
}

/// The uploaded texture ids in `cache` that no emitter in `referenced` names.
/// Pure, so the eviction rule is unit-testable without a device.
fn unreferenced_textures(cache: &VfxParticleTextures, referenced: &[AssetId]) -> Vec<AssetId> {
    cache
        .entries
        .keys()
        .copied()
        .filter(|id| !referenced.contains(id))
        .collect()
}

/// Append `id` to `out` unless it is absent or already present. The id list is
/// one entry per distinct authored texture in the world, so a linear scan is
/// cheaper than a set.
fn push_texture_id(out: &mut Vec<AssetId>, id: Option<AssetId>) {
    let Some(id) = id else {
        return;
    };
    if !out.contains(&id) {
        out.push(id);
    }
}

/// Resolve the decoded [`Texture`] behind a particle-texture asset id through the
/// asset server's canonical handle — the same resolution the sprite-atlas bridge
/// and the material texture bindings use. An image that has not finished loading
/// yields `None` and is simply retried next frame.
fn resolve_texture_image(world: &World, texture_id: AssetId) -> Option<Arc<Texture>> {
    let server = world.get_resource::<AssetServer>()?;
    let handle = server.get_handle::<Texture>(texture_id).or_else(|| {
        server
            .has_catalog_entry(texture_id)
            .then(|| server.load(texture_id))
    })?;
    handle.get()
}

/// GPU format for an authored particle texture. Particle art is color content,
/// so every image format maps to its sRGB variant: the sample decodes to linear
/// and the shader multiplies it by the (linear) instance tint, exactly as the
/// default 1x1 white does today.
fn particle_texture_format(format: ImageFormat) -> acacia_gpu::api::TextureFormat {
    match format {
        ImageFormat::Rgba8 => acacia_gpu::api::TextureFormat::Rgba8UnormSrgb,
        ImageFormat::Bc7 => acacia_gpu::api::TextureFormat::Bc7RgbaUnormSrgb,
        ImageFormat::Astc4x4 => acacia_gpu::api::TextureFormat::Astc {
            block: acacia_gpu::api::AstcBlock::B4x4,
            channel: acacia_gpu::api::AstcChannel::UnormSrgb,
        },
        ImageFormat::Etc2 => acacia_gpu::api::TextureFormat::Etc2Rgba8UnormSrgb,
    }
}

/// Round a mip's dimensions up to the destination format's block boundary.
/// `write_texture` rejects copies that are not a whole number of blocks, and the
/// logical size of a small mip in a block-compressed chain can be smaller than
/// one block. Uncompressed formats have 1x1 blocks and pass through unchanged.
fn block_aligned_extent(format: ImageFormat, width: u32, height: u32) -> acacia_gpu::api::Extent3d {
    let (block_w, block_h) = format.block_dimensions();
    acacia_gpu::api::Extent3d {
        width: width.div_ceil(block_w) * block_w,
        height: height.div_ceil(block_h) * block_h,
        depth_or_array_layers: 1,
    }
}

/// Upload a decoded particle [`Texture`] (full mip chain) into the
/// [`TextureStore`]. Returns `None` when the image data is incomplete or the
/// adapter cannot sample its format, leaving the emitter on the default white.
fn upload_particle_image(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    image: &Texture,
) -> Option<TextureHandle> {
    if !image.is_data_complete() {
        return None;
    }
    let format = particle_texture_format(image.format);
    let usage =
        acacia_gpu::api::TextureUsages::TEXTURE_BINDING | acacia_gpu::api::TextureUsages::COPY_DST;
    if !gpu
        .texture_format_capabilities(format)
        .is_some_and(|capabilities| capabilities.allowed_usages.contains(usage))
    {
        return None;
    }

    let label = format!("acacia.particles.texture_{}x{}", image.width, image.height);
    let handle = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: &label,
            size: acacia_gpu::api::Extent3d {
                width: image.width,
                height: image.height,
                depth_or_array_layers: 1,
            },
            format,
            usage,
            mip_level_count: image.mip_count(),
            sample_count: 1,
            dimension: acacia_gpu::api::TextureDimension::D2,
        },
    );

    for level in 0..image.mip_count() {
        let Some(mip) = image.mip_level(level) else {
            let _ = textures.destroy(handle);
            return None;
        };
        if textures
            .write_mip(
                gpu,
                handle,
                level,
                mip.data,
                acacia_gpu::api::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(image.format.bytes_per_row(mip.width)),
                    rows_per_image: Some(image.format.rows_per_image(mip.height)),
                },
                block_aligned_extent(image.format, mip.width, mip.height),
            )
            .is_err()
        {
            let _ = textures.destroy(handle);
            return None;
        }
    }
    Some(handle)
}

/// `PreRender`: upload every authored particle texture whose image has loaded
/// but is not yet on the GPU, and build the `@group(1)` bind group the draw
/// loops select for the emitters that authored it.
///
/// Silent no-op without a `GpuDevice` / [`TextureStore`] / [`VfxRenderResources`],
/// like every sibling prep system, so headless builds are unaffected. Idempotent:
/// once an id has a bind group, later frames skip it entirely. A texture no
/// emitter references any more is released along with its bind group, so a
/// level that streams effects in and out does not keep every image it ever
/// drew.
pub fn prepare_vfx_particle_textures_system(world: &mut World) {
    if world.get_resource::<GpuDevice>().is_none()
        || world.get_resource::<TextureStore>().is_none()
        || world.get_resource::<VfxRenderResources>().is_none()
    {
        return;
    }

    // Collect + resolve under an immutable world borrow, then take the GPU-side
    // resources out to upload and build bind groups (same two-phase shape as the
    // instance prep and the sprite-atlas bridge).
    let mut referenced = Vec::new();
    collect_authored_texture_ids(world, &mut referenced);
    // Uploaded textures no emitter references any more (every emitter naming
    // the effect despawned, or the effect now authors another texture).
    let stale: Vec<AssetId> = world
        .get_resource::<VfxParticleTextures>()
        .map(|cache| unreferenced_textures(&cache, &referenced))
        .unwrap_or_default();
    let mut wanted = referenced;
    if let Some(resources) = world.get_resource::<VfxRenderResources>() {
        wanted.retain(|id| !resources.has_texture_bind_group(*id));
    }
    let mut pending: Vec<(AssetId, Arc<Texture>)> = Vec::new();
    for id in wanted {
        if let Some(image) = resolve_texture_image(world, id) {
            pending.push((id, image));
        }
    }
    if pending.is_empty() && stale.is_empty() {
        return;
    }

    let gpu = world
        .remove_resource::<GpuDevice>()
        .expect("GpuDevice confirmed present above");
    let mut textures = world
        .remove_resource::<TextureStore>()
        .expect("TextureStore confirmed present above");
    let mut cache = world
        .remove_resource::<VfxParticleTextures>()
        .unwrap_or_default();
    let mut resources = world
        .remove_resource::<VfxRenderResources>()
        .expect("VfxRenderResources confirmed present above");

    for id in stale {
        resources.remove_texture_bind_group(id);
        if let Some(handle) = cache.entries.remove(&id) {
            // Release (not destroy): the device frees the texture once no
            // submitted frame still samples it.
            if let Err(error) = textures.release(handle) {
                tracing::warn!(%error, "failed to release particle texture");
            }
        }
    }

    for (id, image) in pending {
        let handle = match cache.get(id) {
            // Already uploaded, but its bind group belongs to a previous
            // (rebuilt) VfxRenderResources — rebind the same texture.
            Some(handle) => handle,
            None => match upload_particle_image(&gpu, &mut textures, &image) {
                Some(handle) => {
                    cache.entries.insert(id, handle);
                    handle
                }
                None => continue,
            },
        };
        match textures.view(handle) {
            Ok(view) => resources.insert_texture_bind_group(&gpu, id, view),
            Err(error) => tracing::warn!(%error, "missing view for particle texture"),
        }
    }

    world.insert_resource(gpu);
    world.insert_resource(textures);
    world.insert_resource(cache);
    world.insert_resource(resources);
}
