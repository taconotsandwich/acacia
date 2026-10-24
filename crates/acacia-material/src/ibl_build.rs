//! Production builder for the image-based lighting (IBL) GPU resources.
//!
//! The lighting group (`lighting_group.rs`) binds the environment to every
//! PBR pass only when `IblBrdfLut`, `IblPrefilteredEnv`, and
//! `IblDiffuseIrradiance` are all present as world resources. Those types
//! live in `acacia-light3d` and were previously only ever constructed in
//! tests, so the production path always fell back to flat ambient.
//!
//! [`build_ibl_from_skybox`] closes that gap: an exclusive `PreRender`
//! system that builds the three resources from the active [`Skybox`]
//! cubemap and inserts them into the world. The BRDF LUT is
//! skybox-independent and built once; the prefiltered specular and diffuse
//! irradiance cubes are convolved from the skybox cube view.
//!
//! These convolutions are expensive (one compute dispatch per prefilter
//! mip, plus the irradiance pass), so the build is guarded by
//! [`IblBuildState`]: it runs when the skybox cubemap first becomes
//! available and re-runs only when the skybox texture handle changes
//! (handles are generational, so a reload bumps the generation). An
//! unchanged skybox costs a single handle comparison per frame.

use acacia_ecs::{Resource, World};
use acacia_gpu::{GpuDevice, TextureHandle, TextureStore};
use acacia_light3d::{IblBrdfLut, IblDiffuseIrradiance, IblPrefilteredEnv};
use acacia_render3d::skybox::Skybox;
use acacia_shader::{ShaderError, ShaderLibrary, ShaderVariantCache};

/// Change-detection state for [`build_ibl_from_skybox`].
///
/// `built_for` records the skybox cubemap handle the IBL resources were
/// last built from. `None` means nothing has been built yet. Because
/// `TextureHandle` carries a generation, a reloaded skybox compares
/// unequal and triggers a rebuild.
#[derive(Default)]
pub struct IblBuildState {
    /// Skybox cubemap handle the resources were last built from.
    pub built_for: Option<TextureHandle>,
    pub built_rotation: f32,
    /// Number of times the GPU build actually ran. Used by tests to assert
    /// the build is not repeated for an unchanged skybox.
    pub build_count: u32,
}

impl Resource for IblBuildState {}

/// Exclusive `PreRender` system: build and insert the IBL resources from
/// the active skybox cubemap.
///
/// No-op unless a `GpuDevice`, `TextureStore`, and an enabled `Skybox`
/// with a live (non-placeholder) cubemap are all present, and the skybox
/// handle differs from the one already built. Builds `IblBrdfLut` once and
/// (re)builds `IblPrefilteredEnv` + `IblDiffuseIrradiance` from the skybox
/// cube view.
pub fn build_ibl_from_skybox(world: &mut World) {
    // Resolve the skybox cubemap handle, skipping when no usable skybox is
    // configured. A disabled skybox or a placeholder handle leaves the IBL
    // resources absent so the lighting pass keeps its flat-ambient fallback.
    let (cubemap, rotation) = {
        let Some(skybox) = world.get_resource::<Skybox>() else {
            return;
        };
        if !skybox.enabled || skybox.cubemap == TextureHandle::PLACEHOLDER {
            return;
        }
        (skybox.cubemap, skybox.rotation)
    };

    // Change-detection guard: bail out before any GPU work if we already
    // built for this exact handle. `built_for` defaults to `None` so the
    // first present skybox always builds.
    let already_built = world
        .get_resource::<IblBuildState>()
        .is_some_and(|s| s.built_for == Some(cubemap) && s.built_rotation == rotation);
    if already_built {
        return;
    }

    if world.get_resource::<GpuDevice>().is_none()
        || world.get_resource::<TextureStore>().is_none()
        || world.get_resource::<ShaderVariantCache>().is_none()
    {
        return;
    }
    let shaders = world
        .get_resource::<ShaderVariantCache>()
        .expect("shader cache presence checked")
        .library()
        .clone();

    // Take the GPU device and texture store out to satisfy the borrow
    // checker while we insert new resources back into the world. Both are
    // restored before returning.
    let gpu = world.remove_resource::<GpuDevice>().unwrap();
    let textures = world.remove_resource::<TextureStore>().unwrap();

    let result = build_resources(&gpu, &shaders, &textures, cubemap, rotation);

    world.insert_resource(textures);

    let Some((brdf, prefilter, irradiance)) = (match result {
        Ok(resources) => resources,
        Err(error) => {
            tracing::warn!("IBL build rejected baked shader packages: {error}");
            None
        }
    }) else {
        // The handle did not resolve to a live cube texture this frame
        // (e.g. mid-reload). Restore the GPU device and try again later
        // without recording a build.
        world.insert_resource(gpu);
        return;
    };

    world.insert_resource(gpu);
    world.insert_resource(brdf);
    world.insert_resource(prefilter);
    world.insert_resource(irradiance);

    // Record the handle we built for and bump the build counter so an
    // unchanged skybox short-circuits on subsequent frames.
    let count = world
        .get_resource::<IblBuildState>()
        .map(|s| s.build_count)
        .unwrap_or(0)
        + 1;
    world.insert_resource(IblBuildState {
        built_for: Some(cubemap),
        built_rotation: rotation,
        build_count: count,
    });
}

/// Build the three IBL resources from a skybox cubemap handle. Returns
/// `None` if the handle does not resolve to a live texture in `textures`.
fn build_resources(
    gpu: &GpuDevice,
    shaders: &ShaderLibrary,
    textures: &TextureStore,
    cubemap: TextureHandle,
    rotation: f32,
) -> Result<Option<(IblBrdfLut, IblPrefilteredEnv, IblDiffuseIrradiance)>, ShaderError> {
    let Ok(texture) = textures.texture(cubemap) else {
        return Ok(None);
    };
    let cube_view = texture.create_view(&acacia_gpu::api::TextureViewDescriptor {
        label: Some("ibl_source_skybox_cube_view"),
        dimension: Some(acacia_gpu::api::TextureViewDimension::Cube),
        array_layer_count: Some(6),
        ..Default::default()
    });

    let brdf = IblBrdfLut::new(gpu, shaders)?;
    let prefilter = IblPrefilteredEnv::build_from(gpu, shaders, &cube_view, rotation)?;
    let irradiance = IblDiffuseIrradiance::build_from(gpu, shaders, &cube_view, rotation)?;
    Ok(Some((brdf, prefilter, irradiance)))
}
