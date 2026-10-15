using Acacia.Engine.Particles;

namespace Acacia.Engine.Particles2D;

/// <summary>
/// A <see cref="ParticleSystem2D"/> that simulates its particles on the GPU
/// (the <c>acacia-vfx</c> <c>GpuParticleSystem2D</c> component).
/// </summary>
/// <remarks>
/// Compute shaders run its particles: scripts cannot read or write them, they
/// report no death or collision events, and they do not collide.
/// </remarks>
public sealed class GpuParticleSystem2D : ParticleSystem2D
{
    internal GpuParticleSystem2D(EntityRef entity)
        : base(entity, ParticleSystemNative.Gpu2D, nameof(GpuParticleSystem2D))
    {
    }

    /// <summary>The GPU particle system on <paramref name="entity"/>.</summary>
    /// <exception cref="InvalidOperationException">The entity has no <see cref="GpuParticleSystem2D"/>.</exception>
    public static new GpuParticleSystem2D Of(EntityRef entity) =>
        ComponentRegistry.TryGet<GpuParticleSystem2D>(entity.Inner, out var system)
            ? system!
            : throw new InvalidOperationException("Entity does not have a GpuParticleSystem2D component.");

    /// <inheritdoc/>
    public override ParticleBackend Backend => ParticleBackend.Gpu;
}
