using System.Buffers;
using Acacia.Engine.Particles;

namespace Acacia.Engine.Particles2D;

/// <summary>
/// A <see cref="ParticleSystem2D"/> that simulates its particles on the CPU
/// (the <c>acacia-vfx</c> <c>CpuParticleSystem2D</c> component).
/// </summary>
/// <remarks>
/// Its live particles can be read and written with <see cref="GetParticles"/>
/// and <see cref="SetParticles"/>, collide with physics colliders and report
/// death and collision events.
/// </remarks>
public sealed class CpuParticleSystem2D : ParticleSystem2D
{
    internal CpuParticleSystem2D(EntityRef entity)
        : base(entity, ParticleSystemNative.Cpu2D, nameof(CpuParticleSystem2D))
    {
    }

    /// <summary>The CPU particle system on <paramref name="entity"/>.</summary>
    /// <exception cref="InvalidOperationException">The entity has no <see cref="CpuParticleSystem2D"/>.</exception>
    public static new CpuParticleSystem2D Of(EntityRef entity) =>
        ComponentRegistry.TryGet<CpuParticleSystem2D>(entity.Inner, out var system)
            ? system!
            : throw new InvalidOperationException("Entity does not have a CpuParticleSystem2D component.");

    /// <inheritdoc/>
    public override ParticleBackend Backend => ParticleBackend.Cpu;

    // -- Particle access -----------------------------------------------------

    /// <summary>Copy live particles, in world space, into <paramref name="destination"/>.</summary>
    /// <returns>
    /// How many were copied: the smaller of <see cref="ParticleSystem2D.ParticleCount"/> and the
    /// destination's length.
    /// </returns>
    public int GetParticles(Span<Particle2D> destination)
    {
        FfiParticle[] buffer = ArrayPool<FfiParticle>.Shared.Rent(destination.Length);
        try
        {
            int copied = Native.GetParticles(buffer.AsSpan(0, destination.Length));
            for (int i = 0; i < copied; i++)
                destination[i] = Particle2D.FromFfi(buffer[i]);
            return copied;
        }
        finally
        {
            ArrayPool<FfiParticle>.Shared.Return(buffer);
        }
    }

    /// <summary>Replace the live particles with <paramref name="particles"/> (world space).</summary>
    /// <returns>
    /// How many the system kept: the first <see cref="ParticleSystem2D.MaxParticles"/>
    /// of them (the effect's cap when that is <c>0</c>), and none before the
    /// effect has loaded.
    /// </returns>
    /// <remarks>
    /// Particles that stay alive keep their random seeds, so per-particle
    /// random values do not change.
    /// </remarks>
    public int SetParticles(ReadOnlySpan<Particle2D> particles)
    {
        FfiParticle[] buffer = ArrayPool<FfiParticle>.Shared.Rent(particles.Length);
        try
        {
            for (int i = 0; i < particles.Length; i++)
                buffer[i] = particles[i].ToFfi();
            return Native.SetParticles(buffer.AsSpan(0, particles.Length));
        }
        finally
        {
            ArrayPool<FfiParticle>.Shared.Return(buffer);
        }
    }
}
