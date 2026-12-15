#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation2D;

internal static class SpriteTasks
{
    internal static bool TryResolve(
        BehaviorTaskContext context,
        AnimatorTarget target,
        string task,
        out Animator2D animator)
    {
        animator = null!;
        if (!AnimationTasks.TryResolveTarget(context, target, task, out EntityRef entity))
            return false;
        if (ComponentRegistry.TryGet<Animator2D>(entity.Inner, out Animator2D? found))
        {
            animator = found!;
            return true;
        }

        AnimationTasks.Fail(context, task, AnimationTaskFailureKind.MissingAnimator, "The target has no Animator2D.");
        return false;
    }
}

internal sealed class SpriteTaskPlayback(Animator2D animator, SpritePlayback playback, PlaybackOwner owner) : TaskPlayback
{
    // With the animator still there, what a sprite playback lost is its clip.
    internal override AnimationTaskFailureKind LostKind =>
        ComponentRegistry.TryGet<Animator2D>(animator.Entity.Inner, out _)
            ? AnimationTaskFailureKind.MissingAsset
            : AnimationTaskFailureKind.PlaybackEnded;

    internal override PlaybackResult Result => playback.Result;

    internal override void Stop(PlaybackStop stop) => playback.Stop();

    internal override void Release()
    {
        if (owner == PlaybackOwner.None)
            playback.Release();
        else
            animator.ReleaseOwner(owner);
    }
}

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
        [BehaviorTaskClaim("sprite-animator", HeldWhile = nameof(Completion), HeldValue = nameof(AnimationTaskCompletion.WhenFinished))]
        AnimatorTarget Target = default,
        [BehaviorTaskClaim(AnimationTasks.PlaybackKeyClaim, ZeroIsFree = true, HeldWhile = nameof(Completion), HeldValue = nameof(AnimationTaskCompletion.WhenFinished))]
        PlaybackKey Playback = default,
        float Speed = 1f,
        SpriteReplacement Replacement = SpriteReplacement.Interrupt,
        AnimationTaskCompletion Completion = AnimationTaskCompletion.WhenFinished);

    protected override LayerStatus Tick(BehaviorTaskContext context) =>
        _run?.Tick(context) ?? Start(context);

    protected override void Exit(BehaviorTaskContext context, ExitCause cause) =>
        _run?.Exit(PlaybackStop.Immediate);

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

/// <summary>Observes that a sprite animator finished its clip on this frame.</summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Observes that a sprite animator just finished.")]
public sealed class ObserveSpriteFinishedTask : BehaviorTask<ObserveSpriteFinishedTask.Config>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation2d.observe-finished";

    /// <param name="Target">The animator to observe.</param>
    /// <param name="Mode">What to do while the signal is absent.</param>
    public readonly record struct Config(
        AnimatorTarget Target = default,
        AnimationObservation Mode = AnimationObservation.Check);

    protected override LayerStatus Tick(BehaviorTaskContext context)
    {
        Config config = Configuration;
        return SpriteTasks.TryResolve(context, config.Target, Id, out Animator2D animator)
            ? AnimationTasks.Observe(animator.JustFinished, config.Mode)
            : LayerStatus.Failure;
    }
}

/// <summary>Observes that a sprite animator shows a given frame.</summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Observes that a sprite animator shows a frame.")]
public sealed class ObserveSpriteFrameTask : BehaviorTask<ObserveSpriteFrameTask.Config>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation2d.observe-frame";

    /// <param name="Frame">The frame index to look for.</param>
    /// <param name="Target">The animator to observe.</param>
    /// <param name="Mode">What to do while the signal is absent.</param>
    public readonly record struct Config(
        int Frame,
        AnimatorTarget Target = default,
        AnimationObservation Mode = AnimationObservation.Check);

    protected override LayerStatus Tick(BehaviorTaskContext context)
    {
        Config config = Configuration;
        return SpriteTasks.TryResolve(context, config.Target, Id, out Animator2D animator)
            ? AnimationTasks.Observe(animator.CurrentFrame == config.Frame, config.Mode)
            : LayerStatus.Failure;
    }
}
