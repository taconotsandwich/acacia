namespace Acacia.Engine.Particles3D;

/// <summary>
/// A 3D particle system finished: its emission ended (or it was stopped
/// gracefully) and its last particle died.
/// </summary>
public readonly struct ParticleSystemFinishedEvent3D
{
    /// <summary>The node of the system that finished, if it still exists.</summary>
    public Node? Emitter { get; }

    /// <summary>Create a finished event.</summary>
    public ParticleSystemFinishedEvent3D(Node? emitter) => Emitter = emitter;
}
