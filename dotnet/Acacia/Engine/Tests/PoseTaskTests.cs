#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Animation2D;
using Acacia.Engine.Animation3D;
using Acacia.Engine.Behavior;
using Acacia.Engine.Input;
using Xunit;
using static Acacia.Engine.Behavior.Bt;
using static Acacia.Engine.Tests.AnimationTaskNodes;

namespace Acacia.Engine.Tests;

/// <summary>State and montage tasks on a native pose animator running the runtime's own systems.</summary>
public class PoseTaskTests
{
    private const uint Key = 1;
    private const AnimationTaskCompletion Started = AnimationTaskCompletion.WhenStarted;

    private static bool NativeIsAvailable =>
        NativeFfiFixture.IsAvailable(
            "pose tasks",
            ["acacia_animator3d_parameter_kind", .. AnimationNativeWorld.Exports]
        );

    private static PoseRig Rig(AnimationNativeWorld world, EntityRef entity)
    {
        var rig = new PoseRig(world, entity);
        world.Step(AnimationTaskBrain.FrameSeconds);
        return rig;
    }

    private static AssetRef<MontageAsset> Montage(AnimationNativeWorld world, PoseRig rig) =>
        world.Montage(rig.Clip, PoseRig.SlotName, PoseRig.ClipSeconds);

    [Fact]
    public void APlayedStateRunsUntilItsClipEnds()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        EntityRef entity = world.Spawn();
        PoseRig rig = Rig(world, entity);
        Assert.True(rig.Shows("calm"));
        var brain = new AnimationTaskBrain(world, entity, PlayState(rig.Shot, Key));

        Assert.Equal(LayerStatus.Running, brain.Frame());
        Assert.True(rig.Shows("firing"));
        Assert.False(rig.Shows("calm"));

        Assert.Equal(LayerStatus.Success, brain.RunToEnd());

        Assert.Equal(PlaybackResult.Completed, brain.LastResult(Key));
        Assert.Null(brain.Failure);
    }

    [Fact]
    public void AChannelTheGraphDoesNotHaveFailsAtTheNextEvaluation()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        EntityRef entity = world.Spawn();
        Rig(world, entity);
        var brain = new AnimationTaskBrain(
            world,
            entity,
            PlayState(new AnimationState(new AnimationNodeId(uint.MaxValue), 0, "Nope"), Key)
        );

        Assert.Equal(LayerStatus.Running, brain.Frame());
        Assert.Equal(LayerStatus.Failure, brain.Frame());

        Assert.Equal(AnimationTaskFailureKind.PlaybackEnded, brain.Failure);
        Assert.Equal(PlaybackResult.Rejected, brain.LastResult(Key));
    }

    [Fact]
    public void ATagObservationReadsClipsAndNotTheStateItself()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        EntityRef entity = world.Spawn();
        PoseRig rig = Rig(world, entity);
        var brain = new AnimationTaskBrain(
            world,
            entity,
            Sequence(PlayState(rig.Shot, Key, AnimationTaskCompletion.WhenStarted), ObserveTag(PoseRig.StateTag))
        );

        Assert.Equal(LayerStatus.Failure, brain.Frame());

        Assert.False(rig.Shows(PoseRig.StateTag));
        Assert.True(rig.Shows("firing"));
    }

    [Fact]
    public void AStateTheChannelDoesNotHaveFailsAtTheNextEvaluation()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        EntityRef entity = world.Spawn();
        PoseRig rig = Rig(world, entity);
        var brain = new AnimationTaskBrain(
            world,
            entity,
            PlayState(new AnimationState(rig.Shot.Channel, 99, "Nope"), Key)
        );

        Assert.Equal(LayerStatus.Running, brain.Frame());
        Assert.Equal(LayerStatus.Failure, brain.Frame());

        Assert.Equal(AnimationTaskFailureKind.PlaybackEnded, brain.Failure);
        Assert.Equal(PlaybackResult.Rejected, brain.LastResult(Key));
    }

    [Fact]
    public void StoppingTheBehaviorReleasesTheState()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        EntityRef entity = world.Spawn();
        PoseRig rig = Rig(world, entity);
        var brain = new AnimationTaskBrain(world, entity, PlayState(rig.Shot, Key));
        brain.Frame();
        TaskPlayback held = brain.Held(Key);
        Assert.Equal(PlaybackResult.Active, held.Result);

        brain.Stop();

        Assert.Equal(PlaybackResult.Unknown, held.Result);
        Assert.Equal(PlaybackResult.Cancelled, brain.LastResult(Key));
    }

    [Fact]
    public void AQueuedStateFollowsAndTheTaskRunsUntilItEnds()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        EntityRef entity = world.Spawn();
        PoseRig rig = Rig(world, entity);
        var brain = new AnimationTaskBrain(
            world,
            entity,
            Sequence(PlayState(rig.Shot, Key, Started), QueueState(Key, rig.Land))
        );

        Assert.Equal(LayerStatus.Running, brain.Frame());
        Assert.True(rig.Shows("firing"));
        Assert.False(rig.Shows("landing"));

        Assert.Equal(LayerStatus.Running, brain.Frame());
        Assert.True(rig.Shows("landing"));

        Assert.Equal(LayerStatus.Success, brain.RunToEnd());
        Assert.Equal(PlaybackResult.Completed, brain.LastResult(Key));
    }

    [Fact]
    public void OneReleaseEndsAStateAndItsFollowOn()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        EntityRef entity = world.Spawn();
        PoseRig rig = Rig(world, entity);
        var brain = new AnimationTaskBrain(
            world,
            entity,
            Sequence(
                PlayState(rig.Shot, Key, Started),
                ObserveTag("firing", AnimationObservation.Wait),
                QueueState(Key, rig.Land)
            )
        );

        brain.Frame();
        TaskPlayback first = brain.Held(Key);
        brain.Frame();
        TaskPlayback follower = brain.Held(Key);
        Assert.NotSame(first, follower);
        Assert.Equal(PlaybackResult.Active, follower.Result);

        brain.Stop();

        Assert.Equal(PlaybackResult.Unknown, first.Result);
        Assert.Equal(PlaybackResult.Unknown, follower.Result);
    }

    [Fact]
    public void QueueingNeedsAKeyHoldingAFinishedPlayOfAPoseState()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        EntityRef entity = world.Spawn();
        PoseRig rig = Rig(world, entity);
        AssetRef<SpriteAnimationClipAsset> clip = world.SpriteClip(8, AnimationTaskBrain.FrameSeconds);
        new Animator2D(entity).Play(clip);

        (BtNode Node, AnimationTaskFailureKind Kind)[] cases =
        [
            (QueueState(0, rig.Land), AnimationTaskFailureKind.InvalidConfiguration),
            (QueueState(Key, rig.Land), AnimationTaskFailureKind.NoPlayback),
            (
                Sequence(PlaySprite(clip, Key, Started), QueueState(Key, rig.Land)),
                AnimationTaskFailureKind.IncompatiblePlayback
            ),
            (
                Parallel(ParallelPolicy.RequireAll, PlayState(rig.Shot, Key), QueueState(Key, rig.Land)),
                AnimationTaskFailureKind.PlaybackHeldByTask
            ),
        ];
        foreach ((BtNode node, AnimationTaskFailureKind kind) in cases)
        {
            var brain = new AnimationTaskBrain(world, entity, node);
            Assert.Equal(LayerStatus.Failure, brain.Frame());
            Assert.Equal(kind, brain.Failure);
            brain.Stop();
        }
    }

    [Fact]
    public void AStartedStateIsWaitedOnAndStoppedThroughItsKey()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        EntityRef entity = world.Spawn();
        PoseRig rig = Rig(world, entity);
        var brain = new AnimationTaskBrain(world, entity, Sequence(PlayState(rig.Shot, Key, Started), Wait(Key)));

        Assert.Equal(LayerStatus.Success, brain.RunToEnd());
        Assert.Equal(PlaybackResult.Completed, brain.LastResult(Key));

        var stopped = new AnimationTaskBrain(
            world,
            entity,
            Sequence(PlayState(rig.Land, Key, Started), Stop(Key, PlaybackStop.Immediate))
        );
        Assert.Equal(LayerStatus.Success, stopped.Frame());
        Assert.Equal(PlaybackResult.Cancelled, stopped.LastResult(Key));
    }

    [Fact]
    public void APlayedMontageHoldsItsSlotUntilItEnds()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        EntityRef entity = world.Spawn();
        PoseRig rig = Rig(world, entity);
        var brain = new AnimationTaskBrain(world, entity, PlayMontage(Montage(world, rig), Key));

        Assert.Equal(LayerStatus.Running, brain.RunUntil(() => rig.SlotHeld));
        Assert.True(rig.SlotHeld);

        Assert.Equal(LayerStatus.Success, brain.RunToEnd());

        Assert.Equal(PlaybackResult.Completed, brain.LastResult(Key));
        Assert.False(rig.SlotHeld);
    }

    [Fact]
    public void StoppingTheBehaviorTakesTheMontageOutOfItsSlot()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        EntityRef entity = world.Spawn();
        PoseRig rig = Rig(world, entity);
        var brain = new AnimationTaskBrain(
            world,
            entity,
            PlayMontage(Montage(world, rig), Key, onExit: PlaybackStop.Immediate)
        );
        brain.RunUntil(() => rig.SlotHeld);
        TaskPlayback held = brain.Held(Key);
        Assert.True(rig.SlotHeld);

        brain.Stop();

        Assert.False(rig.SlotHeld);
        Assert.Equal(PlaybackResult.Unknown, held.Result);
        Assert.Equal(PlaybackResult.Cancelled, brain.LastResult(Key));
    }

    [Fact]
    public void AMontageThatWillNotLoadFailsAsMissing()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        EntityRef entity = world.Spawn();
        Rig(world, entity);
        var brain = new AnimationTaskBrain(world, entity, PlayMontage(world.Unloadable<MontageAsset>(), Key));

        Assert.Equal(LayerStatus.Failure, brain.RunToEnd());

        Assert.Equal(AnimationTaskFailureKind.MissingAsset, brain.Failure);
    }

    [Fact]
    public void ObservingATagWaitsForItOrFailsAtOnce()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        EntityRef entity = world.Spawn();
        PoseRig rig = Rig(world, entity);

        Assert.Equal(LayerStatus.Success, new AnimationTaskBrain(world, entity, ObserveTag("calm")).Frame());
        Assert.Equal(LayerStatus.Failure, new AnimationTaskBrain(world, entity, ObserveTag("firing")).Frame());

        var wait = new AnimationTaskBrain(world, entity, ObserveTag("firing", AnimationObservation.Wait));
        Assert.Equal(LayerStatus.Running, wait.Frame());
        rig.Animator.PlayState(rig.Shot);
        world.Step(AnimationTaskBrain.FrameSeconds);
        Assert.Equal(LayerStatus.Success, wait.Frame());
    }

    [Fact]
    public void ObservingASlotWaitsForAMontageOrFailsAtOnce()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        EntityRef entity = world.Spawn();
        PoseRig rig = Rig(world, entity);
        AssetRef<MontageAsset> montage = Montage(world, rig);

        Assert.Equal(LayerStatus.Failure, new AnimationTaskBrain(world, entity, ObserveSlot(PoseRig.SlotName)).Frame());

        var brain = new AnimationTaskBrain(
            world,
            entity,
            Parallel(
                ParallelPolicy.RequireOne,
                PlayMontage(montage, Key),
                ObserveSlot(PoseRig.SlotName, AnimationObservation.Wait)
            )
        );
        Assert.Equal(LayerStatus.Success, brain.RunToEnd());
        Assert.Null(brain.Failure);
    }

    [Fact]
    public void AnEntityWithNoAnimatorFailsEveryTask()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        EntityRef entity = world.Spawn();
        EntityRef plain = world.Spawn();
        PoseRig rig = Rig(world, entity);

        foreach (
            BtNode node in new[]
            {
                PlayState(rig.Shot),
                PlayMontage(Montage(world, rig)),
                ObserveTag("calm"),
                ObserveSlot(PoseRig.SlotName),
            }
        )
        {
            var brain = new AnimationTaskBrain(world, plain, node);
            Assert.Equal(LayerStatus.Failure, brain.RunToEnd());
            Assert.Equal(AnimationTaskFailureKind.MissingAnimator, brain.Failure);
        }
    }

    [Fact]
    public void AnInvalidFadeIsAnExplicitFailure()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        EntityRef entity = world.Spawn();
        PoseRig rig = Rig(world, entity);
        var brain = new AnimationTaskBrain(
            world,
            entity,
            Task(
                PlayPoseStateTask.Id,
                BehaviorTaskConfig
                    .Empty.With("Channel", BehaviorTaskValue.Identifier(rig.Shot.Channel.Value))
                    .With("State", BehaviorTaskValue.Identifier(rig.Shot.Index))
                    .With("FadeSeconds", BehaviorTaskValue.Float(-1f))
            )
        );

        Assert.Equal(LayerStatus.Failure, brain.Frame());

        Assert.Equal(AnimationTaskFailureKind.InvalidConfiguration, brain.Failure);
    }

    [Fact]
    public void DirectPlayThenAndSeekRoundTripThroughNative()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        EntityRef entity = world.Spawn();
        PoseRig rig = Rig(world, entity);

        AnimationPlayback shot = rig.Animator.PlayState(rig.Shot);
        AnimationPlayback land = shot.Then(rig.Land);
        world.Step(AnimationTaskBrain.FrameSeconds);
        Assert.Equal(PlaybackResult.Active, shot.Result);
        Assert.True(rig.Shows("firing"));

        rig.Animator.SeekState(rig.Shot, 1f);
        world.Step(AnimationTaskBrain.FrameSeconds);
        Assert.Equal(PlaybackResult.Completed, shot.Result);
        Assert.Equal(PlaybackResult.Active, land.Result);
        Assert.True(rig.Shows("landing"));

        land.Stop(PlaybackStop.Immediate);
        world.Step(AnimationTaskBrain.FrameSeconds);
        Assert.Equal(PlaybackResult.Cancelled, land.Result);
    }

    [Fact]
    public void Animator3DClockIsolatesGameRealAndCustomClocksThroughNative()
    {
        Assert.True(NativeIsAvailable);
        using var world = new AnimationNativeWorld();
        PoseRig gameRig = Rig(world, world.Spawn());
        PoseRig realRig = Rig(world, world.Spawn());
        PoseRig customRig = Rig(world, world.Spawn());

        Assert.Equal(Time.GameClock, gameRig.Animator.Clock);
        realRig.Animator.Clock = Time.RealClock;
        customRig.Animator.Clock = "cutscene";
        Assert.Equal(Time.RealClock, realRig.Animator.Clock);
        Assert.Equal("cutscene", customRig.Animator.Clock);

        Time.AddClock("cutscene");
        Time.SetClockScale("cutscene", 2f);
        Time.TimeScale = 0f;

        AnimationPlayback gamePlay = gameRig.Animator.PlayState(gameRig.Shot);
        AnimationPlayback realPlay = realRig.Animator.PlayState(realRig.Shot);
        AnimationPlayback customPlay = customRig.Animator.PlayState(customRig.Shot);

        float halfStep = PoseRig.ClipSeconds * 0.6f;
        world.Step(halfStep);
        Assert.Equal(PlaybackResult.Active, gamePlay.Result);
        Assert.Equal(PlaybackResult.Active, realPlay.Result);
        Assert.Equal(PlaybackResult.Completed, customPlay.Result);

        world.Step(halfStep);
        Assert.Equal(PlaybackResult.Active, gamePlay.Result);
        Assert.Equal(PlaybackResult.Completed, realPlay.Result);
    }
}
