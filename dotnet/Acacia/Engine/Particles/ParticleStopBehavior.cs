namespace Acacia.Engine.Particles;

/// <summary>What happens to the live particles when a particle system stops.</summary>
public enum ParticleStopBehavior : byte
{
    /// <summary>Stop emitting and let the live particles finish their lifetimes.</summary>
    StopEmitting = 0,

    /// <summary>Stop emitting and remove every live particle at once.</summary>
    StopEmittingAndClear = 1,
}
