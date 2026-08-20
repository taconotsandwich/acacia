//! Loader that turns the skybox feature asset's six cubemap face images
//! into the GPU cubemap behind the [`Skybox`] resource.
//!
//! The `Skybox` resource defaults to disabled and was previously only ever
//! populated by tests, so a project could enable the `acacia::skybox` render
//! feature but had no way to supply a cubemap. The skybox feature asset now
//! carries six face image keys plus an intensity;
//! `acacia_render_pipeline_apply_config` parses them into a
//! [`SkyboxCubemapConfig`] resource, and [`load_skybox_cubemap`] (an
//! exclusive `PreRender` system) loads the face images through the asset
//! server, assembles the 6-layer cube texture, and inserts the enabled
//! `Skybox` plus its [`SkyboxPipelineRes`].
//!
//! The load is change-detected against the config value: a re-applied
//! identical config costs one comparison per frame, while a changed config
//! destroys the old cubemap and rebuilds. The IBL builder
//! (`build_ibl_from_skybox`) keys off the cubemap handle, so a rebuilt
//! skybox re-convolves the IBL resources automatically.

use acacia_ecs::{Resource, World};
use acacia_gpu::{BindGroupStore, GpuDevice, TextureHandle, TextureStore};
use acacia_image::Texture;
use acacia_loader::{AssetServer, Handle, HandleState};
use acacia_render::RenderTargetSettings;
use acacia_render3d::skybox::Skybox;
use acacia_shader::ShaderVariantCache;

use crate::camera_uniforms::CameraUniformBuffer;
use crate::draw::image_wgpu_format;
use crate::skybox_feature::SkyboxPipelineRes;

/// Cubemap face keys and intensity parsed from the `acacia::skybox` feature
/// settings. Inserted (or removed) by `acacia_render_pipeline_apply_config`;
/// consumed by [`load_skybox_cubemap`].
#[derive(Clone, Debug, PartialEq)]
pub struct SkyboxCubemapConfig {
    /// Asset catalog keys (`project://assets/...`) for the +X, -X, +Y, -Y,
    /// +Z, -Z faces, in that order.
    pub faces: [String; 6],
    pub intensity: f32,
}

impl Resource for SkyboxCubemapConfig {}

/// Change-detection and in-flight state for [`load_skybox_cubemap`].
#[derive(Default)]
pub struct SkyboxLoadState {
    /// Face image handles requested for the config currently being loaded.
    pending: Option<(SkyboxCubemapConfig, [Handle<Texture>; 6])>,
    /// Config the current `Skybox` was built from, or that failed terminally
    /// (bad key, mismatched faces). Skips rework until the config changes.
    applied_for: Option<SkyboxCubemapConfig>,
    /// Cubemap texture owned by this loader, destroyed on rebuild/teardown.
    built_cubemap: Option<TextureHandle>,
}

impl Resource for SkyboxLoadState {}

/// Exclusive `PreRender` system: build the skybox cubemap from the face
/// images named by [`SkyboxCubemapConfig`] and insert the enabled
/// [`Skybox`] and [`SkyboxPipelineRes`].
///
/// No-op until the GPU device, texture store, camera uniform layout, and
/// all six face images are available; face loads are polled across frames.
/// When the config resource is absent (skybox feature removed or has no
/// faces), tears down any previously built cubemap and disables the skybox.
pub fn load_skybox_cubemap(world: &mut World) {
    let Some(config) = world
        .get_resource::<SkyboxCubemapConfig>()
        .map(|config| config.clone())
    else {
        teardown(world);
        return;
    };

    let already_applied = world
        .get_resource::<SkyboxLoadState>()
        .is_some_and(|s| s.applied_for.as_ref() == Some(&config));
    if already_applied {
        return;
    }

    // Resolve the six face handles once per config; load_key starts the
    // asynchronous loads. A bad key is terminal for this config.
    let needs_handles = !world
        .get_resource::<SkyboxLoadState>()
        .is_some_and(|s| matches!(&s.pending, Some((c, _)) if c == &config));
    if needs_handles {
        let Some(server) = world.get_resource::<AssetServer>() else {
            return;
        };
        let mut handles = Vec::with_capacity(6);
        let mut failure = None;
        for key in &config.faces {
            match server.load_key::<Texture>(key) {
                Ok(handle) => handles.push(handle),
                Err(err) => {
                    failure = Some(format!(
                        "skybox cubemap face \"{key}\" failed to load: {err}"
                    ));
                    break;
                }
            }
        }
        drop(server);
        if let Some(failure) = failure {
            tracing::warn!("{failure}");
            let state = state_mut(world);
            state.pending = None;
            state.applied_for = Some(config);
            return;
        }
        let handles: [Handle<Texture>; 6] = handles.try_into().expect("six face handles");
        state_mut(world).pending = Some((config.clone(), handles));
    }

    // Poll the face loads; come back next frame while any is in flight.
    // A failed load (missing bytes, decode error) is terminal for this config.
    let images = {
        let Some(state) = world.get_resource::<SkyboxLoadState>() else {
            return;
        };
        let Some((_, handles)) = &state.pending else {
            return;
        };
        if let Some(failed) = handles
            .iter()
            .position(|h| h.state() == HandleState::Failed)
        {
            tracing::warn!(
                "skybox cubemap face \"{}\" failed to load",
                config.faces[failed]
            );
            drop(state);
            let state = state_mut(world);
            state.pending = None;
            state.applied_for = Some(config);
            return;
        }
        let loaded: Vec<_> = handles.iter().filter_map(|h| h.get()).collect();
        if loaded.len() < 6 {
            return;
        }
        loaded
    };

    if let Err(reason) = validate_cubemap_faces(&images) {
        tracing::warn!("skybox cubemap rejected: {reason}");
        let state = state_mut(world);
        state.pending = None;
        state.applied_for = Some(config);
        return;
    }

    // GPU resources must all be present to build; retry next frame otherwise
    // (the camera uniform layout appears once GPU pipeline init has run).
    if world.get_resource::<GpuDevice>().is_none()
        || world.get_resource::<TextureStore>().is_none()
        || world.get_resource::<BindGroupStore>().is_none()
        || world.get_resource::<CameraUniformBuffer>().is_none()
        || world.get_resource::<ShaderVariantCache>().is_none()
    {
        return;
    }

    let shaders = world
        .get_resource::<ShaderVariantCache>()
        .expect("shader cache presence checked")
        .library()
        .clone();
    let gpu = world.remove_resource::<GpuDevice>().unwrap();
    let mut textures = world.remove_resource::<TextureStore>().unwrap();

    let faces: [&Texture; 6] = [
        &images[0], &images[1], &images[2], &images[3], &images[4], &images[5],
    ];
    let built = build_cubemap_texture(&gpu, &mut textures, &faces);

    let Some(cubemap) = built else {
        // Unsupported texture format on this device; terminal for the config.
        world.insert_resource(textures);
        world.insert_resource(gpu);
        tracing::warn!("skybox cubemap face format is not supported by the GPU device");
        let state = state_mut(world);
        state.pending = None;
        state.applied_for = Some(config);
        return;
    };

    let pipeline_res = {
        let target_settings = world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default();
        let bind_groups = world.resource::<BindGroupStore>();
        let camera_ub = world.resource::<CameraUniformBuffer>();
        bind_groups
            .get_layout(camera_ub.layout)
            .ok()
            .map(|camera_layout| {
                let cube_view = textures
                    .texture(cubemap)
                    .expect("cubemap texture just created")
                    .create_view(&acacia_gpu::api::TextureViewDescriptor {
                        label: Some("skybox_cube_view"),
                        dimension: Some(acacia_gpu::api::TextureViewDimension::Cube),
                        array_layer_count: Some(6),
                        ..Default::default()
                    });
                SkyboxPipelineRes::new(
                    &gpu,
                    &shaders,
                    camera_layout,
                    &cube_view,
                    config.intensity,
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
            let state = state_mut(world);
            state.pending = None;
            state.applied_for = Some(config);
            return;
        }
    };

    // Replace any previous cubemap after the new one is fully built.
    let previous = state_mut(world).built_cubemap.take();
    if let Some(old) = previous {
        let _ = textures.destroy(old);
    }

    world.insert_resource(textures);
    world.insert_resource(gpu);
    world.insert_resource(pipeline_res);
    world.insert_resource(Skybox {
        cubemap,
        intensity: config.intensity,
        enabled: true,
    });

    let state = state_mut(world);
    state.pending = None;
    state.applied_for = Some(config);
    state.built_cubemap = Some(cubemap);
}

/// Disable and free a previously built skybox when the config goes away.
fn teardown(world: &mut World) {
    let had_skybox = world
        .get_resource::<SkyboxLoadState>()
        .is_some_and(|s| s.applied_for.is_some() || s.pending.is_some());
    if !had_skybox {
        return;
    }
    let state = state_mut(world);
    state.pending = None;
    state.applied_for = None;
    let built = state.built_cubemap.take();
    if let Some(handle) = built {
        if let Some(textures) = world.get_resource_mut::<TextureStore>() {
            let _ = textures.destroy(handle);
        }
        world.remove_resource::<SkyboxPipelineRes>();
        world.insert_resource(Skybox::default());
    }
}

fn state_mut(world: &mut World) -> &mut SkyboxLoadState {
    if world.get_resource::<SkyboxLoadState>().is_none() {
        world.insert_resource(SkyboxLoadState::default());
    }
    world.get_resource_mut::<SkyboxLoadState>().unwrap()
}

/// All six faces must be complete, square, identically sized, and share one
/// format so they can live as layers of a single cube texture.
fn validate_cubemap_faces<I: std::ops::Deref<Target = Texture>>(faces: &[I]) -> Result<(), String> {
    let first = &faces[0];
    for (index, face) in faces.iter().enumerate() {
        if !face.is_data_complete() {
            return Err(format!("face {index} has incomplete image data"));
        }
        if face.width != face.height {
            return Err(format!(
                "face {index} is {}x{}; cubemap faces must be square",
                face.width, face.height
            ));
        }
        if face.width != first.width || face.height != first.height {
            return Err(format!(
                "face {index} is {}x{} but face 0 is {}x{}; all faces must match",
                face.width, face.height, first.width, first.height
            ));
        }
        if face.format != first.format {
            return Err(format!(
                "face {index} format {:?} differs from face 0 format {:?}",
                face.format, first.format
            ));
        }
        if face.mip_count() != first.mip_count() {
            return Err(format!(
                "face {index} has {} mips but face 0 has {}; all faces must match",
                face.mip_count(),
                first.mip_count()
            ));
        }
    }
    Ok(())
}

/// Create a 6-layer cube texture from validated face images and upload every
/// face's mip chain. Returns `None` when the device lacks the compressed
/// format the faces use.
fn build_cubemap_texture(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    faces: &[&Texture; 6],
) -> Option<TextureHandle> {
    let first = faces[0];
    let format = image_wgpu_format(first.format);
    let required_usages =
        acacia_gpu::api::TextureUsages::TEXTURE_BINDING | acacia_gpu::api::TextureUsages::COPY_DST;
    if !gpu
        .texture_format_capabilities(format)
        .is_some_and(|capabilities| capabilities.allowed_usages.contains(required_usages))
    {
        return None;
    }

    let label = format!("skybox_cubemap_{}x{}", first.width, first.height);
    let handle = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: &label,
            size: acacia_gpu::api::Extent3d {
                width: first.width,
                height: first.height,
                depth_or_array_layers: 6,
            },
            format,
            usage: required_usages,
            mip_level_count: first.mip_count(),
            sample_count: 1,
            dimension: acacia_gpu::api::TextureDimension::D2,
        },
    );

    let texture = textures.texture(handle).expect("texture just created");
    for (face_index, face) in faces.iter().enumerate() {
        for level in 0..face.mip_count() {
            let mip = face.mip_level(level)?;
            // Block-compressed mips smaller than a block must be copied at a
            // block-aligned extent or wgpu rejects the copy; `physical_extent`
            // is a no-op for uncompressed formats.
            let (copy_width, copy_height) = face.format.physical_extent(mip.width, mip.height);
            let extent = acacia_gpu::api::Extent3d {
                width: copy_width,
                height: copy_height,
                depth_or_array_layers: 1,
            };
            gpu.write_texture(
                acacia_gpu::api::TexelCopyTextureInfo {
                    texture,
                    mip_level: level,
                    origin: acacia_gpu::api::Origin3d {
                        x: 0,
                        y: 0,
                        z: face_index as u32,
                    },
                    aspect: acacia_gpu::api::TextureAspect::All,
                },
                mip.data,
                acacia_gpu::api::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(face.format.bytes_per_row(mip.width)),
                    rows_per_image: Some(face.format.rows_per_image(mip.height)),
                },
                extent,
            )
            .ok()?;
        }
    }

    Some(handle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_image::ImageFormat;

    fn rgba_face(width: u32, height: u32) -> Texture {
        Texture {
            width,
            height,
            format: ImageFormat::Rgba8,
            data: vec![0u8; (width * height * 4) as usize],
            mips: Vec::new(),
        }
    }

    #[test]
    fn validate_accepts_matching_square_faces() {
        let faces: Vec<_> = (0..6).map(|_| rgba_face(4, 4)).collect();
        let refs: Vec<&Texture> = faces.iter().collect();
        assert!(validate_cubemap_faces(&refs).is_ok());
    }

    #[test]
    fn validate_rejects_non_square_face() {
        let mut faces: Vec<_> = (0..6).map(|_| rgba_face(4, 4)).collect();
        faces[2] = rgba_face(4, 8);
        let refs: Vec<&Texture> = faces.iter().collect();
        let err = validate_cubemap_faces(&refs).unwrap_err();
        assert!(err.contains("must be square"), "{err}");
    }

    #[test]
    fn validate_rejects_size_mismatch() {
        let mut faces: Vec<_> = (0..6).map(|_| rgba_face(4, 4)).collect();
        faces[5] = rgba_face(8, 8);
        let refs: Vec<&Texture> = faces.iter().collect();
        let err = validate_cubemap_faces(&refs).unwrap_err();
        assert!(err.contains("all faces must match"), "{err}");
    }

    #[test]
    fn validate_rejects_format_mismatch() {
        let mut faces: Vec<_> = (0..6).map(|_| rgba_face(4, 4)).collect();
        faces[1].format = ImageFormat::Bc7;
        faces[1].data = vec![0u8; 16];
        let refs: Vec<&Texture> = faces.iter().collect();
        let err = validate_cubemap_faces(&refs).unwrap_err();
        assert!(err.contains("format"), "{err}");
    }

    #[test]
    fn config_equality_drives_change_detection() {
        let a = SkyboxCubemapConfig {
            faces: std::array::from_fn(|i| format!("face{i}")),
            intensity: 1.0,
        };
        let mut b = a.clone();
        assert_eq!(a, b);
        b.intensity = 2.0;
        assert_ne!(a, b);
    }
}
