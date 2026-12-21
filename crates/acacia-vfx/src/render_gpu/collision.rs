use acacia_ecs::world::World;
use acacia_gpu::{GpuDevice, GpuError};
use acacia_render::engine::RhiRenderGraph;
use bytemuck::{Pod, Zeroable};

use crate::compiled::CompiledEffect;
use crate::events::CollisionMode;

use super::compute::{EmitterFrame, FrameCamera, GpuEmitterId};
use super::encode::workgroups;
use super::slot::{GpuEmitterSlot, bind_group, buffer_entry, view_entry};
use super::state::GpuParticleState;
use super::upload::FrameUpload;

// ---------------------------------------------------------------------------
// Depth-buffer collision
// ---------------------------------------------------------------------------

/// The scene depth the collision kernel reads: NDC depth in an `R32Float`
/// texture, written by the deferred pipeline's depth copy.
pub(super) const DEPTH_LINEAR: &str = "depth_linear";

/// One emitter's collision uniform (`CollisionStep` in
/// `particle_collision.wgsl`, 208 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct GpuCollisionStep {
    pub view_projection: [[f32; 4]; 4],
    pub inverse_view_projection: [[f32; 4]; 4],
    /// Camera world position; `w` = seconds simulated this frame.
    pub camera: [f32; 4],
    /// Emitter world position; `w` = 1 for particles stored in its frame.
    pub emitter_position: [f32; 4],
    pub emitter_rotation: [f32; 4],
    /// Bounce, dampen, lifetime loss.
    pub response: [f32; 4],
    /// Capacity, 1 to respond, 1 to record collision events.
    pub flags: [u32; 4],
}

const _: () = assert!(std::mem::size_of::<GpuCollisionStep>() == 208);

/// An emitter's depth collision state.
pub(crate) struct CollisionSlot {
    pub(super) uniform: FrameUpload,
    /// Whether the collision pass runs for the emitter this frame (it
    /// stepped, and a camera exists).
    pub(super) active: bool,
}

/// The collision uniform of an emitter whose effect collides with the depth
/// buffer, for a frame whose own step simulated `dt` seconds. `None` when
/// the effect does not collide with the depth buffer, or nothing (response,
/// sub-emitters) needs the collisions.
pub(super) fn depth_collision_step(
    effect: &CompiledEffect,
    frame: &EmitterFrame,
    slot: &GpuEmitterSlot,
    dt: f32,
    camera: FrameCamera,
) -> Option<GpuCollisionStep> {
    let collision = &effect.collision;
    let records = effect.fires.collision && slot.events_capacity > 0;
    if collision.mode != CollisionMode::Depth || !(collision.response || records) {
        return None;
    }
    let local = if effect.lifecycle.local { 1.0 } else { 0.0 };
    Some(GpuCollisionStep {
        view_projection: camera.view_projection.to_cols_array_2d(),
        inverse_view_projection: camera.view_projection.inverse().to_cols_array_2d(),
        camera: camera.position.extend(dt).to_array(),
        emitter_position: frame.position.extend(local).to_array(),
        emitter_rotation: frame.rotation.to_array(),
        response: [collision.bounce, collision.dampen, collision.lifetime_loss, 0.0],
        flags: [slot.capacity(), u32::from(collision.response), u32::from(records), 0],
    })
}

/// Upload this frame's collision uniform, or mark the slot's collision pass
/// idle.
pub(super) fn update_collision(
    gpu: &GpuDevice,
    slot: &mut GpuEmitterSlot,
    step: Option<GpuCollisionStep>,
) -> Result<(), GpuError> {
    let Some(step) = step else {
        if let Some(collision) = slot.collision.as_mut() {
            collision.active = false;
        }
        return Ok(());
    };
    if slot.collision.is_none() {
        let uniform = FrameUpload::new(
            gpu,
            "acacia.particles.gpu.collision",
            acacia_rhi::BufferUsages::UNIFORM,
            bytemuck::bytes_of(&step),
        )?;
        slot.collision = Some(CollisionSlot { uniform, active: false });
    }
    let collision = slot.collision.as_mut().expect("created above");
    collision.active = false;
    collision.uniform.upload(gpu, bytemuck::bytes_of(&step))?;
    collision.active = true;
    Ok(())
}

impl GpuParticleState {
    /// Whether any emitter collides with the depth buffer this frame.
    fn has_depth_collisions(&self) -> bool {
        self.slots
            .values()
            .any(|slot| slot.collision.as_ref().is_some_and(|c| c.active))
    }
}

/// Add the depth-collision compute pass to `graph`, when a GPU emitter
/// collides with the depth buffer this frame.
///
/// The pass runs where the particle render feature sits in the pipeline,
/// after the scene depth was written and before the particles draw, so a
/// collision moves the particle the same frame. A pipeline without a scene
/// depth texture runs no collision; that is reported once.
pub(crate) fn add_depth_collision_pass(graph: &mut RhiRenderGraph, world: &World) {
    let Some(state) = world.get_resource::<GpuParticleState>() else {
        return;
    };
    if !state.has_depth_collisions() {
        return;
    }
    if !graph.has_resource(DEPTH_LINEAR) {
        static WARNED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if !WARNED.swap(true, std::sync::atomic::Ordering::Relaxed) {
            tracing::warn!(
                "GPU particle depth collision needs the scene depth (`depth_linear`), which this render pipeline does not produce; particles will not collide"
            );
        }
        return;
    }
    register_depth_collision_pass(graph);
}

pub(super) fn register_depth_collision_pass(graph: &mut RhiRenderGraph) {
    graph.add_compute_pass("vfx_particle_collision", |b| {
        let depth_id = b.read(DEPTH_LINEAR);
        // Particle and event storage belongs to the executor, outside the graph.
        b.set_side_effect();
        b.set_compute_execute_with_world(move |ctx, world, res| {
            let Some(state) = world.get_resource::<GpuParticleState>() else {
                return;
            };
            let Some(depth) = res
                .allocations
                .texture_handle(depth_id)
                .and_then(|handle| res.textures.view(handle).ok())
            else {
                return;
            };
            let mut ids: Vec<&GpuEmitterId> = state.slots.keys().collect();
            ids.sort();
            let pass = ctx.pass();
            for id in ids {
                let slot = &state.slots[id];
                let Some(collision) = slot.collision.as_ref().filter(|c| c.active) else {
                    continue;
                };
                let pool = &slot.main.pool;
                let entries = [
                    buffer_entry(0, &collision.uniform.buffer),
                    buffer_entry(1, &pool.particles),
                    buffer_entry(2, &pool.alive),
                    buffer_entry(3, &pool.indirect),
                    buffer_entry(4, &slot.events),
                    view_entry(5, depth),
                ];
                let bind = bind_group(
                    res.gpu,
                    "acacia.particles.gpu.collision_bg",
                    &state.pipelines.layouts.collision,
                    &entries,
                );
                let bind = match bind {
                    Ok(bind) => bind,
                    Err(error) => {
                        tracing::warn!(%error, "failed to bind a GPU particle collision pass");
                        continue;
                    }
                };
                pass.set_pipeline(&state.pipelines.collision);
                pass.set_bind_group(0, &bind, &[]);
                pass.dispatch_workgroups(workgroups(slot.capacity()), 1, 1);
            }
        });
    });
}
