//! Lines and trails as the CPU prepares them for a frame: rebuilding what
//! changed and handing it to the GPU. The line frame cases count the
//! instructions of one such frame.

use std::sync::Arc;

use acacia_app::{App, FrameExecution, Time};
use acacia_ecs::{Entity, GlobalTransform3D};
use acacia_gpu::GpuDevice;
use acacia_line::{LinePlugin, LineRendererData, TrailRendererData};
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
        app.add_resource(Time::new());
        app.add_resource(gpu.clone());
        app.add_resource(ShaderVariantCache::new(shaders));
        app.add_plugin(LinePlugin);
        app.world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        app.world.register_component::<Camera3D>("Camera3D");
        let camera = app.world.spawn();
        app.world.add_component(camera, Camera3D::default());
        app.world.add_component(camera, GlobalTransform3D::default());
        for index in 0..lines {
            let mut line = LineRendererData {
                start_width: 0.05,
                end_width: 0.05,
                ..Default::default()
            };
            let points: Vec<Vec3> = (0..POINTS).map(|point| wave(index, point)).collect();
            line.set_positions(&points);
            let entity = app.world.spawn();
            app.world.add_component(entity, line);
        }
        let trails = (lines..lines + trails)
            .map(|index| {
                let mut trail = TrailRendererData {
                    start_width: 0.05,
                    end_width: 0.0,
                    ..Default::default()
                };
                let start = wave(index, 0);
                for point in 0..POINTS {
                    trail.record_position(start + TRAIL_STEP * point as f32, point as f32 * FRAME_SECONDS);
                }
                let entity = app.world.spawn();
                app.world.add_component(entity, trail);
                app.world.add_component(
                    entity,
                    GlobalTransform3D {
                        position: start + TRAIL_STEP * (POINTS - 1) as f32,
                        ..Default::default()
                    },
                );
                entity
            })
            .collect();
        app.world
            .resource_mut::<Time>()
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
        self.app
            .world
            .resource_mut::<Time>()
            .advance_seconds_before_schedule(FRAME_SECONDS);
        for &trail in &self.trails {
            self.app
                .world
                .get_component_mut::<GlobalTransform3D>(trail)
                .unwrap()
                .position += TRAIL_STEP;
        }
        if camera_moves {
            self.app
                .world
                .get_component_mut::<GlobalTransform3D>(self.camera)
                .unwrap()
                .position += CAMERA_STEP;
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
