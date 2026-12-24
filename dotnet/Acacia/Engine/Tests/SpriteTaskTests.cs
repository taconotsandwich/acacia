#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Animation2D;
using Acacia.Engine.Behavior;
using Acacia.Engine.Input;
using Xunit;
using static Acacia.Engine.Behavior.Bt;
using static Acacia.Engine.Tests.AnimationTaskNodes;

namespace Acacia.Engine.Tests;

/// <summary>Sprite tasks on a native animator, ticked under deferred commands as a host ticks them.</summary>
public class SpriteTaskTests
{
    private const uint Key = 1;

    private static bool NativeIsAvailable =>
        NativeFfiFixture.IsAvailable(
            "sprite tasks",
            ["acacia_sprite_animator_play_owned", .. AnimationNativeWorld.Exports]
        );

    private static AssetRef<SpriteAnimationClipAsset> Clip(AnimationNativeWorld world, uint frames = 2) =>
        world.SpriteClip(frames, AnimationTaskBrain.FrameSeconds);

    private static SpriteAnimator Animator(Entity entity, AssetRef<SpriteAnimationClipAsset> clip)
    {
        var animator = new SpriteAnimator(entity);
        animator.Play(clip);
        return animator;
    }

    [Fact]
    public void APlayRunsUntilTheClipCompletes()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        Entity entity = world.Spawn();
        AssetRef<SpriteAnimationClipAsset> clip = Clip(world);
        Animator(entity, clip);
        var brain = new AnimationTaskBrain(world, entity, PlaySprite(clip, Key));

        Assert.Equal(LayerStatus.Running, brain.Frame());
        Assert.Equal(PlaybackResult.Active, brain.LastResult(Key));
        Assert.Equal(LayerStatus.Running, brain.Frame());
        Assert.Equal(LayerStatus.Success, brain.Frame());

        Assert.Equal(PlaybackResult.Completed, brain.LastResult(Key));
        Assert.Null(brain.Failure);
    }

    [Fact]
    public void ACompletedPlayReleasesItsPlaybackButKeepsItsResult()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        Entity entity = world.Spawn();
        AssetRef<SpriteAnimationClipAsset> clip = Clip(world);
        Animator(entity, clip);
        var brain = new AnimationTaskBrain(world, entity, PlaySprite(clip, Key));

        brain.Frame();
        TaskPlayback held = brain.Held(Key);
        brain.Frame();
        Assert.Equal(PlaybackResult.Completed, held.Result);
        brain.Frame();

        Assert.Equal(PlaybackResult.Unknown, held.Result);
        Assert.Equal(PlaybackResult.Completed, brain.LastResult(Key));
    }

    [Fact]
    public void StoppingTheBehaviorStopsAndReleasesThePlayback()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        Entity entity = world.Spawn();
        AssetRef<SpriteAnimationClipAsset> clip = Clip(world, frames: 8);
        SpriteAnimator animator = Animator(entity, clip);
        var brain = new AnimationTaskBrain(world, entity, PlaySprite(clip, Key));
        brain.Frame();
        TaskPlayback held = brain.Held(Key);
        Assert.Equal(PlaybackResult.Active, held.Result);

        brain.Stop();

        Assert.Equal(PlaybackResult.Unknown, held.Result);
        Assert.Equal(PlaybackResult.Cancelled, brain.LastResult(Key));
        int frame = animator.CurrentFrame;
        world.Step(AnimationTaskBrain.FrameSeconds);
        Assert.Equal(frame, animator.CurrentFrame);
    }

    [Fact]
    public void AnInterruptingSiblingStopsAndReleasesThePlayback()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        Entity entity = world.Spawn();
        AssetRef<SpriteAnimationClipAsset> clip = Clip(world, frames: 8);
        SpriteAnimator animator = Animator(entity, clip);
        var brain = new AnimationTaskBrain(
            world,
            entity,
            Parallel(ParallelPolicy.RequireOne, PlaySprite(clip, Key), ObserveFrame(2))
        );
        var causes = new List<ExitCause>();
        brain.Oracle.OnTaskExit += (_, exit) => causes.Add(exit.Cause);

        brain.Frame();
        TaskPlayback held = brain.Held(Key);
        brain.Frame();
        Assert.Equal(LayerStatus.Success, brain.Frame());

        Assert.Contains(ExitCause.Completed, causes);
        Assert.Contains(causes, cause => cause != ExitCause.Completed);
        Assert.Equal(PlaybackResult.Unknown, held.Result);
        Assert.Equal(PlaybackResult.Cancelled, brain.LastResult(Key));
        int frame = animator.CurrentFrame;
        world.Step(AnimationTaskBrain.FrameSeconds);
        Assert.Equal(frame, animator.CurrentFrame);
    }

    [Fact]
    public void AnInterruptingPlayEndsWhatRan()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        Entity entity = world.Spawn();
        AssetRef<SpriteAnimationClipAsset> clip = Clip(world, frames: 8);
        SpriteAnimator animator = Animator(entity, clip);
        SpritePlayback running = animator.Play(clip, SpriteReplacement.Interrupt);
        var brain = new AnimationTaskBrain(world, entity, PlaySprite(clip, Key));

        brain.Frame();

        Assert.Equal(PlaybackResult.Interrupted, running.Result);
        Assert.Equal(PlaybackResult.Active, brain.LastResult(Key));
    }

    [Fact]
    public void ARejectedPlayFailsAndLeavesWhatRan()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        Entity entity = world.Spawn();
        AssetRef<SpriteAnimationClipAsset> clip = Clip(world, frames: 8);
        SpriteAnimator animator = Animator(entity, clip);
        SpritePlayback running = animator.Play(clip, SpriteReplacement.Interrupt);
        var brain = new AnimationTaskBrain(world, entity, PlaySprite(clip, Key, replacement: SpriteReplacement.Reject));

        Assert.Equal(LayerStatus.Running, brain.Frame());
        Assert.Equal(LayerStatus.Failure, brain.Frame());

        Assert.Equal(AnimationTaskFailureKind.PlaybackEnded, brain.Failure);
        Assert.Equal(PlaybackResult.Rejected, brain.LastResult(Key));
        Assert.Equal(PlaybackResult.Active, running.Result);
    }

    [Fact]
    public void AClipThatWillNotLoadFailsAsMissing()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        Entity entity = world.Spawn();
        Animator(entity, Clip(world));
        var brain = new AnimationTaskBrain(
            world,
            entity,
            PlaySprite(world.Unloadable<SpriteAnimationClipAsset>(), Key)
        );

        Assert.Equal(LayerStatus.Failure, brain.RunToEnd());

        Assert.Equal(AnimationTaskFailureKind.MissingAsset, brain.Failure);
        Assert.Equal(PlaySpriteClipTask.Id, brain.Blackboard.LastAnimationFailure()!.Value.Task);
        Assert.Equal(PlaybackResult.TargetLost, brain.LastResult(Key));
    }

    [Fact]
    public void WhenStartedLeavesThePlaybackRunningOnItsOwn()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        Entity entity = world.Spawn();
        AssetRef<SpriteAnimationClipAsset> clip = Clip(world, frames: 8);
        SpriteAnimator animator = Animator(entity, clip);
        var brain = new AnimationTaskBrain(
            world,
            entity,
            PlaySprite(clip, completion: AnimationTaskCompletion.WhenStarted)
        );

        Assert.Equal(LayerStatus.Success, brain.Frame());

        int frame = animator.CurrentFrame;
        world.Step(AnimationTaskBrain.FrameSeconds);
        Assert.Equal(frame + 1, animator.CurrentFrame);
    }

    [Fact]
    public void ObservingTheFinishSeesTheFrameItHappensOn()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        Entity entity = world.Spawn();
        AssetRef<SpriteAnimationClipAsset> clip = Clip(world);
        Animator(entity, clip);

        var check = new AnimationTaskBrain(world, entity, ObserveFinished());
        Assert.Equal(LayerStatus.Failure, check.Frame());

        world.Step(AnimationTaskBrain.FrameSeconds);
        var wait = new AnimationTaskBrain(world, entity, ObserveFinished(AnimationObservation.Wait));
        Assert.Equal(LayerStatus.Success, wait.Frame());
    }

    [Fact]
    public void ObservingAFrameWaitsForItOrFailsAtOnce()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        Entity entity = world.Spawn();
        AssetRef<SpriteAnimationClipAsset> clip = Clip(world, frames: 4);
        Animator(entity, clip);

        Assert.Equal(
            LayerStatus.Failure,
            new AnimationTaskBrain(world, entity, ObserveFrame(3, AnimationObservation.Check)).Frame()
        );

        var wait = new AnimationTaskBrain(world, entity, ObserveFrame(3));
        Assert.Equal(LayerStatus.Running, wait.Frame());
        Assert.Equal(LayerStatus.Success, wait.RunToEnd());
    }

    [Fact]
    public void AnEntityWithNoAnimatorFailsEveryTask()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        Entity entity = world.Spawn();
        AssetRef<SpriteAnimationClipAsset> clip = Clip(world);

        foreach (BtNode node in new[] { PlaySprite(clip), ObserveFinished(), ObserveFrame(0) })
        {
            var brain = new AnimationTaskBrain(world, entity, node);
            Assert.Equal(LayerStatus.Failure, brain.Frame());
            Assert.Equal(AnimationTaskFailureKind.MissingAnimator, brain.Failure);
        }
    }
}
