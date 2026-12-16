#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation2D;

/// <summary>Plays a sprite clip on an <see cref="Animator2D"/>.</summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Plays a sprite clip on an Animator2D.")]
public sealed class PlaySpriteClipTask : BehaviorTask<PlaySpriteClipTask.Config>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation2d.play-sprite-clip";

    private TaskPlaybackRun? _run;

    /// <param name="Clip">The clip to play.</param>
    /// <param name="Target">The animator to play it on.</param>
    /// <param name="Playback">Where other tasks can find the playback.</param>
    /// <param name="Speed">Playback speed multiplier, which stays on the animator afterwards.</param>
    /// <param name="Replacement">What to do when the animator is already playing.</param>
    /// <param name="Completion">How long the task stays running.</param>
    public readonly record struct Config(
        AssetRef<SpriteAnimationClipAsset> Clip,
        [BehaviorTaskClaim(
            "sprite-animator",
            HeldWhile = nameof(Completion),
            HeldValue = nameof(AnimationTaskCompletion.WhenFinished)
        )]
            AnimatorTarget Target = default,
        [BehaviorTaskClaim(
            AnimationTasks.PlaybackKeyClaim,
            ZeroIsFree = true,
            HeldWhile = nameof(Completion),
            HeldValue = nameof(AnimationTaskCompletion.WhenFinished)
        )]
            PlaybackKey Playback = default,
        float Speed = 1f,
        SpriteReplacement Replacement = SpriteReplacement.Interrupt,
        AnimationTaskCompletion Completion = AnimationTaskCompletion.WhenFinished
    );

    protected override LayerStatus Tick(BehaviorTaskContext context) => _run?.Tick(context) ?? Start(context);

    protected override void Exit(BehaviorTaskContext context, ExitCause cause) => _run?.Exit(PlaybackStop.Immediate);

    private LayerStatus Start(BehaviorTaskContext context)
    {
        Config config = Configuration;
        if (!SpriteTasks.TryResolve(context, config.Target, Id, out Animator2D animator))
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
