//! [`resolve_sampled`] and [`resolve_rgba8_pixels`]: the GPU texture or CPU
//! RGBA8 pixels a consumer reads for one [`TextureRef`].

use std::sync::Arc;

use acacia_core::engine::{TextureRefParts, texture_ref_parts};
use acacia_core::{Asset, AssetId, AssetState, TextureColorSpace, TextureRef};
use acacia_ecs::World;
use acacia_gpu::{
    GpuDevice, GpuTextureId, RuntimeRenderTextureEntry, RuntimeRenderTextureRegistry, RuntimeTextureEntry,
    RuntimeTextureRegistry, TextureFormat, TextureStore,
};
use acacia_image::{ImageFormat, Texture};
use acacia_loader::{AssetServer, Handle as AssetHandle};
use acacia_rhi::Handle;

use crate::render_texture_asset::{RenderTexture, resolve_target};
use crate::texture_upload::upload_image_texture;

/// CPU-readable straight-alpha RGBA8 pixels of a resolved texture, rows top to
/// bottom.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedTexturePixels {
    pub rgba: Arc<[u8]>,
    pub width: u32,
    pub height: u32,
}

/// Why [`resolve_sampled`] or [`resolve_rgba8_pixels`] gave no texture. A
/// consumer falls back to its "nothing" and reports one diagnostic per ref.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TextureResolveError {
    #[error("the texture reference is nil")]
    Nil,
    #[error("resolving a texture needs the {0} resource")]
    MissingResource(&'static str),
    #[error("asset {0} is in no catalog and was never loaded")]
    UnknownAsset(AssetId),
    #[error("asset {id} is not a {expected} asset")]
    WrongAssetType { id: AssetId, expected: &'static str },
    #[error("asset {id} is {state:?}, not loaded")]
    AssetNotLoaded { id: AssetId, state: AssetState },
    #[error("texture asset {0} holds no complete image this device can sample")]
    UnsampleableImage(AssetId),
    #[error("render texture asset {0} describes no render texture")]
    InvalidRenderTextureAsset(AssetId),
    #[error("{0:?} names no live texture")]
    StaleHandle(TextureRef),
    #[error("the device could not create or fill the GPU texture of {0:?}")]
    GpuTextureCreation(TextureRef),
    #[error("{0:?} holds no CPU pixels")]
    NoCpuPixels(TextureRef),
    #[error("{0:?} is not RGBA8")]
    UnsupportedPixelFormat(TextureRef),
    #[error("{texture:?} is {width}x{height}, outside 1..={max_side}")]
    DimensionsOutOfRange {
        texture: TextureRef,
        width: u32,
        height: u32,
        max_side: u32,
    },
    #[error("{0:?} holds incomplete CPU pixel data")]
    IncompletePixelData(TextureRef),
}

/// Resolve `texture` to the GPU texture a consumer samples.
///
/// - An imported texture asset is looked up, or loaded through the
///   [`AssetServer`] when its catalog type is [`Texture`]'s, and once loaded
///   is uploaded into a new [`TextureStore`] texture in `color_space`. The
///   caller owns that texture and destroys it when done. Every call uploads
///   again, so a consumer keeps the result for as long as it holds the ref.
/// - A render texture asset resolves to the one registry render texture
///   its id draws into, a runtime texture to its [`RuntimeTextureRegistry`]
///   entry, and a render texture to its [`RuntimeRenderTextureRegistry`] entry. Those
///   textures belong to their registry, and the caller never destroys them.
///   `color_space` is for imported assets only: a runtime or render texture's
///   format already says how it samples.
///
/// Nothing is cached here: each consumer keeps its own residency.
pub fn resolve_sampled(
    world: &mut World,
    texture: TextureRef,
    color_space: TextureColorSpace,
) -> Result<GpuTextureId, TextureResolveError> {
    match texture_ref_parts(texture) {
        TextureRefParts::Nil => Err(TextureResolveError::Nil),
        TextureRefParts::Texture(id) => {
            let image = loaded_image(world, id)?;
            with_gpu(world, |_, gpu, textures| {
                upload_image_texture(gpu, textures, &image, color_space, "sampled_texture")
                    .ok_or(TextureResolveError::UnsampleableImage(id))
            })
        }
        TextureRefParts::RenderTexture(id) => {
            let bits = render_asset_target(world, id)?;
            render_texture(world, texture, bits)
        }
        TextureRefParts::RuntimeTexture(bits) => runtime_texture(world, texture, bits),
        TextureRefParts::RuntimeRenderTexture(bits) => render_texture(world, texture, bits),
    }
}

/// Resolve `texture` to CPU-readable RGBA8 pixels, with each side in
/// `1..=max_side` texels.
///
/// Accepts imported RGBA8 texture assets and RGBA8 runtime textures. Render
/// textures and render texture assets hold no CPU pixels and fail with
/// [`TextureResolveError::NoCpuPixels`].
///
/// Nothing is cached here: each consumer keeps its own cache or residency.
pub fn resolve_rgba8_pixels(
    world: &World,
    texture: TextureRef,
    max_side: u32,
) -> Result<ResolvedTexturePixels, TextureResolveError> {
    match texture_ref_parts(texture) {
        TextureRefParts::Nil => Err(TextureResolveError::Nil),
        TextureRefParts::RenderTexture(_) | TextureRefParts::RuntimeRenderTexture(_) => {
            Err(TextureResolveError::NoCpuPixels(texture))
        }
        TextureRefParts::Texture(id) => asset_rgba8_pixels(world, texture, id, max_side),
        TextureRefParts::RuntimeTexture(bits) => runtime_rgba8_pixels(world, texture, bits, max_side),
    }
}

fn asset_rgba8_pixels(
    world: &World,
    texture: TextureRef,
    id: AssetId,
    max_side: u32,
) -> Result<ResolvedTexturePixels, TextureResolveError> {
    let server = world
        .get_resource::<AssetServer>()
        .ok_or(TextureResolveError::MissingResource("AssetServer"))?;
    let handle = asset_handle::<Texture>(&server, id)?;
    let image = handle.get().ok_or(TextureResolveError::AssetNotLoaded {
        id,
        state: handle.state(),
    })?;
    if acacia_image::engine::texture_format(&image) != ImageFormat::Rgba8 {
        return Err(TextureResolveError::UnsupportedPixelFormat(texture));
    }
    let width = image.width();
    let height = image.height();
    let data = acacia_image::engine::texture_data(&image);
    let complete = acacia_image::engine::texture_is_data_complete(&image);
    check_rgba8_pixels(texture, width, height, max_side, data, complete)
}

fn runtime_rgba8_pixels(
    world: &World,
    texture: TextureRef,
    bits: u64,
    max_side: u32,
) -> Result<ResolvedTexturePixels, TextureResolveError> {
    let handle = Handle::<RuntimeTextureEntry>::from_bits(bits).ok_or(TextureResolveError::StaleHandle(texture))?;
    let registry = world
        .get_resource::<RuntimeTextureRegistry>()
        .ok_or(TextureResolveError::MissingResource("RuntimeTextureRegistry"))?;
    let entry = registry.get(handle).ok_or(TextureResolveError::StaleHandle(texture))?;
    if !matches!(entry.format, TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb) {
        return Err(TextureResolveError::UnsupportedPixelFormat(texture));
    }
    let data = &acacia_gpu::engine::RuntimeTextureState::of(entry).cpu_buffer;
    check_rgba8_pixels(texture, entry.width, entry.height, max_side, data, true)
}

fn check_rgba8_pixels(
    texture: TextureRef,
    width: u32,
    height: u32,
    max_side: u32,
    data: &[u8],
    complete: bool,
) -> Result<ResolvedTexturePixels, TextureResolveError> {
    if width == 0 || height == 0 || width > max_side || height > max_side {
        return Err(TextureResolveError::DimensionsOutOfRange {
            texture,
            width,
            height,
            max_side,
        });
    }
    let expected_len = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4));
    if !complete || expected_len != Some(data.len()) {
        return Err(TextureResolveError::IncompletePixelData(texture));
    }
    Ok(ResolvedTexturePixels {
        rgba: Arc::from(data),
        width,
        height,
    })
}

/// The loader handle of the imported texture asset `id`: the one `server`
/// already has, or a load of it when the catalog lists `id` as a texture. A
/// consumer that keeps the asset resident while it uses it holds the handle.
pub fn texture_asset_handle(server: &AssetServer, id: AssetId) -> Result<AssetHandle<Texture>, TextureResolveError> {
    asset_handle::<Texture>(server, id)
}

/// The loaded, complete image of the texture asset `id`.
fn loaded_image(world: &World, id: AssetId) -> Result<Arc<Texture>, TextureResolveError> {
    let server = world
        .get_resource::<AssetServer>()
        .ok_or(TextureResolveError::MissingResource("AssetServer"))?;
    let handle = asset_handle::<Texture>(&server, id)?;
    let image = handle.get().ok_or(TextureResolveError::AssetNotLoaded {
        id,
        state: handle.state(),
    })?;
    if !acacia_image::engine::texture_is_data_complete(&image) {
        return Err(TextureResolveError::UnsampleableImage(id));
    }
    Ok(image)
}

/// The handle `server` already has for `id` as a `T`, or a load of it when
/// the catalog lists `id` as a `T`.
fn asset_handle<T: Asset>(server: &AssetServer, id: AssetId) -> Result<AssetHandle<T>, TextureResolveError> {
    if let Some(handle) = server.get_handle::<T>(id) {
        return Ok(handle);
    }
    let wrong_type = TextureResolveError::WrongAssetType {
        id,
        expected: T::TYPE_NAME,
    };
    match server.type_name_for_id(id) {
        Some(type_name) if type_name == T::TYPE_NAME => Ok(server.load::<T>(id)),
        Some(_) => Err(wrong_type),
        None if server.get_untyped_handle(id).is_some() => Err(wrong_type),
        None => Err(TextureResolveError::UnknownAsset(id)),
    }
}

/// The handle bits of the registry render texture the loaded render texture
/// asset `id` draws into.
fn render_asset_target(world: &mut World, id: AssetId) -> Result<u64, TextureResolveError> {
    {
        let server = world
            .get_resource::<AssetServer>()
            .ok_or(TextureResolveError::MissingResource("AssetServer"))?;
        let handle = asset_handle::<RenderTexture>(&server, id)?;
        if handle.get().is_none() {
            return Err(TextureResolveError::AssetNotLoaded {
                id,
                state: handle.state(),
            });
        }
    }
    if world.get_resource::<RuntimeRenderTextureRegistry>().is_none() {
        return Err(TextureResolveError::MissingResource("RuntimeRenderTextureRegistry"));
    }
    resolve_target(world, id).ok_or(TextureResolveError::InvalidRenderTextureAsset(id))
}

fn runtime_texture(world: &mut World, texture: TextureRef, bits: u64) -> Result<GpuTextureId, TextureResolveError> {
    let handle = Handle::<RuntimeTextureEntry>::from_bits(bits).ok_or(TextureResolveError::StaleHandle(texture))?;
    with_gpu(world, |world, gpu, textures| {
        let mut registry = world
            .get_resource_mut::<RuntimeTextureRegistry>()
            .ok_or(TextureResolveError::MissingResource("RuntimeTextureRegistry"))?;
        if registry.get(handle).is_none() {
            return Err(TextureResolveError::StaleHandle(texture));
        }
        registry
            .ensure_gpu_texture(handle, gpu, textures)
            .ok_or(TextureResolveError::GpuTextureCreation(texture))
    })
}

fn render_texture(world: &mut World, texture: TextureRef, bits: u64) -> Result<GpuTextureId, TextureResolveError> {
    let handle =
        Handle::<RuntimeRenderTextureEntry>::from_bits(bits).ok_or(TextureResolveError::StaleHandle(texture))?;
    with_gpu(world, |world, gpu, textures| {
        let mut registry = world
            .get_resource_mut::<RuntimeRenderTextureRegistry>()
            .ok_or(TextureResolveError::MissingResource("RuntimeRenderTextureRegistry"))?;
        if registry.get(handle).is_none() {
            return Err(TextureResolveError::StaleHandle(texture));
        }
        registry
            .ensure_gpu_target(handle, gpu, textures)
            .map(|target| target.color_texture)
            .ok_or(TextureResolveError::GpuTextureCreation(texture))
    })
}

/// Run `resolve` with the device and the texture store taken out of `world`,
/// and the rest of the world beside them.
fn with_gpu<T>(
    world: &mut World,
    resolve: impl FnOnce(&mut World, &GpuDevice, &mut TextureStore) -> Result<T, TextureResolveError>,
) -> Result<T, TextureResolveError> {
    world
        .resource_scope::<TextureStore, _>(|world, mut textures| {
            world
                .resource_scope::<GpuDevice, _>(|world, gpu| resolve(world, &gpu, &mut textures))
                .unwrap_or(Err(TextureResolveError::MissingResource("GpuDevice")))
        })
        .unwrap_or(Err(TextureResolveError::MissingResource("TextureStore")))
}

#[cfg(test)]
#[path = "tests/texture_resolve.rs"]
mod tests;
