namespace Acacia.Engine.Particles;

/// <summary>
/// Where a particle system simulates its particles; the component type decides
/// it (<c>ParticleSystem3D.Backend</c>, <c>ParticleSystem2D.Backend</c>).
/// </summary>
public enum ParticleBackend : byte
{
    /// <summary>
    /// The CPU simulates the particles (<c>CpuParticleSystem3D</c>,
    /// <c>CpuParticleSystem2D</c>). Only CPU particles can be read and written
    /// (<c>GetParticles</c>/<c>SetParticles</c>) and collide with physics
    /// colliders.
    /// </summary>
    Cpu = 0,

    /// <summary>
    /// Compute shaders simulate the particles (<c>GpuParticleSystem3D</c>,
    /// <c>GpuParticleSystem2D</c>). Only GPU particles collide with the scene
    /// depth buffer (3D only).
    /// </summary>
    Gpu = 1,
}
