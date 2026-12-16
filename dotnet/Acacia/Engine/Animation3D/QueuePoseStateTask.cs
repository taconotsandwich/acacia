#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation3D;

/// <summary>
/// Queues a state to follow the pose state a key holds, on the update its clip ends. The follow-on
/// becomes the key's playback and shares its owner, so one release ends both. The key's playback
/// must have been started with <see cref="AnimationTaskCompletion.WhenStarted"/>.
/// </summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Queues a pose state after the one under a key.")]
public sealed class QueuePoseStateTask : BehaviorTask<QueuePoseStateTaskConfig>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation3d.queue-state";

    private TaskPlaybackRun? _run;

    protected override LayerStatus Tick(BehaviorTaskContext context) => _run?.Tick(context) ?? Start(context);

    protected override void Exit(BehaviorTaskContext context, ExitCause cause) => _run?.Exit(Configuration.OnExit);

    private LayerStatus Start(BehaviorTaskContext context)
    {
        QueuePoseStateTaskConfig config = Configuration;
        if (config.Playback.IsNone)
            return AnimationTasks.Fail(
                context,
                Id,
                AnimationTaskFailureKind.InvalidConfiguration,
                "No key to queue on."
            );

        KeyedPlayback keyed = context.Blackboard.Tasks().Keyed(config.Playback);
        if (keyed.HeldByTask)
            return AnimationTasks.Fail(
                context,
                Id,
                AnimationTaskFailureKind.PlaybackHeldByTask,
                "A running task holds this key's playback."
            );
        if (keyed.Current is null)
            return AnimationTasks.Fail(
                context,
                Id,
                AnimationTaskFailureKind.NoPlayback,
                $"Key {config.Playback.Value} holds nothing to follow."
            );
        if (keyed.Current is not PoseTaskPlayback predecessor)
            return AnimationTasks.Fail(
                context,
                Id,
                AnimationTaskFailureKind.IncompatiblePlayback,
                $"Key {config.Playback.Value} does not hold a pose state."
            );

        try
        {
            PoseTaskPlayback follower = predecessor.Then(
                PoseTasks.State(config.Channel, config.State),
                new AnimationFade(config.FadeSeconds, config.Curve),
                config.EarlyFadeSeconds,
                config.Sync
            );
            _run = new TaskPlaybackRun(context, Id, config.Playback, config.Completion);
            return _run.Begin(context, follower);
        }
        catch (Exception exception) when (AnimationTasks.IsRefusal(exception))
        {
            return AnimationTasks.Refused(context, Id, exception);
        }
    }
}
