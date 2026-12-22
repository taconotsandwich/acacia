#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>What a typed task can see while one of its hooks runs.</summary>
public readonly struct BehaviorTaskContext
{
    internal BehaviorTaskContext(Entity owner, ExecutionId execution, float deltaTime, Blackboard blackboard)
    {
        Owner = owner;
        Execution = execution;
        DeltaTime = deltaTime;
        Blackboard = blackboard;
    }

    /// <summary>Gets the entity that owns the behavior graph.</summary>
    public Entity Owner { get; }

    /// <summary>Gets the identifier of this activation. Feedback posted for it reaches this activation only.</summary>
    public ExecutionId Execution { get; }

    /// <summary>
    /// Gets the evaluation's time step; zero in <see cref="BehaviorTask.Exit"/> and
    /// <see cref="BehaviorTask.Feedback"/>.
    /// </summary>
    public float DeltaTime { get; }

    /// <summary>Gets the owner's blackboard, which outlives any one activation.</summary>
    public Blackboard Blackboard { get; }
}
