namespace Acacia.Engine.Particles;

/// <summary>The playback state of a particle system.</summary>
public enum ParticleSystemState : byte
{
    /// <summary>Emitting and simulating.</summary>
    Playing = 0,

    /// <summary>Frozen; the live particles stay where they are.</summary>
    Paused = 1,

    /// <summary>Idle, with no live particles.</summary>
    Stopped = 2,

    /// <summary>
    /// No longer emitting, while the live particles finish their lifetimes.
    /// The system becomes <see cref="Stopped"/> once the last one dies.
    /// </summary>
    Finishing = 3,
}
