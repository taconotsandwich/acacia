#nullable enable

using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation;

internal static class AnimationTasks
{
    /// <summary>The group a task's playback key claims in, across every animation domain.</summary>
    internal const string PlaybackKeyClaim = "playback-key";

    // Execution ids are per runner, so two brains on one animator could collide on them. The high
    // bit keeps these apart from owner ids a game picks itself.
    private const ulong OwnerSpace = 1UL << 63;
    private static long s_lastOwner;

    internal static PlaybackOwner NewOwner() => new(OwnerSpace | (ulong)Interlocked.Increment(ref s_lastOwner));

    internal static LayerStatus Fail(
        BehaviorTaskContext context,
        string task,
        AnimationTaskFailureKind kind,
        string message
    )
    {
        context.Blackboard.Tasks().LastFailure = new AnimationTaskFailure(kind, task, message);
        Debug.LogError($"{task}: {message}");
        return LayerStatus.Failure;
    }

    /// <summary>Whether an exception is an animator refusing a call, as opposed to a bug.</summary>
    internal static bool IsRefusal(Exception exception) => exception is ArgumentException or InvalidOperationException;

    internal static LayerStatus Refused(BehaviorTaskContext context, string task, Exception exception) =>
        Fail(
            context,
            task,
            exception is ArgumentException
                ? AnimationTaskFailureKind.InvalidConfiguration
                : AnimationTaskFailureKind.InvalidTarget,
            exception.Message
        );

    internal static bool TryResolveTarget(
        BehaviorTaskContext context,
        AnimatorTarget target,
        string task,
        out EntityRef entity
    )
    {
        entity = context.Owner;
        if (!target.IsOwner && !context.Blackboard.Tasks().Targets.TryGetValue(target, out entity))
        {
            Fail(
                context,
                task,
                AnimationTaskFailureKind.InvalidTarget,
                $"Animator target {target.Value} is not bound."
            );
            return false;
        }

        if (!entity.IsAlive)
        {
            Fail(context, task, AnimationTaskFailureKind.InvalidTarget, "The animator's entity is gone.");
            return false;
        }

        return true;
    }

    internal static LayerStatus Observe(bool signal, AnimationObservation mode) =>
        signal ? LayerStatus.Success
        : mode == AnimationObservation.Wait ? LayerStatus.Running
        : LayerStatus.Failure;
}
