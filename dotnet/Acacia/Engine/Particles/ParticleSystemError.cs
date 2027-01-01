namespace Acacia.Engine.Particles;

/// <summary>Why a particle system refused a value.</summary>
public enum ParticleSystemError : byte
{
    /// <summary>The simulation speed is negative or not finite.</summary>
    SimulationSpeedOutOfRange = 0,

    /// <summary>The time to simulate is negative or not finite.</summary>
    SecondsOutOfRange = 1,

    /// <summary>The emitter's position or rotation is not finite, or a 3D rotation has no length.</summary>
    PoseOutOfRange = 2,

    /// <summary>A parameter value is not finite.</summary>
    ParameterNotFinite = 3,

    /// <summary>
    /// An emit override is not finite, its lifetime is not above zero or its size is negative.
    /// </summary>
    EmitParamsOutOfRange = 4,

    /// <summary>
    /// A particle holds a value that is not finite, or a negative age, lifetime or size.
    /// </summary>
    ParticleOutOfRange = 5,
}
