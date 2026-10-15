// ---------------------------------------------------------------------------
// Blocking particle readback, for the CPU/GPU parity tests
// ---------------------------------------------------------------------------

/// Read one bounded range of `buffer` back, waiting for the device.
#[cfg(not(target_arch = "wasm32"))]
fn read_back(gpu: &GpuDevice, buffer: &acacia_gpu::api::Buffer, bytes: u64) -> Option<Vec<u8>> {
    pollster::block_on(gpu.read_buffer(buffer, 0..bytes, None)).ok()
}

#[cfg(not(target_arch = "wasm32"))]
fn words(bytes: &[u8]) -> Vec<u32> {
    let (words, _) = bytes.as_chunks::<4>();
    words.iter().map(|word| u32::from_le_bytes(*word)).collect()
}

/// The live particles of `entity`'s GPU pool after the last executed frame,
/// in world space and draw order, read back blocking. `None` while the
/// emitter holds no device slot. Engine tests only: it stalls the device.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn read_gpu_particles(world: &World, entity: Entity) -> Option<Vec<crate::Particle3D>> {
    use crate::gpu::program::{GpuParticle, INDIRECT_ARGS_SIZE, PARTICLE_STRIDE};
    let gpu = world.get_resource::<GpuDevice>()?.clone();
    let state = world.get_resource::<GpuParticleState>()?;
    let emitter = world.get_component::<ParticleSystem3D>(entity)?;
    let pool = &state.slots.get(&entity)?.main.pool;
    let capacity = pool.layout.capacity;
    let indirect = words(&read_back(&gpu, &pool.indirect, INDIRECT_ARGS_SIZE)?);
    let count = indirect.get(1).copied()?.min(capacity);
    let alive = words(&read_back(&gpu, &pool.alive, u64::from(count.max(1)) * 4)?);
    let bytes = read_back(&gpu, &pool.particles, u64::from(capacity) * PARTICLE_STRIDE)?;
    let (chunks, _) = bytes.as_chunks::<{ PARTICLE_STRIDE as usize }>();
    let particles: Vec<GpuParticle> = chunks
        .iter()
        .map(|chunk| bytemuck::pod_read_unaligned(chunk))
        .collect();
    let mut out = Vec::with_capacity(count as usize);
    for &slot in alive.iter().take(count as usize) {
        let particle = particles.get(slot as usize)?;
        let mut read = crate::Particle3D::new(
            emitter
                .core()
                .position_to_world(Vec3::from(particle.position)),
            emitter
                .core()
                .vector_to_world(Vec3::from(particle.velocity)),
            particle.lifetime,
        );
        read.age = particle.age;
        read.color = glam::Vec4::from(particle.color);
        read.size = particle.size;
        read.rotation = particle.rotation;
        read.angular_velocity = particle.angular_velocity;
        out.push(read);
    }
    Some(out)
}
