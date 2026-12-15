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
public sealed class QueuePoseStateTask : BehaviorTask<QueuePoseStateTask.Config>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation3d.queue-state";

    private TaskPlaybackRun? _run;

    /// <param name="Playback">The key holding the state to follow.</param>
    /// <param name="Channel">The playback channel's node in the graph.</param>
    /// <param name="State">The state to queue.</param>
    /// <param name="FadeSeconds">The blend into the follow-on. Zero cuts.</param>
    /// <param name="Curve">The blend's shape.</param>
    /// <param name="EarlyFadeSeconds">How long before the clip ends the follow-on starts.</param>
    /// <param name="Sync">Where the follow-on's clips start.</param>
    /// <param name="Completion">How long the task stays running.</param>
    /// <param name="OnExit">How the follow-on leaves when the task ends first.</param>
    /// <param name="Graph">The graph whose channels and states the editor offers; the task never reads it.</param>
    public readonly record struct Config(
        [BehaviorTaskClaim(
            AnimationTasks.PlaybackKeyClaim,
            ZeroIsFree = true,
            HeldWhile = nameof(Completion),
            HeldValue = nameof(AnimationTaskCompletion.WhenFinished)
        )]
            PlaybackKey Playback,
        [BehaviorTaskChoices(PoseTaskChoices.Domain, PoseTaskChoices.Channels, nameof(Graph))] AnimationNodeId Channel,
        [BehaviorTaskChoices(
            PoseTaskChoices.Domain,
            PoseTaskChoices.States,
            nameof(Graph),
            FilterFrom = nameof(Channel)
        )]
            AnimationStateIndex State,
        float FadeSeconds = 0f,
        Ease Curve = default,
        float EarlyFadeSeconds = 0f,
        AnimationSync Sync = AnimationSync.None,
        AnimationTaskCompletion Completion = AnimationTaskCompletion.WhenFinished,
        PlaybackStop OnExit = PlaybackStop.BlendOut,
        AssetRef<AnimationGraphAsset> Graph = default
    );

    protected override LayerStatus Tick(BehaviorTaskContext context) => _run?.Tick(context) ?? Start(context);

    protected override void Exit(BehaviorTaskContext context, ExitCause cause) => _run?.Exit(Configuration.OnExit);

    private LayerStatus Start(BehaviorTaskContext context)
    {
        Config config = Configuration;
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
