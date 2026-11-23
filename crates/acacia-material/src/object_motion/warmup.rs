use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct NeededMotionVariants {
    pub deformed: [bool; 2],
    pub rigid: [bool; 2],
}

impl NeededMotionVariants {
    pub(super) fn entries(self) -> [(MotionDrawMode, bool, bool); 4] {
        [
            (MotionDrawMode::Deformed, false, self.deformed[0]),
            (MotionDrawMode::Deformed, true, self.deformed[1]),
            (MotionDrawMode::Rigid, false, self.rigid[0]),
            (MotionDrawMode::Rigid, true, self.rigid[1]),
        ]
    }
}

pub(super) fn needed_variants(world: &World, store: &crate::MaterialStore) -> NeededMotionVariants {
    let mut needed = NeededMotionVariants::default();
    for usage in crate::warmup::usages(world, store) {
        let Some(material) = store.material(usage.material) else {
            continue;
        };
        let info = material.pass_info();
        if matches!(info.alpha_mode, acacia_core::AlphaMode::Blend) {
            continue;
        }
        let side = usize::from(material.double_sided());
        needed.rigid[side] = true;
    }
    world.query_each::<(
        &acacia_render3d::MeshRenderer,
        &acacia_render3d::SkinnedMeshRenderer,
    ), acacia_ecs::IncludeInactive, ()>(|(_, (renderer, _))| {
        if !acacia_core::engine::shadow_casting_mode_draws_in_scene(renderer.shadow_casting_mode()) {
            return;
        }
        let Some(material) = store.material(renderer.material()) else {
            return;
        };
        let info = material.pass_info();
        if matches!(info.alpha_mode, acacia_core::AlphaMode::Blend) {
            return;
        }
        let side = usize::from(material.double_sided());
        needed.deformed[side] = true;
    });
    needed
}

pub(super) fn warm(world: &World) -> Result<(), acacia_render::PipelineWarmupError> {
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
        built = ObjectMotionGpu::new(&gpu, &shaders, &groups, &unlit)?;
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
        requests = motion.create_pipelines(key)?;
        &requests
    };
    for (mode, double_sided, needed) in needed_variants(world, &store).entries() {
        if needed {
            pipelines.request(mode, double_sided).resolve(&gpu)?;
        }
    }
    Ok(())
}
