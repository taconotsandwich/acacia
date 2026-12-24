//! Loads the cubemap sky selected from the scene and owns its GPU resources.

use std::sync::Arc;

use acacia_core::AssetState;
use acacia_core::TextureColorSpace;
use acacia_ecs::{Resource, World};
use acacia_gpu::{BindGroupStore, GpuDevice, GpuTextureId, TextureStore};
use acacia_image::Texture;
use acacia_loader::{AssetServer, Handle};
use acacia_render::RenderTargetSettings;
use acacia_render3d::skybox::{AuthoredSkyCubemap, SkyCubemapSource, Skybox};
use acacia_shader::ShaderVariantCache;

use crate::camera_uniforms::CameraUniformBuffer;
use crate::sky_feature::SkyboxPipelineRes;

/// Retains the selected sky's handles so reloads keep the same asset identity.
#[derive(Default)]
pub struct SkyboxLoadState {
    pending: Option<(SkyCubemapSource, [Handle<Texture>; 6])>,
    /// The last complete payload processed, including a rejected payload.
    applied_for: Option<SkyCubemapSource>,
    applied_images: Option<[Arc<Texture>; 6]>,
    built_cubemap: Option<GpuTextureId>,
    failed_faces: u8,
}

impl Resource for SkyboxLoadState {}

/// Load the scene's selected cubemap before rendering. Texture reloads replace
/// their Arc payload while retaining their asset id and handle.
pub fn load_skybox_cubemap(world: &mut World) {
    let Some(sky) = world
        .get_resource::<AuthoredSkyCubemap>()
        .and_then(|authored| authored.0)
    else {
        teardown(world);
        return;
    };

    let selected = world
        .get_resource::<SkyboxLoadState>()
        .is_some_and(|state| state.pending.as_ref().is_some_and(|(selected, _)| *selected == sky));
    if !selected {
        clear_owned_sky(world);
        {
            let mut state = state_mut(world);
            state.pending = None;
            state.failed_faces = 0;
        }
        let Some(server) = world.get_resource::<AssetServer>() else {
            return;
        };
        let handles = sky.faces.map(|face| server.load::<Texture>(face));
        drop(server);
        state_mut(world).pending = Some((sky, handles));
    }

    let (images, failed_faces) = {
        let state = world.resource::<SkyboxLoadState>();
        let (_, handles) = state.pending.as_ref().expect("selected sky has handles");
        let images = handles.iter().map(Handle::get).collect::<Option<Vec<_>>>();
        let failed_faces = handles.iter().enumerate().fold(0_u8, |mask, (index, handle)| {
            mask | (u8::from(handle.state() == AssetState::Failed) << index)
        });
        (images, failed_faces)
    };
    let previous_failures = state_mut(world).failed_faces;
    state_mut(world).failed_faces = failed_faces;
    if failed_faces != 0 && failed_faces != previous_failures {
        let index = failed_faces.trailing_zeros() as usize;
        tracing::warn!("skybox cubemap face {:?} failed to load", sky.faces[index]);
    }
    let Some(images) = images else {
        // Retain the handles: the asset server's normal retry/reload path can
        // publish a repaired payload through them without another sky edit.
        clear_owned_sky(world);
        return;
    };
    let images: [Arc<Texture>; 6] = images.try_into().expect("six face images");
    let unchanged = world.get_resource::<SkyboxLoadState>().is_some_and(|state| {
        state.applied_for == Some(sky)
            && state.applied_images.as_ref().is_some_and(|previous| {
                previous
                    .iter()
                    .zip(&images)
                    .all(|(previous, image)| Arc::ptr_eq(previous, image))
            })
    });
    if unchanged {
        return;
    }

    // A selected sky or one of its payloads changed. Its old draw and derived
    // lighting must not survive a missing, invalid or unsupported replacement.
    clear_owned_sky(world);
    if let Err(reason) = validate_cubemap_faces(&images) {
        tracing::warn!("skybox cubemap rejected: {reason}");
        record_payload(world, sky, images);
        return;
    }

    if world.get_resource::<GpuDevice>().is_none()
        || world.get_resource::<TextureStore>().is_none()
        || world.get_resource::<BindGroupStore>().is_none()
        || world.get_resource::<CameraUniformBuffer>().is_none()
        || world.get_resource::<ShaderVariantCache>().is_none()
    {
        return;
    }

    let shaders = world.resource::<ShaderVariantCache>().library().clone();
    let gpu = world.remove_resource::<GpuDevice>().unwrap();
    let mut textures = world.remove_resource::<TextureStore>().unwrap();
    let faces = images.each_ref().map(Arc::as_ref);
    let Some(cubemap) = build_cubemap_texture(&gpu, &mut textures, &faces) else {
        world.insert_resource(textures);
        world.insert_resource(gpu);
        tracing::warn!("skybox cubemap face format or upload is not supported");
        record_payload(world, sky, images);
        return;
    };

    let pipeline_res = {
        let target_settings = world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default();
        let bind_groups = world.resource::<BindGroupStore>();
        let camera_ub = world.resource::<CameraUniformBuffer>();
        bind_groups.get_layout(camera_ub.layout).ok().map(|camera_layout| {
            let cube_view = textures
                .texture(cubemap)
                .expect("cubemap texture just created")
                .create_view(&acacia_rhi::TextureViewDescriptor {
                    label: Some("skybox_cube_view".into()),
                    dimension: Some(acacia_rhi::TextureViewDimension::Cube),
                    array_layer_count: Some(6),
                    ..Default::default()
                });
            SkyboxPipelineRes::new(
                &gpu,
                &shaders,
                camera_layout,
                &cube_view,
                sky.luminance,
                sky.rotation,
                &target_settings,
            )
        })
    };
    let Some(pipeline_res) = pipeline_res else {
        let _ = textures.destroy(cubemap);
        world.insert_resource(textures);
        world.insert_resource(gpu);
        return;
    };
    let pipeline_res = match pipeline_res {
        Ok(pipeline) => pipeline,
        Err(error) => {
            let _ = textures.destroy(cubemap);
            world.insert_resource(textures);
            world.insert_resource(gpu);
            tracing::warn!("skybox pipeline creation failed: {error}");
            record_payload(world, sky, images);
            return;
        }
    };

    world.insert_resource(textures);
    world.insert_resource(gpu);
    world.insert_resource(pipeline_res);
    world.insert_resource(Skybox {
        cubemap,
        intensity: sky.luminance,
        rotation: sky.rotation,
        enabled: true,
    });
    record_payload(world, sky, images);
    state_mut(world).built_cubemap = Some(cubemap);
}

fn record_payload(world: &mut World, sky: SkyCubemapSource, images: [Arc<Texture>; 6]) {
    let mut state = state_mut(world);
    state.applied_for = Some(sky);
    state.applied_images = Some(images);
}

fn clear_owned_sky(world: &mut World) {
    let owned = world
        .get_resource::<SkyboxLoadState>()
        .is_some_and(|state| state.pending.is_some() || state.applied_for.is_some() || state.built_cubemap.is_some());
    if !owned {
        return;
    }
    let mut state = state_mut(world);
    state.applied_for = None;
    state.applied_images = None;
    let built = state.built_cubemap.take();
    if let Some(handle) = built
        && let Some(mut textures) = world.get_resource_mut::<TextureStore>()
    {
        // Existing views and encoded draws retain the old GPU texture.
        let _ = textures.release(handle);
    }
    world.remove_resource::<SkyboxPipelineRes>();
    if world
        .get_resource::<Skybox>()
        .is_some_and(|skybox| skybox.enabled || skybox.cubemap != GpuTextureId::PLACEHOLDER)
    {
        world.insert_resource(Skybox::default());
    }
}

fn teardown(world: &mut World) {
    clear_owned_sky(world);
    if let Some(mut state) = world.get_resource_mut::<SkyboxLoadState>() {
        state.pending = None;
        state.failed_faces = 0;
    }
}

fn state_mut(world: &mut World) -> acacia_ecs::MutRef<'_, SkyboxLoadState> {
    if world.get_resource::<SkyboxLoadState>().is_none() {
        world.insert_resource(SkyboxLoadState::default());
    }
    world.get_resource_mut::<SkyboxLoadState>().unwrap()
}

/// All six faces must be complete, square, identically sized, and share one
/// format so they can live as layers of a single cube texture.
fn validate_cubemap_faces<I: std::ops::Deref<Target = Texture>>(faces: &[I]) -> Result<(), String> {
    let first = &faces[0];
    let first_format = acacia_image::engine::texture_format(first);
    for (index, face) in faces.iter().enumerate() {
        let face_format = acacia_image::engine::texture_format(face);
        if !acacia_image::engine::texture_is_data_complete(face) {
            return Err(format!("face {index} has incomplete image data"));
        }
        if face.mip_level_count() > face.width().ilog2() + 1 {
            return Err(format!("face {index} has more mips than its extent supports"));
        }
        if face.width() != face.height() {
            return Err(format!(
                "face {index} is {}x{}; cubemap faces must be square",
                face.width(),
                face.height()
            ));
        }
        if face.width() != first.width() || face.height() != first.height() {
            return Err(format!(
                "face {index} is {}x{} but face 0 is {}x{}; all faces must match",
                face.width(),
                face.height(),
                first.width(),
                first.height()
            ));
        }
        if face_format != first_format {
            return Err(format!(
                "face {index} format {:?} differs from face 0 format {:?}",
                face_format, first_format
            ));
        }
        if face.mip_level_count() != first.mip_level_count() {
            return Err(format!(
                "face {index} has {} mips but face 0 has {}; all faces must match",
                face.mip_level_count(),
                first.mip_level_count()
            ));
        }
    }
    Ok(())
}

/// Create a 6-layer cube texture from validated face images and upload every
/// face's mip chain. Returns `None` when the device lacks the compressed
/// format the faces use.
fn build_cubemap_texture(gpu: &GpuDevice, textures: &mut TextureStore, faces: &[&Texture; 6]) -> Option<GpuTextureId> {
    let first = faces[0];
    let format = acacia_render::texture_upload::image_texture_format(
        acacia_image::engine::texture_format(first),
        TextureColorSpace::Srgb,
    );
    let required_usages = acacia_rhi::TextureUsages::TEXTURE_BINDING | acacia_rhi::TextureUsages::COPY_DST;
    if !gpu
        .texture_format_capabilities(format)
        .is_some_and(|capabilities| capabilities.allowed_usages.contains(required_usages))
    {
        return None;
    }

    let label = format!("skybox_cubemap_{}x{}", first.width(), first.height());
    let texture = gpu
        .create_texture(
            &acacia_rhi::TextureDescriptor::new(
                acacia_rhi::Extent3d {
                    width: first.width(),
                    height: first.height(),
                    depth_or_array_layers: 6,
                },
                acacia_rhi::TextureDimension::D2,
                format,
                required_usages,
            )
            .with_label(&label)
            .with_mip_level_count(first.mip_level_count()),
        )
        .ok()?;
    let handle = textures.import_external(&texture, format, texture.size(), 1);

    let texture = textures.texture(handle).expect("texture just created");
    let uploaded = (|| {
        for (face_index, face) in faces.iter().enumerate() {
            let face_format = acacia_image::engine::texture_format(face);
            for level in 0..face.mip_level_count() {
                let mip = acacia_image::engine::texture_mip_level(face, level)?;
                // Block-compressed mips smaller than a block must be copied at a
                // block-aligned extent or wgpu rejects the copy; `physical_extent`
                // is a no-op for uncompressed formats.
                let (copy_width, copy_height) = face_format.physical_extent(mip.width, mip.height);
                let extent = acacia_rhi::Extent3d {
                    width: copy_width,
                    height: copy_height,
                    depth_or_array_layers: 1,
                };
                gpu.write_texture(
                    acacia_gpu::api::TexelCopyTextureInfo {
                        texture,
                        mip_level: level,
                        origin: acacia_rhi::Origin3d {
                            x: 0,
                            y: 0,
                            z: face_index as u32,
                        },
                        aspect: acacia_rhi::TextureAspect::All,
                    },
                    mip.data,
                    acacia_rhi::BufferDataLayout {
                        offset: 0,
                        bytes_per_row: Some(face_format.bytes_per_row(mip.width)),
                        rows_per_image: Some(face_format.rows_per_image(mip.height)),
                    },
                    extent,
                )
                .ok()?;
            }
        }

        Some(())
    })();
    if uploaded.is_none() {
        let _ = textures.destroy(handle);
        return None;
    }
    Some(handle)
}

#[cfg(test)]
#[path = "tests/skybox_load/mod.rs"]
mod tests;
