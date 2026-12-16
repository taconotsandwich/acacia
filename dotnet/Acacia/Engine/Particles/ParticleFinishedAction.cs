namespace Acacia.Engine.Particles;

/// <summary>
/// What happens to a particle system's node once the system finishes: its
/// emission ended (or it was stopped with
/// <see cref="ParticleStopBehavior.StopEmitting"/>) and its last particle died.
/// </summary>
public enum ParticleFinishedAction : byte
{
    /// <summary>Nothing; the system stays on its node, stopped.</summary>
    None = 0,

    /// <summary>Deactivate the system's node and its subtree.</summary>
    Disable = 1,

    /// <summary>Destroy the system's node and its subtree.</summary>
    Destroy = 2,
}
