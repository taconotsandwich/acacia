#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>Provides data for the <see cref="BehaviorRunner.OnTaskExit"/> event.</summary>
/// <remarks>
/// Every task that started receives exactly one exit. Exits are notifications: an exception thrown
/// by a handler is rethrown once the operation has finished, and it never stops the teardown.
/// </remarks>
public sealed class TaskExitEventArgs : EventArgs
{
    /// <summary>Initializes a new instance of the <see cref="TaskExitEventArgs"/> class.</summary>
    /// <param name="task">The name of the task leaf.</param>
    /// <param name="execution">The identity of the task activation that ended.</param>
    /// <param name="status">
    /// The status the task reported, or <see cref="LayerStatus.Running"/> when it was ended first.
    /// </param>
    /// <param name="cause">Why the activation ended.</param>
    /// <param name="graphRevision">The revision of the graph the task belonged to.</param>
    public TaskExitEventArgs(
        string task,
        ExecutionId execution,
        LayerStatus status,
        ExitCause cause,
        ulong graphRevision
    )
    {
        BehaviorGuards.RequireName(task, nameof(task));
        BehaviorGuards.RequireLayerStatus(status, nameof(status));
        global::Acacia.Engine.EnumGuards.ThrowIfUndefined(cause, nameof(cause));
        Task = task;
        Execution = execution;
        Status = status;
        Cause = cause;
        GraphRevision = graphRevision;
    }

    /// <summary>Gets the name of the task leaf.</summary>
    public string Task { get; }

    /// <summary>Gets the identity of the task activation that ended.</summary>
    public ExecutionId Execution { get; }

    /// <summary>
    /// Gets the status the task reported, or <see cref="LayerStatus.Running"/> when it was ended first.
    /// </summary>
    public LayerStatus Status { get; }

    /// <summary>Gets why the activation ended.</summary>
    public ExitCause Cause { get; }

    /// <summary>Gets the revision of the graph the task belonged to.</summary>
    public ulong GraphRevision { get; }
}
