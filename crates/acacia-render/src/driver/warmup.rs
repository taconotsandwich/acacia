use super::*;

pub(super) fn install_output_context(world: &mut World, output: &RenderOutputDescriptor) {
    world.insert_resource(CurrentRenderCamera {
        entity: output.camera_entity,
        is_main: output.is_main_camera,
        target_texture: output.target_texture,
        kind: output.kind,
        culling_mask: output.culling_mask.value(),
    });
    match output.view {
        Some(view) => {
            let view = if output.capture {
                view.cropped_to_output(output.upscale)
            } else {
                view
            };
            world.insert_resource(view);
        }
        None => {
            if world
                .get_resource::<CurrentRenderView>()
                .is_some_and(|view| view.space == RenderViewSpace::World3D)
            {
                world.remove_resource::<CurrentRenderView>();
            }
        }
    }

    world.insert_resource(CurrentRenderCameraOutput {
        clear_mode: output.clear_mode,
        clears_color: output.color_clear.is_some(),
        clears_depth: output.clear_depth,
        draws_sky: output.draws_sky,
        environment_effects: output.environment_effects,
        pre_exposure: output.pre_exposure,
        capture: output.capture,
        motion_vectors: false,
        jitters: false,
    });
    let camera_overrides = output
        .camera_entity
        .and_then(|entity| world.query_one::<&crate::CameraRenderOverrides, acacia_ecs::Active, ()>(entity))
        .map(|overrides| overrides.get().clone())
        .unwrap_or_default();
    world.insert_resource(crate::camera_overrides::CurrentCameraRenderOverrides(camera_overrides));
}

fn restore<T: acacia_ecs::Resource>(world: &mut World, previous: Option<T>) {
    world.remove_resource::<T>();
    if let Some(previous) = previous {
        world.insert_resource(previous);
    }
}

pub fn warm_output_pipeline(
    world: &mut World,
    output: &RenderOutputDescriptor,
) -> Result<(), crate::PipelineWarmupError> {
    let camera = world.remove_resource::<CurrentRenderCamera>();
    let view = world.remove_resource::<CurrentRenderView>();
    let current_output = world.remove_resource::<CurrentRenderCameraOutput>();
    let camera_overrides = world.remove_resource::<crate::camera_overrides::CurrentCameraRenderOverrides>();
    let zones = world.remove_resource::<crate::CurrentRenderZones>();
    let history = world.remove_resource::<crate::CurrentViewHistory>();
    let multiview = world.remove_resource::<crate::MultiviewSupport>();
    let view_count = world
        .get_resource::<GpuDevice>()
        .filter(|gpu| gpu.supports_multiview())
        .map_or(0, |gpu| gpu.max_multiview_view_count());
    world.insert_resource(crate::MultiviewSupport(view_count));
    install_output_context(world, output);
    crate::zones::set_output_zones(world, output.zone_query.clone(), output.zone_anchor);
    let pipeline = resolve_output_pipeline(world, output.renderer, output.kind);
    let reads_motion = pipeline.reads_motion(world);
    let jitters = pipeline.jitters(world);
    {
        let mut context = world.resource_mut::<CurrentRenderCameraOutput>();
        context.motion_vectors = reads_motion;
        context.jitters = jitters;
    }
    let result = pipeline.warm(world);
    restore(world, camera);
    restore(world, view);
    restore(world, current_output);
    restore(world, camera_overrides);
    restore(world, zones);
    restore(world, history);
    restore(world, multiview);
    result
}
