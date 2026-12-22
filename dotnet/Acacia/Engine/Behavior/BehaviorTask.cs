#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>
/// A reusable behavior leaf, declared once with <see cref="BehaviorTaskTypeAttribute"/>. Each activation
/// gets a new instance, so instance fields are per-activation state: a re-entered node starts clean.
/// </summary>
public abstract class BehaviorTask
{
    /// <summary>Runs once when the activation starts, before its first <see cref="Tick"/>.</summary>
    protected virtual void Enter(BehaviorTaskContext context) { }

    /// <summary>Runs on each evaluation that reaches this node while the activation is live.</summary>
    /// <returns>The activation's status; any status other than <see cref="LayerStatus.Running"/> ends it.</returns>
    protected abstract LayerStatus Tick(BehaviorTaskContext context);

    /// <summary>Runs exactly once when the activation ends, however it ends.</summary>
    protected virtual void Exit(BehaviorTaskContext context, ExitCause cause) { }

    /// <summary>
    /// Receives an outcome posted for this activation, at the start of the evaluation that delivers it.
    /// </summary>
    protected virtual void Feedback(BehaviorTaskContext context, FeedbackKind kind, ulong value) { }

    // The hooks are protected, not protected internal, so an override reads the same in every
    // assembly, including those the engine grants internal access to.
    internal void RunEnter(BehaviorTaskContext context) => Enter(context);

    internal LayerStatus RunTick(BehaviorTaskContext context) => Tick(context);

    internal void RunExit(BehaviorTaskContext context, ExitCause cause) => Exit(context, cause);

    internal void RunFeedback(BehaviorTaskContext context, FeedbackKind kind, ulong value) =>
        Feedback(context, kind, value);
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
