use super::*;

pub(super) fn needed_variants(world: &World, store: &crate::MaterialStore) -> [bool; 3] {
    let mut needed = [false; 3];
    for usage in crate::warmup::usages(world, store) {
        let Some(material) = store.material(usage.material) else {
            continue;
        };
        let info = material.pass_info();
        if matches!(info.alpha_mode, crate::AlphaMode::Blend) {
            continue;
        }
        needed[usize::from(material.double_sided())] = true;
        needed[2] |= !material.double_sided()
            && match info.pipeline {
                acacia_core::MaterialPipelineKind::Unlit => world
                    .get_resource::<crate::GpuDrivenUnlitConfig>()
                    .is_some_and(|c| c.enabled),
                acacia_core::MaterialPipelineKind::Lit => world
                    .get_resource::<crate::GpuDrivenLitConfig>()
                    .is_some_and(|c| c.enabled),
                _ => false,
            };
    }
    needed
}

pub(super) fn warm(world: &World) -> Result<(), String> {
    if !writes_motion(world) {
        return Ok(());
    }
    let (Some(gpu), Some(shaders), Some(groups), Some(unlit), Some(store)) = (
        world.get_resource::<GpuDevice>(),
        world.get_resource::<ShaderVariantCache>(),
        world.get_resource::<BindGroupStore>(),
        world.get_resource::<UnlitPipelineRes>(),
        world.get_resource::<crate::MaterialStore>(),
    ) else {
        return Ok(());
    };
    let existing = world.get_resource::<ObjectMotionGpu>();
    let built;
    let motion = if let Some(motion) = existing.as_deref() {
        motion
    } else {
        built = ObjectMotionGpu::new(&gpu, &shaders, &groups, &unlit).map_err(|error| error.to_string())?;
        &built
    };
    let key = PipelineKey::of(PipelineTarget::of(
        &world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default(),
    ));
    let requests;
    let pipelines = if let Some(pipelines) = motion.pipelines.get(&key) {
        pipelines
    } else {
        requests = motion.create_pipelines(key).map_err(|error| error.to_string())?;
        &requests
    };
    let needed = needed_variants(world, &store);
    for (pipeline, needed) in pipelines.iter().zip(needed) {
        if needed {
            pipeline.resolve(&gpu).map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}
