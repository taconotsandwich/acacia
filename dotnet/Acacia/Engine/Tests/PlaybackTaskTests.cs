#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Animation2D;
using Acacia.Engine.Behavior;
using Acacia.Engine.Input;
using Xunit;
using static Acacia.Engine.Behavior.Bt;
using static Acacia.Engine.Tests.AnimationTaskNodes;

namespace Acacia.Engine.Tests;

/// <summary>What tasks share through keys and targets, whatever kind of playback they hold.</summary>
public class PlaybackTaskTests
{
    private const uint Key = 1;
    private const AnimationTaskCompletion Started = AnimationTaskCompletion.WhenStarted;

    private static readonly AnimatorTarget Other = new(5);

    private static bool NativeIsAvailable =>
        NativeFfiFixture.IsAvailable(
            "playback key tasks",
            ["acacia_animator2d_play_owned", .. AnimationNativeWorld.Exports]
        );

    private static AssetRef<SpriteAnimationClipAsset> Clip(AnimationNativeWorld world, uint frames = 8) =>
        world.SpriteClip(frames, AnimationTaskBrain.FrameSeconds);

    private static Animator2D Animator(EntityRef entity, AssetRef<SpriteAnimationClipAsset> clip)
    {
        var animator = new Animator2D(entity);
        animator.Play(clip);
        return animator;
    }

    [Fact]
    public void AWaitEndsWhenAStartedPlaybackCompletes()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        EntityRef entity = world.Spawn();
        AssetRef<SpriteAnimationClipAsset> clip = Clip(world, frames: 2);
        Animator(entity, clip);
        var brain = new AnimationTaskBrain(world, entity, Sequence(PlaySprite(clip, Key, Started), Wait(Key)));

        Assert.Equal(LayerStatus.Running, brain.Frame());
        TaskPlayback held = brain.Held(Key);
        Assert.Equal(LayerStatus.Running, brain.Frame());
        Assert.Equal(LayerStatus.Success, brain.Frame());

        Assert.Equal(PlaybackResult.Completed, brain.LastResult(Key));
        Assert.Equal(PlaybackResult.Unknown, held.Result);
    }

    [Theory]
    [InlineData(PlaybackWaitCondition.Completed, LayerStatus.Failure)]
    [InlineData(PlaybackWaitCondition.Ended, LayerStatus.Success)]
    public void AWaitReadsACutPlaybackByItsCondition(PlaybackWaitCondition until, LayerStatus expected)
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        EntityRef entity = world.Spawn();
        AssetRef<SpriteAnimationClipAsset> clip = Clip(world);
        Animator(entity, clip);
        var brain = new AnimationTaskBrain(
            world,
            entity,
            Sequence(PlaySprite(clip, Key, Started), Stop(Key), Wait(Key, until))
        );

        Assert.Equal(expected, brain.Frame());

        Assert.Equal(PlaybackResult.Cancelled, brain.LastResult(Key));
        Assert.Equal(expected == LayerStatus.Failure ? AnimationTaskFailureKind.PlaybackEnded : null, brain.Failure);
    }

    [Fact]
    public void AWaitOnAnEmptyKeyFailsAndAStopSucceeds()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        EntityRef entity = world.Spawn();

        var wait = new AnimationTaskBrain(world, entity, Wait(Key));
        Assert.Equal(LayerStatus.Failure, wait.Frame());
        Assert.Equal(AnimationTaskFailureKind.NoPlayback, wait.Failure);

        var stop = new AnimationTaskBrain(world, entity, Stop(Key));
        Assert.Equal(LayerStatus.Success, stop.Frame());
        Assert.Null(stop.Failure);
    }

    [Fact]
    public void AWaitOrStopWithNoKeyIsAnExplicitFailure()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        EntityRef entity = world.Spawn();

        foreach (BtNode node in new[] { Wait(0), Stop(0) })
        {
            var brain = new AnimationTaskBrain(world, entity, node);
            Assert.Equal(LayerStatus.Failure, brain.Frame());
            Assert.Equal(AnimationTaskFailureKind.InvalidConfiguration, brain.Failure);
        }
    }

    [Fact]
    public void AStopEndsAStartedPlaybackAndReleasesIt()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        EntityRef entity = world.Spawn();
        AssetRef<SpriteAnimationClipAsset> clip = Clip(world);
        Animator2D animator = Animator(entity, clip);
        var brain = new AnimationTaskBrain(
            world,
            entity,
            Sequence(PlaySprite(clip, Key, Started), ObserveFrame(1), Stop(Key))
        );

        brain.Frame();
        TaskPlayback held = brain.Held(Key);
        Assert.Equal(LayerStatus.Success, brain.Frame());

        Assert.Equal(PlaybackResult.Unknown, held.Result);
        Assert.Equal(PlaybackResult.Cancelled, brain.LastResult(Key));
        int frame = animator.CurrentFrame;
        world.Step(AnimationTaskBrain.FrameSeconds);
        Assert.Equal(frame, animator.CurrentFrame);
    }

    [Fact]
    public void APlayOnAKeyARunningTaskHoldsFails()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        EntityRef entity = world.Spawn();
        AssetRef<SpriteAnimationClipAsset> clip = Clip(world);
        Animator(entity, clip);
        var brain = new AnimationTaskBrain(
            world,
            entity,
            Parallel(ParallelPolicy.RequireAll, PlaySprite(clip, Key), PlaySprite(clip, Key))
        );

        Assert.Equal(LayerStatus.Failure, brain.Frame());

        Assert.Equal(AnimationTaskFailureKind.PlaybackHeldByTask, brain.Failure);
        Assert.Null(brain.Blackboard.Tasks().Keyed(new PlaybackKey(Key)).Current);
    }

    [Fact]
    public void AStopOnAHeldKeyFailsTheHolderWhichReleasesIt()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        EntityRef entity = world.Spawn();
        AssetRef<SpriteAnimationClipAsset> clip = Clip(world);
        Animator(entity, clip);
        var brain = new AnimationTaskBrain(
            world,
            entity,
            Parallel(ParallelPolicy.RequireAll, PlaySprite(clip, Key), Sequence(ObserveFrame(1), Stop(Key)))
        );

        Assert.Equal(LayerStatus.Running, brain.Frame());
        TaskPlayback held = brain.Held(Key);
        Assert.Equal(LayerStatus.Running, brain.Frame());
        Assert.Equal(LayerStatus.Failure, brain.Frame());

        Assert.Equal(AnimationTaskFailureKind.PlaybackEnded, brain.Failure);
        Assert.Equal(PlaybackResult.Unknown, held.Result);
        Assert.Equal(PlaybackResult.Cancelled, brain.LastResult(Key));
    }

    [Fact]
    public void ANewPlayOnAKeyReleasesWhatItHeld()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        EntityRef entity = world.Spawn();
        AssetRef<SpriteAnimationClipAsset> clip = Clip(world);
        Animator(entity, clip);
        var brain = new AnimationTaskBrain(
            world,
            entity,
            Sequence(PlaySprite(clip, Key, Started), ObserveFrame(1), PlaySprite(clip, Key, Started))
        );

        brain.Frame();
        TaskPlayback first = brain.Held(Key);
        Assert.Equal(LayerStatus.Success, brain.Frame());

        Assert.Equal(PlaybackResult.Unknown, first.Result);
        Assert.NotSame(first, brain.Held(Key));
        Assert.Equal(PlaybackResult.Active, brain.LastResult(Key));
    }

    [Fact]
    public void APlaybackThatOutlivesItsTaskIsNotEndedByTheBehaviorStopping()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        EntityRef entity = world.Spawn();
        AssetRef<SpriteAnimationClipAsset> clip = Clip(world);
        Animator(entity, clip);
        var brain = new AnimationTaskBrain(world, entity, Sequence(PlaySprite(clip, Key, Started), ObserveFrame(4)));

        brain.Frame();
        TaskPlayback held = brain.Held(Key);
        brain.Stop();

        Assert.Equal(PlaybackResult.Active, held.Result);
    }

    [Fact]
    public void AnUnboundTargetIsAnExplicitFailure()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        EntityRef entity = world.Spawn();
        AssetRef<SpriteAnimationClipAsset> clip = Clip(world);
        Animator(entity, clip);
        var brain = new AnimationTaskBrain(world, entity, PlaySprite(clip, target: Other.Value));

        Assert.Equal(LayerStatus.Failure, brain.Frame());

        Assert.Equal(AnimationTaskFailureKind.InvalidTarget, brain.Failure);
    }

    [Fact]
    public void ABoundTargetPlaysOnItsEntityAndUnbindingEndsThat()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        EntityRef owner = world.Spawn();
        EntityRef other = world.Spawn();
        AssetRef<SpriteAnimationClipAsset> clip = Clip(world);
        Animator2D otherAnimator = Animator(other, clip);
        SpritePlayback running = otherAnimator.Play(clip, SpriteReplacement.Interrupt);
        var brain = new AnimationTaskBrain(world, owner, PlaySprite(clip, target: Other.Value));
        brain.Blackboard.BindAnimatorTarget(Other, other);

        Assert.Equal(LayerStatus.Running, brain.Frame());
        Assert.Equal(PlaybackResult.Interrupted, running.Result);
        brain.Stop();

        Assert.True(brain.Blackboard.UnbindAnimatorTarget(Other));
        var unbound = new AnimationTaskBrain(world, owner, PlaySprite(clip, target: Other.Value));
        Assert.Equal(LayerStatus.Failure, unbound.Frame());
        Assert.Equal(AnimationTaskFailureKind.InvalidTarget, unbound.Failure);
    }

    [Fact]
    public void TheDefaultTargetCannotBeRebound()
    {
        Assert.Throws<ArgumentException>(() => new Blackboard().BindAnimatorTarget(default, default));
    }

    [Fact]
    public void ADestroyedTargetIsAnExplicitFailure()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        EntityRef owner = world.Spawn();
        EntityRef other = world.Spawn();
        AssetRef<SpriteAnimationClipAsset> clip = Clip(world);
        Animator(other, clip);
        NativeMethods.acacia_entity_destroy(other.Inner);
        var brain = new AnimationTaskBrain(world, owner, PlaySprite(clip, target: Other.Value));
        brain.Blackboard.BindAnimatorTarget(Other, other);

        Assert.Equal(LayerStatus.Failure, brain.Frame());

        Assert.Equal(AnimationTaskFailureKind.InvalidTarget, brain.Failure);
    }

    [Fact]
    public void ATargetDestroyedMidPlayFailsAndExitsCleanly()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        EntityRef owner = world.Spawn();
        EntityRef other = world.Spawn();
        AssetRef<SpriteAnimationClipAsset> clip = Clip(world);
        Animator(other, clip);
        var brain = new AnimationTaskBrain(world, owner, PlaySprite(clip, target: Other.Value));
        brain.Blackboard.BindAnimatorTarget(Other, other);
        Assert.Equal(LayerStatus.Running, brain.Frame());

        NativeMethods.acacia_entity_destroy(other.Inner);

        Assert.Equal(LayerStatus.Failure, brain.Frame());
        Assert.Equal(AnimationTaskFailureKind.PlaybackEnded, brain.Failure);
    }
}
