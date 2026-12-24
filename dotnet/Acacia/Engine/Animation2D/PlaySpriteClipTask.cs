#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation2D;

/// <summary>Plays a sprite clip on a <see cref="SpriteAnimator"/>.</summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Plays a sprite clip on a SpriteAnimator.")]
public sealed class PlaySpriteClipTask : BehaviorTask<PlaySpriteClipTaskConfig>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation2d.play-sprite-clip";

    private TaskPlaybackRun? _run;

    protected override LayerStatus Tick(BehaviorTaskContext context) => _run?.Tick(context) ?? Start(context);

    protected override void Exit(BehaviorTaskContext context, ExitCause cause) => _run?.Exit(PlaybackStop.Immediate);

    private LayerStatus Start(BehaviorTaskContext context)
    {
        PlaySpriteClipTaskConfig config = Configuration;
        if (!SpriteTasks.TryResolve(context, config.Target, Id, out SpriteAnimator animator))
            return LayerStatus.Failure;
        var run = new TaskPlaybackRun(context, Id, config.Playback, config.Completion);
        if (!run.TryClaim(context, out PlaybackOwner owner))
            return LayerStatus.Failure;
        try
        {
            SpritePlayback playback = animator.Play(config.Clip, config.Replacement, config.Speed, owner);
            _run = run;
            return run.Begin(context, new SpriteTaskPlayback(animator, playback, owner));
        }
        catch (Exception exception) when (AnimationTasks.IsRefusal(exception))
        {
            return AnimationTasks.Refused(context, Id, exception);
        }
    }
}
