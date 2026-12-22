using Acacia.Engine.Particles;

namespace Acacia.Engine.Particles3D;

/// <summary>
/// A <see cref="ParticleSystem3D"/> that simulates its particles on the CPU
/// (the <c>acacia-vfx</c> <c>CpuParticleSystem3D</c> component).
/// </summary>
/// <remarks>
/// Its live particles can be read and written with <see cref="Particles(Span{Particle3D})"/>
/// and <see cref="SetParticles"/>, collide with physics colliders and report
/// death and collision events.
/// </remarks>
public sealed class CpuParticleSystem3D : ParticleSystem3D
{
    internal CpuParticleSystem3D(Entity entity)
        : base(entity, ParticleSystemNative.Cpu, nameof(CpuParticleSystem3D)) { }

    /// <summary>The CPU particle system on <paramref name="entity"/>.</summary>
    /// <exception cref="InvalidOperationException">The entity has no <see cref="CpuParticleSystem3D"/>.</exception>
    public static new CpuParticleSystem3D Of(Entity entity) =>
        ComponentRegistry.TryGet<CpuParticleSystem3D>(entity, out var system)
            ? system!
            : throw new InvalidOperationException("Entity does not have a CpuParticleSystem3D component.");

    /// <inheritdoc/>
    public override ParticleBackend Backend => ParticleBackend.Cpu;

    // -- Particle access -----------------------------------------------------

    /// <summary>
    /// Copy live particles, in world space, into <paramref name="destination"/>:
    /// as many as fit.
    /// </summary>
    /// <returns>
    /// The live particle count. When it exceeds the destination's length,
    /// only the first particles were copied.
    /// </returns>
    public int Particles(Span<Particle3D> destination) =>
        Native.GetParticles(destination, static (in FfiParticle particle) => Particle3D.FromFfi(in particle));

    /// <summary>
    /// Clear <paramref name="destination"/> and fill it with every live
    /// particle, in world space.
    /// </summary>
    /// <returns>The live particle count, the list's new length.</returns>
    public int Particles(List<Particle3D> destination) =>
        Native.GetParticles(destination, static (in FfiParticle particle) => Particle3D.FromFfi(in particle));

    /// <summary>Replace the live particles with <paramref name="particles"/> (world space).</summary>
    /// <returns>
    /// How many the system kept: the first <see cref="ParticleSystem3D.MaxParticles"/>
    /// of them (the effect's cap when that is <c>0</c>), and none before the
    /// effect has loaded.
    /// </returns>
    /// <remarks>
    /// Particles that stay alive keep their random seeds, so per-particle
    /// random values do not change.
    /// </remarks>
    public int SetParticles(ReadOnlySpan<Particle3D> particles) =>
        Native.SetParticles(particles, static (in Particle3D particle) => particle.ToFfi());
}
