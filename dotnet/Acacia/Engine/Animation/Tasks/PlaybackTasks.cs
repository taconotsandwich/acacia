#nullable enable

using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation;

/// <summary>Runs until a key's playback ends. Ending the wait never stops the playback.</summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Waits for the playback under a key to end.")]
public sealed class WaitForPlaybackTask : BehaviorTask<WaitForPlaybackTask.Config>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation.wait-for-playback";

    /// <param name="Playback">The key to wait on.</param>
    /// <param name="Until">Which endings satisfy the wait.</param>
    public readonly record struct Config(PlaybackKey Playback, PlaybackWaitCondition Until = PlaybackWaitCondition.Completed);

    protected override LayerStatus Tick(BehaviorTaskContext context)
    {
        Config config = Configuration;
        if (config.Playback.IsNone)
            return AnimationTasks.Fail(context, Id, AnimationTaskFailureKind.InvalidConfiguration, "No key to wait on.");

        KeyedPlayback keyed = context.Blackboard.Tasks().Keyed(config.Playback);
        PlaybackResult result = keyed.Read();
        switch (result)
        {
            case PlaybackResult.Unknown:
                return AnimationTasks.Fail(context, Id, AnimationTaskFailureKind.NoPlayback, $"Key {config.Playback.Value} holds no playback.");
            case PlaybackResult.Active:
                return LayerStatus.Running;
        }

        if (!keyed.HeldByTask)
            keyed.ReleaseCurrent();
        return result == PlaybackResult.Completed || config.Until == PlaybackWaitCondition.Ended
            ? LayerStatus.Success
            : AnimationTasks.Fail(context, Id, AnimationTaskFailureKind.PlaybackEnded, $"The playback ended with {result}.");
    }
}

/// <summary>
/// Stops a key's playback. An empty key already is what this asks for, so it succeeds. A
/// running task holding the playback sees it cancelled, fails, and releases it itself.
/// </summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Stops the playback under a key.")]
public sealed class StopPlaybackTask : BehaviorTask<StopPlaybackTask.Config>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation.stop-playback";

    /// <param name="Playback">The key to stop.</param>
    /// <param name="Stop">How the playback leaves. Sprites have nothing to fade and hold their frame.</param>
    public readonly record struct Config(PlaybackKey Playback, PlaybackStop Stop = PlaybackStop.BlendOut);

    protected override LayerStatus Tick(BehaviorTaskContext context)
    {
        Config config = Configuration;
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
