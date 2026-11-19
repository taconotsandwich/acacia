#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>What a typed task can see while one of its hooks runs.</summary>
public readonly struct BehaviorTaskContext
{
    internal BehaviorTaskContext(EntityRef owner, ulong execution, float deltaTime, Blackboard blackboard)
    {
        Owner = owner;
        Execution = execution;
        DeltaTime = deltaTime;
        Blackboard = blackboard;
    }

    /// <summary>Gets the entity that owns the behavior graph.</summary>
    public EntityRef Owner { get; }

    /// <summary>Gets the identifier of this activation. Feedback posted for it reaches this activation only.</summary>
    public ulong Execution { get; }

    /// <summary>Gets the evaluation's time step; zero in <see cref="BehaviorTask.Exit"/> and <see cref="BehaviorTask.Feedback"/>.</summary>
    public float DeltaTime { get; }

    /// <summary>Gets the owner's blackboard, which outlives any one activation.</summary>
    public Blackboard Blackboard { get; }
}

/// <summary>
/// A reusable behavior leaf, declared once with <see cref="BehaviorTaskTypeAttribute"/>. Each activation
/// gets a new instance, so instance fields are per-activation state: a re-entered node starts clean.
/// </summary>
public abstract class BehaviorTask
{
    /// <summary>Runs once when the activation starts, before its first <see cref="Tick"/>.</summary>
    protected virtual void Enter(BehaviorTaskContext context)
    {
    }

    /// <summary>Runs on each evaluation that reaches this node while the activation is live.</summary>
    /// <returns>The activation's status; any status other than <see cref="LayerStatus.Running"/> ends it.</returns>
    protected abstract LayerStatus Tick(BehaviorTaskContext context);

    /// <summary>Runs exactly once when the activation ends, however it ends.</summary>
    protected virtual void Exit(BehaviorTaskContext context, ExitCause cause)
    {
    }

    /// <summary>Receives an outcome posted for this activation, at the start of the evaluation that delivers it.</summary>
    protected virtual void Feedback(BehaviorTaskContext context, uint kind, ulong value)
    {
    }

    // The hooks are protected, not protected internal, so an override reads the same in every
    // assembly, including those the engine grants internal access to.
    internal void RunEnter(BehaviorTaskContext context) => Enter(context);

    internal LayerStatus RunTick(BehaviorTaskContext context) => Tick(context);

    internal void RunExit(BehaviorTaskContext context, ExitCause cause) => Exit(context, cause);

    internal void RunFeedback(BehaviorTaskContext context, uint kind, ulong value) => Feedback(context, kind, value);
}

/// <summary>A <see cref="BehaviorTask"/> with typed configuration authored per node.</summary>
/// <typeparam name="TConfig">The configuration, a <c>readonly record struct</c>.</typeparam>
public abstract class BehaviorTask<TConfig> : BehaviorTask
    where TConfig : struct
{
    /// <summary>Gets the configuration authored on the node this activation runs for.</summary>
    protected TConfig Configuration { get; private set; }

    internal void Configure(TConfig config) => Configuration = config;
}

/// <summary>
/// The live instances of one execution's typed tasks, keyed by execution id. The native runtime never
/// reuses an id, so an id not seen before is a new activation and an id that ended cannot come back.
/// </summary>
internal sealed class BehaviorTaskActivations
{
    private readonly List<(ulong Execution, BehaviorTask Task)> _active = new();

    internal LayerStatus Tick(Func<BehaviorTask> factory, BehaviorTaskContext context)
    {
        int index = IndexOf(context.Execution);
        if (index >= 0)
        {
            return _active[index].Task.RunTick(context);
        }

        BehaviorTask task = factory();
        // Live before Enter runs, so an Enter that throws is still followed by its one Exit.
        _active.Add((context.Execution, task));
        task.RunEnter(context);
        return task.RunTick(context);
    }

    internal void Exit(BehaviorTaskContext context, ExitCause cause)
    {
        int index = IndexOf(context.Execution);
        if (index >= 0)
        {
            BehaviorTask task = _active[index].Task;
            _active.RemoveAt(index);
            task.RunExit(context, cause);
        }
    }

    internal void Feedback(BehaviorTaskContext context, uint kind, ulong value)
    {
        int index = IndexOf(context.Execution);
        if (index >= 0)
        {
            _active[index].Task.RunFeedback(context, kind, value);
        }
    }

    /// <summary>Ends what no native exit will report, latest activation first.</summary>
    internal void ExitAll(
        ExitCause cause,
        Func<ulong, BehaviorTaskContext> context,
        Action<Exception> holdFailure)
    {
        while (_active.Count > 0)
        {
            (ulong execution, BehaviorTask task) = _active[^1];
            _active.RemoveAt(_active.Count - 1);
            try
            {
                task.RunExit(context(execution), cause);
            }
            catch (Exception failure)
            {
                holdFailure(failure);
            }
        }
    }

    private int IndexOf(ulong execution)
    {
        for (int index = 0; index < _active.Count; index++)
        {
            if (_active[index].Execution == execution)
            {
                return index;
            }
        }

        return -1;
    }
}
