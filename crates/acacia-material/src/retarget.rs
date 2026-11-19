//! Material pipelines that follow the render target settings.

use acacia_ecs::{Resource, World};
use acacia_gpu::{BindGroupStore, GpuDevice, TextureFormat};
use acacia_render::RenderTargetSettings;
use acacia_shader::{ShaderError, ShaderLibrary, ShaderVariantCache};

use crate::lit::LitPipelineRes;
use crate::pbr::{DeferredLightingPipelineRes, PbrPipelineRes};
use crate::sky_feature::SkyboxPipelineRes;
use crate::stylized::StylizedPipelineRes;
use crate::unlit::UnlitPipelineRes;

/// What a material pipeline is built for: the formats and the sample count
/// of the targets it draws into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PipelineTarget {
    pub hdr_format: TextureFormat,
    pub depth_format: TextureFormat,
    pub sample_count: u32,
}

impl PipelineTarget {
    pub fn of(settings: &RenderTargetSettings) -> Self {
        Self {
            hdr_format: settings.hdr_format,
            depth_format: settings.depth_format,
            sample_count: settings.sample_count,
        }
    }
}

/// Rebuild the material pipelines built for other targets than the ones the
/// render target settings now describe, so that they match the targets the
/// frame draws into.
pub fn retarget_material_pipelines(world: &mut World) {
    let Some(settings) = world
        .get_resource::<RenderTargetSettings>()
        .map(|settings| *settings)
    else {
        return;
    };
    retarget(
        world,
        &settings,
        |res: &UnlitPipelineRes| res.target,
        UnlitPipelineRes::retargeted,
    );
    retarget(
        world,
        &settings,
        |res: &LitPipelineRes| res.target,
        LitPipelineRes::retargeted,
    );
    retarget(
        world,
        &settings,
        |res: &PbrPipelineRes| res.target,
        PbrPipelineRes::retargeted,
    );
    retarget(
        world,
        &settings,
        |res: &StylizedPipelineRes| res.target,
        StylizedPipelineRes::retargeted,
    );
    retarget(
        world,
        &settings,
        |res: &DeferredLightingPipelineRes| res.target,
        DeferredLightingPipelineRes::retargeted,
    );
    retarget(
        world,
        &settings,
        |res: &SkyboxPipelineRes| res.target,
        |res: SkyboxPipelineRes, gpu, shaders, _, settings| res.retargeted(gpu, shaders, settings),
    );
}

/// Replace the `T` in `world`, built for `built_for`, with `rebuild` of it
/// when the targets of `settings` differ. `rebuild` takes the stale `T`, so
/// it can drop the old pipelines before it builds their replacements.
fn retarget<T: Resource>(
    world: &mut World,
    settings: &RenderTargetSettings,
    built_for: fn(&T) -> PipelineTarget,
    rebuild: fn(
        T,
        &GpuDevice,
        &ShaderLibrary,
        &BindGroupStore,
        &RenderTargetSettings,
    ) -> Result<T, ShaderError>,
) {
    let stale = world
        .get_resource::<T>()
        .is_some_and(|res| built_for(&res) != PipelineTarget::of(settings));
    let buildable = world.get_resource::<GpuDevice>().is_some()
        && world.get_resource::<BindGroupStore>().is_some()
        && world.get_resource::<ShaderVariantCache>().is_some();
    if !stale || !buildable {
        return;
    }
    // Out of the world, the stale set can go before its replacement is
    // built, so the two never hold memory at once: on a software rasterizer
    // a full material set is about a gigabyte.
    let Some(res) = world.remove_resource::<T>() else {
        return;
    };
    let rebuilt = {
        let (Some(gpu), Some(bind_groups), Some(shaders)) = (
            world.get_resource::<GpuDevice>(),
            world.get_resource::<BindGroupStore>(),
            world.get_resource::<ShaderVariantCache>(),
        ) else {
            unreachable!("removing the stale pipelines leaves the other resources");
        };
        rebuild(res, &gpu, shaders.library(), &bind_groups, settings)
    };
    let rebuilt = rebuilt.unwrap_or_else(|error| {
        panic!("material pipelines rejected baked shader packages: {error}")
    });
    world.insert_resource(rebuilt);
}
