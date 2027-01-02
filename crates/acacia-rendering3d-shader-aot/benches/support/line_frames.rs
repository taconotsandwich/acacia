//! Lines and trails as the CPU prepares them for a frame: rebuilding what
//! changed and handing it to the GPU. The line frame cases count the
//! instructions of one such frame.

use std::sync::Arc;

use acacia_app::{App, FrameExecution, Time};
use acacia_core::Vector3;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_ecs::{Entity, WorldTransform3D};
use acacia_gpu::GpuDevice;
use acacia_line::{LinePlugin, LineRenderer, TrailRenderer};
use acacia_render3d::Camera3D;
use acacia_shader::{ShaderLibrary, ShaderVariantCache};
use glam::Vec3;

/// The points of each line, and of each trail when the frames start.
const POINTS: usize = 64;
const FRAME_SECONDS: f32 = 1.0 / 60.0;
/// How far each trail moves in a frame: past its point spacing, so every
/// frame records a point.
const TRAIL_STEP: Vec3 = Vec3::new(0.12, 0.0, 0.0);
const CAMERA_STEP: Vec3 = Vec3::new(0.01, 0.0, 0.0);
/// Frames before the counted one, so that the buffers it writes exist.
const WARM_FRAMES: usize = 3;

/// One camera looking at `lines` lines and `trails` moving trails.
pub struct LineScene {
    app: App,
    gpu: GpuDevice,
    camera: Entity,
    trails: Vec<Entity>,
}

impl LineScene {
    pub fn new(gpu: &GpuDevice, shaders: Arc<ShaderLibrary>, lines: usize, trails: usize) -> Self {
        let mut app = App::new();
        // Time moves only by the frame steps, never by the wall clock.
        app.add_resource(acacia_app::engine::TimeState::new().into_time());
        app.add_resource(gpu.clone());
        app.add_resource(ShaderVariantCache::new(shaders));
        app.add_plugin(LinePlugin);
        app.world.register_component::<WorldTransform3D>("WorldTransform3D");
        app.world.register_component::<Camera3D>("Camera3D");
        let camera = app.world.spawn();
        app.world.add_component(camera, Camera3D::default());
        app.world.add_component(camera, WorldTransform3D::default());
        for index in 0..lines {
            let mut line = LineRenderer::default()
                .with_start_width(0.05)
                .unwrap()
                .with_end_width(0.05)
                .unwrap();
            let points: Vec<Vector3> = (0..POINTS).map(|point| wave(index, point).to_script()).collect();
            line.set_positions(&points).unwrap();
            let entity = app.world.spawn();
            app.world.add_component(entity, line);
        }
        let trails = (lines..lines + trails)
            .map(|index| {
                let mut trail = TrailRenderer::default()
                    .with_start_width(0.05)
                    .unwrap()
                    .with_end_width(0.0)
                    .unwrap();
                let start = wave(index, 0);
                for point in 0..POINTS {
                    acacia_line::engine::record_trail_position(
                        &mut trail,
                        start + TRAIL_STEP * point as f32,
                        point as f32 * FRAME_SECONDS,
                    );
                }
                let entity = app.world.spawn();
                app.world.add_component(entity, trail);
                app.world.add_component(
                    entity,
                    acacia_ecs::Transform3D::identity()
                        .with_local_position((start + TRAIL_STEP * (POINTS - 1) as f32).to_script())
                        .to_world(),
                );
                entity
            })
            .collect();
        acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>())
            .advance_seconds_before_schedule(POINTS as f32 * FRAME_SECONDS);
        let mut scene = Self {
            app,
            gpu: gpu.clone(),
            camera,
            trails,
        };
        for _ in 0..WARM_FRAMES {
            scene.step(true);
            scene.frame();
            scene.finish();
        }
        scene
    }

    /// Move to the next frame: a frame's time on, every trail a step on and,
    /// when `camera_moves`, the camera a little to the side.
    pub fn step(&mut self, camera_moves: bool) {
        acacia_app::engine::TimeState::of_mut(&mut self.app.world.resource_mut::<Time>())
            .advance_seconds_before_schedule(FRAME_SECONDS);
        for &trail in &self.trails {
            let mut wt = self.app.world.get_component_mut::<WorldTransform3D>(trail).unwrap();
            *wt = acacia_ecs::engine::world_transform_3d(
                wt.position().to_glam() + TRAIL_STEP,
                wt.rotation().to_glam(),
                wt.scale().to_glam(),
            );
        }
        if camera_moves {
            let mut wt = self
                .app
                .world
                .get_component_mut::<WorldTransform3D>(self.camera)
                .unwrap();
            *wt = acacia_ecs::engine::world_transform_3d(
                wt.position().to_glam() + CAMERA_STEP,
                wt.rotation().to_glam(),
                wt.scale().to_glam(),
            );
        }
    }

    pub fn frame(&mut self) {
        self.app.run_frame(FrameExecution::UpdateAndRender);
    }

    /// Wait for the GPU to finish the frame, as a presented frame would.
    pub fn finish(&self) {
        self.gpu.poll_wait().expect("line frame completes");
    }
}

/// Point `point` of line `index`: a wave along x, each line on its own row
/// in front of the camera.
fn wave(index: usize, point: usize) -> Vec3 {
    let (row, along) = (index as f32, point as f32);
    Vec3::new(0.25 * along - 8.0, 0.01 * row + 0.2 * (0.4 * along + row).sin(), 20.0)
}
