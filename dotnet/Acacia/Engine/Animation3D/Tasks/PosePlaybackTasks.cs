#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation3D;

/// <summary>The index of a state within its playback channel, as <see cref="AnimationPlaybackChannelBuilder.AddState"/> assigned it.</summary>
public readonly record struct AnimationStateIndex(uint Value);

internal static class PoseTasks
{
    internal static bool TryResolve(
        BehaviorTaskContext context,
        AnimatorTarget target,
        string task,
        out Animator3D animator)
    {
        animator = null!;
        if (!AnimationTasks.TryResolveTarget(context, target, task, out EntityRef entity))
            return false;
        if (ComponentRegistry.TryGet<Animator3D>(entity.Inner, out Animator3D? found))
        {
            animator = found!;
            return true;
        }

        AnimationTasks.Fail(context, task, AnimationTaskFailureKind.MissingAnimator, "The target has no Animator3D.");
        return false;
    }

    internal static AnimationState State(AnimationNodeId channel, AnimationStateIndex index)
    {
        if (index.Value > ushort.MaxValue)
            throw new ArgumentOutOfRangeException(nameof(index), index.Value, "No channel has that many states.");
        return new AnimationState(channel, (ushort)index.Value, string.Empty);
    }
}

internal sealed class PoseTaskPlayback(Animator3D animator, AnimationPlayback playback, PlaybackOwner owner) : TaskPlayback
{
    internal override PlaybackResult Result => playback.Result;

    internal override void Stop(PlaybackStop stop) => playback.Stop(stop);

    internal override void Release()
    {
        if (owner == PlaybackOwner.None)
            playback.Release();
        else
            animator.ReleaseOwner(owner);
    }

    /// <summary>Queue a state after this one. It takes this playback's owner, so one release ends both.</summary>
    internal PoseTaskPlayback Then(AnimationState state, AnimationFade fade, float earlyFade, AnimationSync sync) =>
        new(animator, playback.Then(state, fade, earlyFade, sync), owner);
}

/// <summary>Plays a montage on an <see cref="Animator3D"/>, in the slot the montage names.</summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Plays a montage on an Animator3D.")]
public sealed class PlayMontageTask : BehaviorTask<PlayMontageTask.Config>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation3d.play-montage";

    private AssetHandle<MontageAsset>? _asset;
    private TaskPlaybackRun? _run;

    /// <param name="Montage">The montage to play.</param>
    /// <param name="Target">The animator to play it on.</param>
    /// <param name="Playback">Where other tasks can find the playback.</param>
    /// <param name="Speed">Playback speed multiplier; negative plays backwards.</param>
    /// <param name="Replacement">What happens to a montage already holding the slot.</param>
    /// <param name="Completion">How long the task stays running.</param>
    /// <param name="OnExit">How the montage leaves when the task ends first.</param>
    public readonly record struct Config(
        [BehaviorTaskClaim("montage", With = new[] { nameof(Target) }, HeldWhile = nameof(Completion), HeldValue = nameof(AnimationTaskCompletion.WhenFinished))]
        AssetRef<MontageAsset> Montage,
        AnimatorTarget Target = default,
        [BehaviorTaskClaim(AnimationTasks.PlaybackKeyClaim, ZeroIsFree = true, HeldWhile = nameof(Completion), HeldValue = nameof(AnimationTaskCompletion.WhenFinished))]
        PlaybackKey Playback = default,
        float Speed = 1f,
        SlotReplacement Replacement = SlotReplacement.BlendOut,
        AnimationTaskCompletion Completion = AnimationTaskCompletion.WhenFinished,
        PlaybackStop OnExit = PlaybackStop.BlendOut);

    protected override LayerStatus Tick(BehaviorTaskContext context)
    {
        if (_run != null)
            return _run.Tick(context);

        _asset ??= Assets.Load(Configuration.Montage);
        if (_asset.HasFailed)
            return AnimationTasks.Fail(context, Id, AnimationTaskFailureKind.MissingAsset, $"Montage '{Configuration.Montage}' did not load.");
        return _asset.IsLoaded ? Start(context, _asset) : LayerStatus.Running;
    }

    protected override void Exit(BehaviorTaskContext context, ExitCause cause)
    {
        _run?.Exit(Configuration.OnExit);
        // The animator keeps what it plays; this only gives up the task's own reference.
        _asset?.Dispose();
    }

    private LayerStatus Start(BehaviorTaskContext context, AssetHandle<MontageAsset> asset)
    {
        Config config = Configuration;
        if (!PoseTasks.TryResolve(context, config.Target, Id, out Animator3D animator))
            return LayerStatus.Failure;
        var run = new TaskPlaybackRun(context, Id, config.Playback, config.Completion);
        if (!run.TryClaim(context, out PlaybackOwner owner))
            return LayerStatus.Failure;
        try
        {
            AnimationPlayback playback = animator.PlayMontage(asset, config.Replacement, config.Speed, owner, config.OnExit);
            _run = run;
            return run.Begin(context, new PoseTaskPlayback(animator, playback, owner));
        }
        catch (Exception exception) when (AnimationTasks.IsRefusal(exception))
        {
            return AnimationTasks.Refused(context, Id, exception);
        }
    }
}

/// <summary>Asks a playback channel to show a state.</summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Plays a pose state on an Animator3D.")]
public sealed class PlayPoseStateTask : BehaviorTask<PlayPoseStateTask.Config>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation3d.play-state";

    private TaskPlaybackRun? _run;

    /// <param name="Channel">The playback channel's node in the graph.</param>
    /// <param name="State">The state within that channel.</param>
    /// <param name="Target">The animator to play it on.</param>
    /// <param name="Playback">Where other tasks can find the playback.</param>
    /// <param name="FadeSeconds">The blend from the pose shown. Zero cuts.</param>
    /// <param name="Curve">The blend's shape.</param>
    /// <param name="Restart">What happens when the state already shows.</param>
    /// <param name="Sync">Where the state's clips start.</param>
    /// <param name="Completion">How long the task stays running.</param>
    /// <param name="OnExit">How the state leaves when the task ends first.</param>
    /// <param name="Graph">The graph whose channels and states the editor offers; the task never reads it.</param>
    public readonly record struct Config(
        [BehaviorTaskChoices(PoseTaskChoices.Domain, PoseTaskChoices.Channels, nameof(Graph))]
        [BehaviorTaskClaim("pose-channel", With = new[] { nameof(Target) }, HeldWhile = nameof(Completion), HeldValue = nameof(AnimationTaskCompletion.WhenFinished))]
        AnimationNodeId Channel,
        [BehaviorTaskChoices(PoseTaskChoices.Domain, PoseTaskChoices.States, nameof(Graph), FilterFrom = nameof(Channel))]
        AnimationStateIndex State,
        AnimatorTarget Target = default,
        [BehaviorTaskClaim(AnimationTasks.PlaybackKeyClaim, ZeroIsFree = true, HeldWhile = nameof(Completion), HeldValue = nameof(AnimationTaskCompletion.WhenFinished))]
        PlaybackKey Playback = default,
        float FadeSeconds = 0f,
        AnimationBlendCurve Curve = AnimationBlendCurve.Linear,
        AnimationRestart Restart = AnimationRestart.Restart,
        AnimationSync Sync = AnimationSync.None,
        AnimationTaskCompletion Completion = AnimationTaskCompletion.WhenFinished,
        PlaybackStop OnExit = PlaybackStop.BlendOut,
        AssetRef<AnimationGraphAsset> Graph = default);

    protected override LayerStatus Tick(BehaviorTaskContext context) =>
        _run?.Tick(context) ?? Start(context);

    protected override void Exit(BehaviorTaskContext context, ExitCause cause) =>
        _run?.Exit(Configuration.OnExit);

    private LayerStatus Start(BehaviorTaskContext context)
    {
        Config config = Configuration;
        if (!PoseTasks.TryResolve(context, config.Target, Id, out Animator3D animator))
            return LayerStatus.Failure;
        var run = new TaskPlaybackRun(context, Id, config.Playback, config.Completion);
        if (!run.TryClaim(context, out PlaybackOwner owner))
            return LayerStatus.Failure;
        try
        {
            AnimationPlayback playback = animator.Play(
                PoseTasks.State(config.Channel, config.State),
                new AnimationFade(config.FadeSeconds, config.Curve),
                config.Restart,
                config.Sync,
                owner);
            _run = run;
            return run.Begin(context, new PoseTaskPlayback(animator, playback, owner));
        }
        catch (Exception exception) when (AnimationTasks.IsRefusal(exception))
        {
            return AnimationTasks.Refused(context, Id, exception);
        }
    }
}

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
        [BehaviorTaskClaim(AnimationTasks.PlaybackKeyClaim, ZeroIsFree = true, HeldWhile = nameof(Completion), HeldValue = nameof(AnimationTaskCompletion.WhenFinished))]
        PlaybackKey Playback,
        [BehaviorTaskChoices(PoseTaskChoices.Domain, PoseTaskChoices.Channels, nameof(Graph))]
        AnimationNodeId Channel,
        [BehaviorTaskChoices(PoseTaskChoices.Domain, PoseTaskChoices.States, nameof(Graph), FilterFrom = nameof(Channel))]
        AnimationStateIndex State,
        float FadeSeconds = 0f,
        AnimationBlendCurve Curve = AnimationBlendCurve.Linear,
        float EarlyFadeSeconds = 0f,
        AnimationSync Sync = AnimationSync.None,
        AnimationTaskCompletion Completion = AnimationTaskCompletion.WhenFinished,
        PlaybackStop OnExit = PlaybackStop.BlendOut,
        AssetRef<AnimationGraphAsset> Graph = default);

    protected override LayerStatus Tick(BehaviorTaskContext context) =>
        _run?.Tick(context) ?? Start(context);

    protected override void Exit(BehaviorTaskContext context, ExitCause cause) =>
        _run?.Exit(Configuration.OnExit);

    private LayerStatus Start(BehaviorTaskContext context)
    {
        Config config = Configuration;
        if (config.Playback.IsNone)
            return AnimationTasks.Fail(context, Id, AnimationTaskFailureKind.InvalidConfiguration, "No key to queue on.");

        KeyedPlayback keyed = context.Blackboard.Tasks().Keyed(config.Playback);
        if (keyed.HeldByTask)
            return AnimationTasks.Fail(context, Id, AnimationTaskFailureKind.PlaybackHeldByTask, "A running task holds this key's playback.");
        if (keyed.Current is null)
            return AnimationTasks.Fail(context, Id, AnimationTaskFailureKind.NoPlayback, $"Key {config.Playback.Value} holds nothing to follow.");
        if (keyed.Current is not PoseTaskPlayback predecessor)
            return AnimationTasks.Fail(context, Id, AnimationTaskFailureKind.IncompatiblePlayback, $"Key {config.Playback.Value} does not hold a pose state.");

        try
        {
            PoseTaskPlayback follower = predecessor.Then(
                PoseTasks.State(config.Channel, config.State),
                new AnimationFade(config.FadeSeconds, config.Curve),
                config.EarlyFadeSeconds,
                config.Sync);
            _run = new TaskPlaybackRun(context, Id, config.Playback, config.Completion);
            return _run.Begin(context, follower);
        }
        catch (Exception exception) when (AnimationTasks.IsRefusal(exception))
        {
            return AnimationTasks.Refused(context, Id, exception);
        }
    }
}
