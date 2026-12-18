namespace Acacia.Engine.Particles2D;

/// <summary>
/// A 2D particle system finished: its emission ended (or it was stopped
/// gracefully) and its last particle died.
/// </summary>
public readonly struct ParticleSystemFinishedEvent2D
{
    /// <summary>The node of the system that finished, if it still exists.</summary>
    public Node? Emitter { get; }

    /// <summary>Create a finished event.</summary>
    public ParticleSystemFinishedEvent2D(Node? emitter) => Emitter = emitter;
}
