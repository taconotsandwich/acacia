#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation3D;

/// <summary>Asks a playback channel to show a state.</summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Plays a pose state on an Animator3D.")]
public sealed class PlayPoseStateTask : BehaviorTask<PlayPoseStateTaskConfig>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation3d.play-state";

    private TaskPlaybackRun? _run;

    protected override LayerStatus Tick(BehaviorTaskContext context) => _run?.Tick(context) ?? Start(context);

    protected override void Exit(BehaviorTaskContext context, ExitCause cause) => _run?.Exit(Configuration.OnExit);

    private LayerStatus Start(BehaviorTaskContext context)
    {
        PlayPoseStateTaskConfig config = Configuration;
        if (!PoseTasks.TryResolve(context, config.Target, Id, out Animator3D animator))
            return LayerStatus.Failure;
        var run = new TaskPlaybackRun(context, Id, config.Playback, config.Completion);
        if (!run.TryClaim(context, out PlaybackOwner owner))
            return LayerStatus.Failure;
        try
        {
            AnimationPlayback playback = animator.PlayState(
                PoseTasks.State(config.Channel, config.State),
                new AnimationFade(config.FadeSeconds, config.Curve),
                config.Restart,
                config.Sync,
                owner
            );
            _run = run;
            return run.Begin(context, new PoseTaskPlayback(animator, playback, owner));
        }
        catch (Exception exception) when (AnimationTasks.IsRefusal(exception))
        {
            return AnimationTasks.Refused(context, Id, exception);
        }
    }
}
