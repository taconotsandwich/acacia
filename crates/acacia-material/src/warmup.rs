use crate::material::{AlphaMode, MaterialPassMask, MaterialPipelineKind, MaterialStore};
use crate::pbr::{PbrPass, PbrPipelineRes, PbrVariantKey};
use acacia_core::Entity;
use acacia_ecs::{IncludeInactive, IntoSystem, Resource, System, World};
use acacia_gpu::GpuDevice;
use acacia_render::feature::RenderingPath;
use acacia_render3d::{
    BillboardRenderer, MaterialId, MeshFilter3D, MeshRenderer3D, StaticInstanceBatches,
};
use std::time::Duration;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;
#[cfg(target_arch = "wasm32")]
use web_time::Instant;

#[derive(Clone, Copy, Default)]
pub struct ScenePipelineWarmup {
    pub elapsed: Duration,
    pub pipelines_created: u64,
}
impl Resource for ScenePipelineWarmup {}

#[derive(Clone, Copy)]
pub(crate) enum WarmPass {
    Builtin { transparent: bool },
    Pbr(PbrPass),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Usage {
    pub material: MaterialId,
    pub crossfade: bool,
    pub instances: bool,
}

pub(crate) fn usages(world: &World, store: &MaterialStore) -> Vec<Usage> {
    let mut uses = Vec::new();
    world.query_each::<(Entity, &MeshRenderer3D, Option<&MeshFilter3D>), IncludeInactive, ()>(
        |(_, (_, renderer, filter))| {
            let crossfade = filter.is_some_and(|filter| {
                let mesh = filter.mesh.get().or_else(|| {
                    world
                        .get_resource::<acacia_loader::AssetServer>()
                        .and_then(|server| server.get_handle::<acacia_mesh::Mesh>(filter.mesh.id()))
                        .and_then(|handle| handle.get())
                });
                !filter.lod_meshes.is_empty() || mesh.is_some_and(|mesh| !mesh.lods.is_empty())
            });
            uses.push(Usage {
                material: renderer.material,
                crossfade,
                instances: false,
            });
        },
    );
    world.query_each::<&BillboardRenderer, IncludeInactive, ()>(|(_, renderer)| {
        uses.push(Usage {
            material: renderer.material,
            crossfade: false,
            instances: false,
        });
    });
    if let Some(batches) = world.get_resource::<StaticInstanceBatches>() {
        uses.extend(batches.batches().map(|batch| Usage {
            material: batch.material,
            crossfade: false,
            instances: true,
        }));
    }
    // A material set may be loaded before its entities are instantiated.
    for (id, _) in store.iter() {
        if !uses.iter().any(|usage| usage.material == id) {
            uses.push(Usage {
                material: id,
                crossfade: false,
                instances: false,
            });
        }
    }
    uses
}

pub(crate) fn warm_pass(world: &World, pass: WarmPass, path: RenderingPath) -> Result<(), String> {
    let Some(store) = world.get_resource::<MaterialStore>() else {
        return Ok(());
    };
    for usage in usages(world, &store) {
        let Some(material) = store.material(usage.material) else {
            continue;
        };
        let info = material.pass_info();
        let blended = matches!(info.alpha_mode, AlphaMode::Blend);
        let crossfades = [false, true]
            .into_iter()
            .filter(|crossfade| !*crossfade || usage.crossfade && !usage.instances);
        match pass {
            WarmPass::Pbr(pass) if info.pipeline == MaterialPipelineKind::Pbr => {
                let selected = match pass {
                    PbrPass::GBuffer => {
                        path == RenderingPath::Deferred
                            && info.passes.contains(MaterialPassMask::GBUFFER)
                    }
                    PbrPass::ForwardOpaque => {
                        info.passes.contains(MaterialPassMask::FORWARD_PBR)
                            || path != RenderingPath::Deferred
                                && info.passes.contains(MaterialPassMask::GBUFFER)
                    }
                    PbrPass::ForwardTransmissive => {
                        info.passes.contains(MaterialPassMask::FORWARD_TRANSMISSIVE)
                    }
                    PbrPass::Transparent => blended,
                    PbrPass::DepthNormal => !blended,
                };
                if !selected {
                    continue;
                }
                if let Some(pipelines) = world.get_resource::<PbrPipelineRes>() {
                    for crossfade in crossfades {
                        pipelines
                            .lookup(PbrVariantKey {
                                pass,
                                crossfade,
                                double_sided: material.double_sided(),
                                instances: usage.instances,
                            })
                            .map_err(|error| error.to_string())?;
                    }
                }
            }
            WarmPass::Builtin { transparent } if transparent == blended => {
                for crossfade in crossfades {
                    match info.pipeline {
                        MaterialPipelineKind::Unlit => {
                            if let Some(pipelines) = world.get_resource::<crate::UnlitPipelineRes>()
                            {
                                if usage.instances {
                                    pipelines
                                        .static_pipeline_for(
                                            info.alpha_mode,
                                            material.double_sided(),
                                        )
                                        .map_err(|error| error.to_string())?;
                                } else {
                                    pipelines
                                        .pipeline_for(info.alpha_mode, material.double_sided())
                                        .map_err(|error| error.to_string())?;
                                    if !blended
                                        && !material.double_sided()
                                        && world
                                            .get_resource::<crate::GpuDrivenUnlitConfig>()
                                            .is_some_and(|config| config.enabled)
                                    {
                                        pipelines
                                            .gpu_driven_pipeline()
                                            .map_err(|error| error.to_string())?;
                                        if world
                                            .get_resource::<crate::draw::BindlessDraw>()
                                            .is_some_and(|draw| draw.enabled)
                                        {
                                            pipelines
                                                .bindless_pipeline()
                                                .map_err(|error| error.to_string())?;
                                        }
                                    }
                                }
                            }
                        }
                        MaterialPipelineKind::Lit => {
                            if let Some(pipelines) = world.get_resource::<crate::LitPipelineRes>() {
                                if usage.instances {
                                    pipelines
                                        .static_pipeline_for(info.alpha_mode)
                                        .map_err(|error| error.to_string())?;
                                } else {
                                    pipelines
                                        .pipeline_for_with_crossfade(info.alpha_mode, crossfade)
                                        .map_err(|error| error.to_string())?;
                                    if !blended
                                        && world
                                            .get_resource::<crate::GpuDrivenLitConfig>()
                                            .is_some_and(|config| config.enabled)
                                    {
                                        pipelines
                                            .bindless_pipeline()
                                            .map_err(|error| error.to_string())?;
                                    }
                                }
                            }
                        }
                        MaterialPipelineKind::Stylized => {
                            if let Some(pipelines) =
                                world.get_resource::<crate::StylizedPipelineRes>()
                            {
                                pipelines
                                    .pipeline_for_with_crossfade(info.alpha_mode, crossfade)
                                    .map_err(|error| error.to_string())?;
                            }
                        }
                        MaterialPipelineKind::Pbr => {}
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

pub fn warm_scene(world: &mut World) -> Result<(), String> {
    if world.get_resource::<GpuDevice>().is_none() {
        return Ok(());
    }
    #[cfg(feature = "profiler-tracy")]
    let _span = acacia_profiler::tracy::scope("scene pipeline warm-up");
    let start = Instant::now();
    let before = world.resource::<GpuDevice>().pipeline_cache().statistics();
    let mut synchronize = crate::systems::sync_referenced_material_assets.into_system();
    synchronize.initialize(world);
    synchronize.run(world);
    synchronize.flush_commands(world);
    let cache = world.resource::<GpuDevice>().pipeline_cache();
    cache.warmup(|| {
        let environment = world
            .get_resource::<acacia_render3d::EnvironmentPasses>()
            .map(|passes| passes.0.clone());
        if let Some(environment) = environment {
            environment.prepare_frame(world)?;
        }
        crate::skybox_load::load_skybox_cubemap(world);
        crate::retarget::retarget_material_pipelines(world);
        crate::project_material::prepare_authored_material_gpu(world);
        warm_loaded(world)
    })?;
    let after = world.resource::<GpuDevice>().pipeline_cache().statistics();
    world.insert_resource(ScenePipelineWarmup {
        elapsed: start.elapsed(),
        pipelines_created: after.render_builds + after.compute_builds
            - before.render_builds
            - before.compute_builds,
    });
    Ok(())
}

fn warm_loaded(world: &mut World) -> Result<(), String> {
    for output in crate::systems::warm_outputs(world) {
        acacia_render::driver::warm_output_pipeline(world, &output)?;
    }
    Ok(())
}
