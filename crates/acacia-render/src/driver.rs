use acacia_core::Entity;
use acacia_ecs::World;
use acacia_gpu::{
    BindGroupStore, BufferPool, BufferStore, GpuDevice, PipelineCache, RenderTexture,
    RenderTextureRegistry, SamplerCache, TextureHandle, TexturePool, TextureStore,
};

use crate::camera::{
    scene_referred_scale, CameraClearMode, CameraViewport, CurrentRenderCamera,
    CurrentRenderCameraOutput, CurrentRenderView, RenderViewSpace,
};
use crate::frame_target::FrameTarget;
use crate::graph::RenderGraph;
use crate::pipeline::RenderPipeline;
use crate::target_settings::RenderTargetSettings;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RenderOutputDescriptor {
    pub camera_entity: Option<Entity>,
    pub is_main_camera: bool,
    pub viewport: CameraViewport,
    pub clear_mode: CameraClearMode,
    pub color_clear: Option<acacia_gpu::api::Color>,
    pub clear_depth: bool,
    pub draws_skybox: bool,
    /// Multiplier applied to scene-referred luminance before tone mapping.
    /// Cameras without photometric exposure use `1.0`.
    pub exposure_multiplier: f32,
    pub target_texture: Option<u64>,
    pub view: Option<CurrentRenderView>,
}

impl Default for RenderOutputDescriptor {
    fn default() -> Self {
        Self {
            camera_entity: None,
            is_main_camera: true,
            viewport: CameraViewport::FULL,
            clear_mode: CameraClearMode::SolidColor,
            color_clear: Some(acacia_gpu::api::Color::BLACK),
            clear_depth: true,
            draws_skybox: false,
            exposure_multiplier: 1.0,
            target_texture: None,
            view: None,
        }
    }
}

pub struct RenderPipelineFrame<'a> {
    graph: &'a mut RenderGraph,
    frame_target: &'a FrameTarget,
    target_settings: &'a RenderTargetSettings,
}

impl RenderPipelineFrame<'_> {
    pub fn render_output(&mut self, world: &mut World, output: RenderOutputDescriptor) {
        let Some((output_texture, output_width, output_height)) =
            resolve_output_target(world, self.frame_target, output.target_texture)
        else {
            return;
        };

        world.insert_resource(CurrentRenderCamera {
            entity: output.camera_entity,
            is_main: output.is_main_camera,
            target_texture: output.target_texture,
        });
        match output.view {
            Some(view) => world.insert_resource(view),
            None => {
                if world
                    .get_resource::<CurrentRenderView>()
                    .is_some_and(|view| view.space == RenderViewSpace::World3D)
                {
                    world.remove_resource::<CurrentRenderView>();
                }
            }
        }

        self.graph.clear();
        let viewport = output
            .viewport
            .pixel_rect(output_width.max(1), output_height.max(1));
        configure_graph_extents(self.graph, viewport, self.target_settings);
        self.graph
            .set_sample_count(self.target_settings.sample_count());
        let color_clear = if viewport_covers_target(viewport, output_width, output_height) {
            output.color_clear
        } else {
            None
        };
        if let Some(color) = color_clear {
            self.graph
                .set_clear_color(scene_referred_clear(color, output.exposure_multiplier));
        } else {
            self.graph.set_color_load();
        }
        self.graph.set_depth_clear(output.clear_depth);
        self.graph
            .import_texture(self.frame_target.output_resource(), output_texture);
        world.insert_resource(CurrentRenderCameraOutput {
            clear_mode: output.clear_mode,
            clears_color: color_clear.is_some(),
            clears_depth: output.clear_depth,
            draws_skybox: output.draws_skybox,
            exposure_multiplier: output.exposure_multiplier,
        });

        let multiview_view_count = world
            .get_resource::<GpuDevice>()
            .filter(|gpu| gpu.supports_multiview())
            .map(|gpu| gpu.max_multiview_view_count())
            .unwrap_or(0);
        world.insert_resource(crate::MultiviewSupport(multiview_view_count));

        let pipeline = world.resource::<RenderPipeline>();
        pipeline.build_graph(self.graph, world);
        drop(pipeline);
        self.graph.set_output(self.frame_target.output_resource());
        execute_graph(self.graph, world);
    }
}

fn configure_graph_extents(
    graph: &mut RenderGraph,
    viewport: crate::camera::CameraViewportPixels,
    target_settings: &RenderTargetSettings,
) {
    graph.set_native_output_rect(viewport.x, viewport.y, viewport.width, viewport.height);
    let (render_width, render_height) =
        target_settings.scaled_extent(viewport.width, viewport.height);
    graph.set_viewport_rect(viewport.x, viewport.y, render_width, render_height);
}

pub fn drive_render_pipeline(
    world: &mut World,
    render: impl FnOnce(&mut World, &mut RenderPipelineFrame<'_>),
) {
    if world.get_resource::<GpuDevice>().is_none()
        || world.get_resource::<RenderGraph>().is_none()
        || world.get_resource::<RenderPipeline>().is_none()
    {
        return;
    }
    let Some(frame_target) = world
        .get_resource::<FrameTarget>()
        .map(|target| target.clone())
    else {
        return;
    };
    let target_settings = world
        .get_resource::<RenderTargetSettings>()
        .map(|settings| *settings)
        .unwrap_or_default();

    if let Err(errors) = world.resource::<RenderPipeline>().validate() {
        for error in errors {
            tracing::error!("render pipeline validation failed: {error}");
        }
        return;
    }

    let mut graph = world.remove_resource::<RenderGraph>().unwrap();
    {
        let mut frame = RenderPipelineFrame {
            graph: &mut graph,
            frame_target: &frame_target,
            target_settings: &target_settings,
        };
        render(world, &mut frame);
    }
    world.insert_resource(graph);
}

pub fn render_pipeline_system(world: &mut World) {
    drive_render_pipeline(world, |world, frame| {
        frame.render_output(world, RenderOutputDescriptor::default());
    });
}

pub fn viewport_covers_target(
    viewport: crate::camera::CameraViewportPixels,
    target_width: u32,
    target_height: u32,
) -> bool {
    viewport.x == 0
        && viewport.y == 0
        && viewport.width == target_width.max(1)
        && viewport.height == target_height.max(1)
}

fn scene_referred_clear(
    mut color: acacia_gpu::api::Color,
    exposure_multiplier: f32,
) -> acacia_gpu::api::Color {
    let scale = f64::from(scene_referred_scale(exposure_multiplier));
    color.r *= scale;
    color.g *= scale;
    color.b *= scale;
    color
}

fn resolve_output_target(
    world: &mut World,
    frame_target: &FrameTarget,
    target_texture: Option<u64>,
) -> Option<(TextureHandle, u32, u32)> {
    let Some(handle_bits) = target_texture else {
        return Some((
            frame_target.texture,
            frame_target.width,
            frame_target.height,
        ));
    };

    if world.get_resource::<GpuDevice>().is_none()
        || world.get_resource::<TextureStore>().is_none()
        || world.get_resource::<RenderTextureRegistry>().is_none()
    {
        tracing::error!(
            "camera render target requires GpuDevice, TextureStore, and RenderTextureRegistry"
        );
        return None;
    }

    let gpu = world.remove_resource::<GpuDevice>().unwrap();
    let mut textures = world.remove_resource::<TextureStore>().unwrap();
    let mut render_textures = world.remove_resource::<RenderTextureRegistry>().unwrap();
    let handle: acacia_gpu::Handle<RenderTexture> =
        unsafe { acacia_gpu::Handle::from_bits(handle_bits) };
    let target = render_textures.ensure_gpu_target(handle, &gpu, &mut textures);
    if target.is_none() {
        tracing::error!("camera render target handle {handle_bits} is invalid");
    }
    world.insert_resource(gpu);
    world.insert_resource(textures);
    world.insert_resource(render_textures);
    target.map(|target| (target.color_texture, target.width, target.height))
}

fn execute_graph(graph: &mut RenderGraph, world: &mut World) {
    if world.get_resource::<TextureStore>().is_none()
        || world.get_resource::<BufferStore>().is_none()
        || world.get_resource::<BufferPool>().is_none()
        || world.get_resource::<TexturePool>().is_none()
    {
        return;
    }

    let gpu = world.remove_resource::<GpuDevice>().unwrap();
    let mut pool = world.remove_resource::<TexturePool>().unwrap();
    let mut buffer_pool = world.remove_resource::<BufferPool>().unwrap();
    let mut textures = world.remove_resource::<TextureStore>().unwrap();
    let mut buffers = world.remove_resource::<BufferStore>().unwrap();
    let pipelines = world.remove_resource::<PipelineCache>().unwrap_or_default();
    let bind_groups = world
        .remove_resource::<BindGroupStore>()
        .unwrap_or_default();
    let samplers = world.remove_resource::<SamplerCache>().unwrap_or_default();

    #[cfg(feature = "profiler-gpu")]
    let result = {
        if let Some(mut profiler) = world.remove_resource::<crate::GpuProfiler>() {
            let previous = profiler.resolve(&gpu);
            if !previous.is_empty() {
                if let Some(pending) = world.get_resource_mut::<acacia_app::PendingGpuPassTimings>()
                {
                    pending.0 = previous;
                }
            }
            profiler.begin_frame(0);
            let mut pass_names = Vec::new();
            let result = graph.execute_with_world_profiled(
                &gpu,
                &mut pool,
                &mut buffer_pool,
                &mut textures,
                &mut buffers,
                &pipelines,
                &bind_groups,
                &samplers,
                world,
                Some(profiler.pool()),
                Some(&mut pass_names),
            );
            profiler.record_passes(pass_names);
            world.insert_resource(profiler);
            result
        } else {
            graph.execute_with_world(
                &gpu,
                &mut pool,
                &mut buffer_pool,
                &mut textures,
                &mut buffers,
                &pipelines,
                &bind_groups,
                &samplers,
                world,
            )
        }
    };
    #[cfg(not(feature = "profiler-gpu"))]
    let result = graph.execute_with_world(
        &gpu,
        &mut pool,
        &mut buffer_pool,
        &mut textures,
        &mut buffers,
        &pipelines,
        &bind_groups,
        &samplers,
        world,
    );

    if let Err(error) = result {
        tracing::error!("render graph execution failed: {error}");
    }

    world.insert_resource(gpu);
    world.insert_resource(pool);
    world.insert_resource(buffer_pool);
    world.insert_resource(textures);
    world.insert_resource(buffers);
    world.insert_resource(pipelines);
    world.insert_resource(bind_groups);
    world.insert_resource(samplers);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn driver_noops_without_gpu() {
        let mut world = World::new();
        world.insert_resource(RenderGraph::new(64, 64));
        world.insert_resource(RenderPipeline::new());

        render_pipeline_system(&mut world);

        assert_eq!(world.resource::<RenderGraph>().pass_count(), 0);
    }

    #[test]
    fn full_viewport_covers_target() {
        assert!(viewport_covers_target(
            CameraViewport::FULL.pixel_rect(1920, 1080),
            1920,
            1080,
        ));
    }

    #[test]
    fn partial_viewport_does_not_cover_target() {
        let viewport = CameraViewport {
            x: 0.25,
            y: 0.0,
            width: 0.5,
            height: 1.0,
        }
        .pixel_rect(1920, 1080);
        assert!(!viewport_covers_target(viewport, 1920, 1080));
    }

    #[test]
    fn half_render_scale_sets_scaled_graph_extent_and_native_output_rect() {
        let mut graph = RenderGraph::new(1, 1);
        let viewport = CameraViewport::FULL.pixel_rect(1920, 1080);
        let settings = RenderTargetSettings {
            render_scale: 0.5,
            ..Default::default()
        };

        configure_graph_extents(&mut graph, viewport, &settings);

        assert_eq!(graph.viewport_rect(), (0, 0, 960, 540));
        assert_eq!(graph.native_output_rect(), (0, 0, 1920, 1080));
    }

    #[test]
    fn unit_render_scale_leaves_both_graph_extents_native() {
        let mut graph = RenderGraph::new(1, 1);
        let viewport = CameraViewport::FULL.pixel_rect(1920, 1080);

        configure_graph_extents(&mut graph, viewport, &RenderTargetSettings::default());

        assert_eq!(graph.viewport_rect(), (0, 0, 1920, 1080));
        assert_eq!(graph.native_output_rect(), (0, 0, 1920, 1080));
    }

    #[test]
    fn outdoor_exposure_round_trips_clear_color() {
        let authored = acacia_gpu::api::Color {
            r: 0.05,
            g: 0.55,
            b: 0.65,
            a: 1.0,
        };
        let exposure_multiplier = 2.5431e-5;
        let scene_referred = scene_referred_clear(authored, exposure_multiplier);
        let exposure_multiplier = f64::from(exposure_multiplier);

        assert!((scene_referred.r * exposure_multiplier - authored.r).abs() <= 1e-6);
        assert!((scene_referred.g * exposure_multiplier - authored.g).abs() <= 1e-6);
        assert!((scene_referred.b * exposure_multiplier - authored.b).abs() <= 1e-6);
        assert_eq!(scene_referred.a, 1.0);
    }

    #[test]
    fn neutral_exposure_leaves_clear_color_unchanged() {
        let color = acacia_gpu::api::Color {
            r: 0.05,
            g: 0.55,
            b: 0.65,
            a: 0.75,
        };

        assert_eq!(scene_referred_clear(color, 1.0), color);
    }

    #[test]
    fn unusable_exposure_leaves_clear_color_unchanged() {
        let color = acacia_gpu::api::Color {
            r: 0.05,
            g: 0.55,
            b: 0.65,
            a: 0.75,
        };

        for exposure_multiplier in [0.0, -0.25, f32::NAN] {
            assert_eq!(
                scene_referred_clear(color, exposure_multiplier),
                color,
                "multiplier {exposure_multiplier:?} should leave color unchanged"
            );
        }
    }
}
