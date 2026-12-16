#nullable enable

using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation;

/// <summary>
/// Stops a key's playback. An empty key already is what this asks for, so it succeeds. A
/// running task holding the playback sees it cancelled, fails, and releases it itself.
/// </summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Stops the playback under a key.")]
public sealed class StopPlaybackTask : BehaviorTask<StopPlaybackTaskConfig>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation.stop-playback";

    protected override LayerStatus Tick(BehaviorTaskContext context)
    {
        StopPlaybackTaskConfig config = Configuration;
        if (config.Playback.IsNone)
            return AnimationTasks.Fail(context, Id, AnimationTaskFailureKind.InvalidConfiguration, "No key to stop.");

        KeyedPlayback keyed = context.Blackboard.Tasks().Keyed(config.Playback);
        try
        {
            keyed.StopCurrent(config.Stop);
            if (!keyed.HeldByTask)
                keyed.ReleaseCurrent();
        }
        catch (Exception exception) when (AnimationTasks.IsRefusal(exception))
        {
            return AnimationTasks.Refused(context, Id, exception);
        }

        return LayerStatus.Success;
    }
}
