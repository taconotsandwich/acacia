use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::{AssetId, ComponentTypeId, Resource};
use acacia_ecs::world::World;
use acacia_gpu::{GpuDevice, GpuTextureId, TextureStore};
use acacia_image::Texture;
use acacia_loader::AssetServer;

use crate::emitter::runtime::{ParticleSystemComponent, ParticleSystemExt};

use super::registry::VfxViewRegistry;
use super::resources::VfxRenderResources;
use super::view::resolve_effect_texture;

// ---------------------------------------------------------------------------
// Authored particle textures
// ---------------------------------------------------------------------------

/// Side-table cache mapping an effect's authored `texture` asset id to the
/// [`GpuTextureId`] its image was uploaded into.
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
    pub(super) entries: HashMap<AssetId, GpuTextureId>,
}

impl Resource for VfxParticleTextures {}

impl VfxParticleTextures {
    /// An empty cache.
    pub fn new() -> Self {
        Self::default()
    }

    /// The texture uploaded for `texture_id`, or `None` while its image is
    /// still loading (or if it never went through this bridge).
    pub fn get(&self, texture_id: AssetId) -> Option<GpuTextureId> {
        self.entries.get(&texture_id).copied()
    }
}

/// Collect every authored particle-texture asset id referenced by an emitter in
/// the world (its own effect and its released sub-emitters' child effects),
/// deduplicated, into `out`.
///
/// Every particle system type is walked, CPU and GPU: the GPU indirect path
/// binds the same cached texture bind groups the CPU billboard path does, so
/// both need their images uploaded. Each dimension is gated on its own
/// feature, like the instance-upload walk, so a build with neither dimension
/// compiled in has nothing to collect.
pub(super) fn collect_authored_texture_ids(world: &World, out: &mut Vec<AssetId>) {
    out.clear();
    if let Some(registry) = world.get_resource::<VfxViewRegistry>() {
        for view in &registry.entries {
            (view.textures)(world, out);
        }
    }
}

/// [`collect_authored_texture_ids`] for the `C` systems.
pub(super) fn collect_system_texture_ids<C: ParticleSystemComponent>(world: &World, out: &mut Vec<AssetId>) {
    let emitter_tid = ComponentTypeId::of::<C>();
    for table in world.archetypes().tables() {
        if !table.has_component(emitter_tid) {
            continue;
        }
        for (_, entity) in table.rows() {
            if let Some(emitter) = world.get_component::<C>(entity) {
                push_texture_id(out, resolve_effect_texture(world, emitter.effect_ref()));
                // Released sub-emitter particles draw with their child
                // effect's texture, so those images are needed too.
                for sub in emitter.sub_emitter_states() {
                    push_texture_id(out, resolve_effect_texture(world, sub.effect()));
                }
            }
        }
    }
}

/// The uploaded texture ids in `cache` that no emitter in `referenced` names.
/// Pure, so the eviction rule is unit-testable without a device.
pub(super) fn unreferenced_textures(cache: &VfxParticleTextures, referenced: &[AssetId]) -> Vec<AssetId> {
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
    let handle = server
        .get_handle::<Texture>(texture_id)
        .or_else(|| server.has_catalog_entry(texture_id).then(|| server.load(texture_id)))?;
    handle.get()
}

fn upload_particle_image(gpu: &GpuDevice, textures: &mut TextureStore, image: &Texture) -> Option<GpuTextureId> {
    acacia_render::texture_upload::upload_image_texture(
        gpu,
        textures,
        image,
        acacia_core::TextureColorSpace::Srgb,
        "acacia.particles.texture",
    )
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
    let mut cache = world.remove_resource::<VfxParticleTextures>().unwrap_or_default();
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
