#nullable enable

using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation;

/// <summary>What animation tasks keep on their graph's blackboard, and how a game reads it.</summary>
public static class AnimationTaskBlackboard
{
    private static readonly BlackboardKey<AnimationTaskState> StateKey = new("acacia.animation.tasks");

    /// <summary>Make <paramref name="target"/> mean <paramref name="entity"/> for tasks on this blackboard.</summary>
    public static void BindAnimatorTarget(this Blackboard blackboard, AnimatorTarget target, Entity entity)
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
        blackboard.Tasks().Playbacks.TryGetValue(key, out KeyedPlayback? state) ? state.Read() : PlaybackResult.Unknown;

    /// <summary>The latest failure an animation task reported on this blackboard.</summary>
    public static AnimationTaskFailure? LastAnimationFailure(this Blackboard blackboard) =>
        blackboard.Tasks().LastFailure;

    internal static AnimationTaskState Tasks(this Blackboard blackboard)
    {
        if (!blackboard.TryGet(StateKey, out AnimationTaskState state))
        {
            state = new AnimationTaskState();
            blackboard.Set(StateKey, state);
        }

        return state;
    }
}
