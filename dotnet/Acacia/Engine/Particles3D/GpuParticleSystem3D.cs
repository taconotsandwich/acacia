using Acacia.Engine.Particles;

namespace Acacia.Engine.Particles3D;

/// <summary>
/// A <see cref="ParticleSystem3D"/> that simulates its particles on the GPU
/// (the <c>acacia-vfx</c> <c>GpuParticleSystem3D</c> component).
/// </summary>
/// <remarks>
/// Compute shaders run its particles: scripts cannot read or write them, they
/// report no death or collision events, and they collide with the scene depth
/// buffer instead of physics colliders.
/// </remarks>
public sealed class GpuParticleSystem3D : ParticleSystem3D
{
    internal GpuParticleSystem3D(EntityRef entity)
        : base(entity, ParticleSystemNative.Gpu3D, nameof(GpuParticleSystem3D))
    {
    }

    /// <summary>The GPU particle system on <paramref name="entity"/>.</summary>
    /// <exception cref="InvalidOperationException">The entity has no <see cref="GpuParticleSystem3D"/>.</exception>
    public static new GpuParticleSystem3D Of(EntityRef entity) =>
        ComponentRegistry.TryGet<GpuParticleSystem3D>(entity.Inner, out var system)
            ? system!
            : throw new InvalidOperationException("Entity does not have a GpuParticleSystem3D component.");

    /// <inheritdoc/>
    public override ParticleBackend Backend => ParticleBackend.Gpu;
}
