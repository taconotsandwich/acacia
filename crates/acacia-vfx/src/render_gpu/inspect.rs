#[cfg(not(target_arch = "wasm32"))]
use acacia_core::Entity;
#[cfg(not(target_arch = "wasm32"))]
use acacia_core::engine::ToScript;
#[cfg(not(target_arch = "wasm32"))]
use acacia_ecs::world::World;
#[cfg(not(target_arch = "wasm32"))]
use acacia_gpu::GpuDevice;
#[cfg(not(target_arch = "wasm32"))]
use glam::Vec3;

#[cfg(not(target_arch = "wasm32"))]
use crate::buffer::ParticleVec;
#[cfg(not(target_arch = "wasm32"))]
use crate::emitter::runtime::ParticleSystemComponent;
#[cfg(not(target_arch = "wasm32"))]
use crate::space::SimVec;

#[cfg(not(target_arch = "wasm32"))]
use super::compute::GpuEmitterId;
#[cfg(not(target_arch = "wasm32"))]
use super::state::GpuParticleState;

// ---------------------------------------------------------------------------
// Blocking particle readback, for the CPU/GPU parity tests
// ---------------------------------------------------------------------------

/// Read one bounded range of `buffer` back, waiting for the device.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn read_back(gpu: &GpuDevice, buffer: &acacia_gpu::api::Buffer, bytes: u64) -> Option<Vec<u8>> {
    pollster::block_on(gpu.read_buffer(buffer, 0..bytes, None)).ok()
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn words(bytes: &[u8]) -> Vec<u32> {
    let (words, _) = bytes.as_chunks::<4>();
    words.iter().map(|word| u32::from_le_bytes(*word)).collect()
}

/// The live particles of `entity`'s `C` pool after the last executed
/// frame, in world space and draw order, read back blocking. `None` while
/// the emitter holds no device slot. Engine tests only: it stalls the device.
#[cfg(not(target_arch = "wasm32"))]
pub fn read_gpu_pool<C: ParticleSystemComponent>(
    world: &World,
    entity: Entity,
) -> Option<Vec<crate::emitter::access::ParticleOf<C::Vec>>> {
    use crate::gpu::program::{GpuParticle, INDIRECT_ARGS_SIZE, PARTICLE_STRIDE};
    let gpu = world.get_resource::<GpuDevice>()?.clone();
    let state = world.get_resource::<GpuParticleState>()?;
    let emitter = world.get_component::<C>(entity)?;
    let core = emitter.core();
    let id = GpuEmitterId {
        entity,
        dimension: C::Vec::DIMENSION,
        instance: core.gpu.instance,
        backend: C::BACKEND,
    };
    let pool = &state.pool_slot(id, None)?.pool;
    let capacity = pool.layout.capacity;
    let indirect = words(&read_back(&gpu, &pool.indirect, INDIRECT_ARGS_SIZE)?);
    let count = indirect.get(1).copied()?.min(capacity);
    let alive = words(&read_back(&gpu, &pool.alive, u64::from(count.max(1)) * 4)?);
    let bytes = read_back(&gpu, &pool.particles, u64::from(capacity) * PARTICLE_STRIDE)?;
    let (chunks, _) = bytes.as_chunks::<{ PARTICLE_STRIDE as usize }>();
    let particles: Vec<GpuParticle> = chunks.iter().map(|chunk| bytemuck::pod_read_unaligned(chunk)).collect();
    let stored = |value: [f32; 3]| C::Vec::from_vec3(Vec3::from(value).to_script());
    let mut out = Vec::with_capacity(count as usize);
    for &slot in alive.iter().take(count as usize) {
        let particle = particles.get(slot as usize)?;
        let mut read = crate::Particle::new(
            core.position_to_world(stored(particle.position)),
            core.vector_to_world(stored(particle.velocity)),
            particle.lifetime,
        );
        read.age = particle.age;
        read.color = glam::Vec4::from(particle.color).to_script();
        read.size = particle.size;
        read.rotation = C::Vec::rotation_from_lanes(particle.rotation);
        read.angular_velocity = C::Vec::spin_from_lanes(particle.angular_velocity);
        read.custom_data = glam::Vec4::from(particle.custom_data).to_script();
        out.push(read);
    }
    Some(out)
}
