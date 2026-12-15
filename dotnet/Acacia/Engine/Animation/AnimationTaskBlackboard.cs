#nullable enable

using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation;

/// <summary>What animation tasks keep on their graph's blackboard, and how a game reads it.</summary>
public static class AnimationTaskBlackboard
{
    private const string StateKey = "acacia.animation.tasks";

    /// <summary>Make <paramref name="target"/> mean <paramref name="entity"/> for tasks on this blackboard.</summary>
    public static void BindAnimatorTarget(this Blackboard blackboard, AnimatorTarget target, EntityRef entity)
    {
        if (target.IsOwner)
            throw new ArgumentException("The default target always means the behavior's owner.", nameof(target));
        blackboard.Tasks().Targets[target] = entity;
    }

    /// <summary>Forget what <paramref name="target"/> means; tasks using it then fail.</summary>
    public static bool UnbindAnimatorTarget(this Blackboard blackboard, AnimatorTarget target) =>
        blackboard.Tasks().Targets.Remove(target);

    /// <summary>
    /// How the key's latest playback stands. The result outlives the playback's release, until
    /// another playback starts under the key.
    /// </summary>
    public static PlaybackResult LastPlaybackResult(this Blackboard blackboard, PlaybackKey key) =>
        blackboard.Tasks().Playbacks.TryGetValue(key, out KeyedPlayback? state)
            ? state.Read()
            : PlaybackResult.Unknown;

    /// <summary>The latest failure an animation task reported on this blackboard.</summary>
    public static AnimationTaskFailure? LastAnimationFailure(this Blackboard blackboard) =>
        blackboard.Tasks().LastFailure;

    internal static AnimationTaskState Tasks(this Blackboard blackboard)
    {
        if (!blackboard.TryGet(StateKey, out AnimationTaskState? state))
        {
            state = new AnimationTaskState();
            blackboard.Set(StateKey, state);
        }

        return state!;
    }
}

internal sealed class AnimationTaskState
{
    internal Dictionary<AnimatorTarget, EntityRef> Targets { get; } = new();

    internal Dictionary<PlaybackKey, KeyedPlayback> Playbacks { get; } = new();

    internal AnimationTaskFailure? LastFailure { get; set; }

    internal KeyedPlayback Keyed(PlaybackKey key)
    {
        if (!Playbacks.TryGetValue(key, out KeyedPlayback? state))
        {
            state = new KeyedPlayback();
            Playbacks[key] = state;
        }

        return state;
    }
}

internal static class AnimationTasks
{
    /// <summary>The group a task's playback key claims in, across every animation domain.</summary>
    internal const string PlaybackKeyClaim = "playback-key";

    // Execution ids are per runner, so two brains on one animator could collide on them. The high
    // bit keeps these apart from owner ids a game picks itself.
    private const ulong OwnerSpace = 1UL << 63;
    private static long s_lastOwner;

    internal static PlaybackOwner NewOwner() =>
        new(OwnerSpace | (ulong)Interlocked.Increment(ref s_lastOwner));

    internal static LayerStatus Fail(
        BehaviorTaskContext context,
        string task,
        AnimationTaskFailureKind kind,
        string message)
    {
        context.Blackboard.Tasks().LastFailure = new AnimationTaskFailure(kind, task, message);
        Debug.LogError($"{task}: {message}");
        return LayerStatus.Failure;
    }

    /// <summary>Whether an exception is an animator refusing a call, as opposed to a bug.</summary>
    internal static bool IsRefusal(Exception exception) =>
        exception is ArgumentException or InvalidOperationException;

    internal static LayerStatus Refused(BehaviorTaskContext context, string task, Exception exception) =>
        Fail(
            context,
            task,
            exception is ArgumentException
                ? AnimationTaskFailureKind.InvalidConfiguration
                : AnimationTaskFailureKind.InvalidTarget,
            exception.Message);

    internal static bool TryResolveTarget(
        BehaviorTaskContext context,
        AnimatorTarget target,
        string task,
        out EntityRef entity)
    {
        entity = context.Owner;
        if (!target.IsOwner && !context.Blackboard.Tasks().Targets.TryGetValue(target, out entity))
        {
            Fail(context, task, AnimationTaskFailureKind.InvalidTarget, $"Animator target {target.Value} is not bound.");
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
