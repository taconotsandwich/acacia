namespace Acacia.Engine.Particles;

/// <summary>Where a particle system's random sequence comes from.</summary>
public enum ParticleSeedMode : byte
{
    /// <summary>
    /// Use the authored <c>Seed</c> as is: every play replays the same
    /// particles.
    /// </summary>
    Fixed = 0,

    /// <summary>
    /// Draw a fresh seed, derived from the authored one, each time playback
    /// starts from <see cref="ParticleSystemState.Stopped"/> and on a restart
    /// that does not keep its seed, so repeated plays and copies differ.
    /// </summary>
    Random = 1,
}
