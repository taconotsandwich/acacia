using System.Numerics;
using Acacia.Engine.Animation;
using Acacia.Engine.Animation3D;
using Acacia.Engine.Curves;
using Xunit;
using static Acacia.Engine.Animation3D.AnimationFade;

namespace Acacia.Engine.Tests;

public class AnimationPlaybackTests
{
    private static Animator3D Animator => new(new EntityRef(new Entity { Bits = 0x0000000100000001UL }));

    [Fact]
    public void EnumValuesMatchTheNativeContract()
    {
        Assert.Equal(
            new byte[] { 0, 1, 2, 3, 4, 5, 6 },
            new[]
            {
                PlaybackResult.Unknown,
                PlaybackResult.Active,
                PlaybackResult.Completed,
                PlaybackResult.Interrupted,
                PlaybackResult.Cancelled,
                PlaybackResult.TargetLost,
                PlaybackResult.Rejected,
            }.Select(value => (byte)value)
        );
        Assert.Equal(
            new byte[] { 0, 1, 2 },
            new[] { PlaybackContribution.None, PlaybackContribution.Active, PlaybackContribution.Outgoing }.Select(
                value => (byte)value
            )
        );
        Assert.Equal(
            new byte[] { 0, 1 },
            new[] { PlaybackStop.BlendOut, PlaybackStop.Immediate }.Select(value => (byte)value)
        );
        Assert.Equal(
            new byte[] { 0, 1, 2 },
            new[] { SlotReplacement.Reject, SlotReplacement.BlendOut, SlotReplacement.Cut }.Select(value => (byte)value)
        );
    }

    [Fact]
    public void LoopMode_Discriminants()
    {
        Assert.Equal(LoopMode.Once, default(LoopMode));
        Assert.Equal(0, (byte)LoopMode.Once);
        Assert.Equal(1, (byte)LoopMode.Loop);
        Assert.Equal(2, (byte)LoopMode.PingPong);
    }

    [Fact]
    public void HandlesCompareByPlayback()
    {
        Assert.False(default(PlaybackHandle).IsValid);
        Assert.True(new PlaybackHandle(7).IsValid);
        Assert.Equal(new PlaybackHandle(7), new PlaybackHandle(7));
        Assert.NotEqual(new PlaybackHandle(7), new PlaybackHandle(8));
    }

    [Fact]
    public void APlaybackThatNeverStartedReadsUnknownAndIgnoresCleanup()
    {
        var playback = default(AnimationPlayback);

        Assert.Equal(PlaybackStatus.Unknown, playback.Status);
        Assert.Equal(PlaybackResult.Unknown, playback.Result);
        Assert.Equal(PlaybackContribution.None, playback.Contribution);
        playback.Stop();
        playback.Release();
    }

    [Fact]
    public void AnInvalidHandleReadsUnknownWithoutCrossingToNative()
    {
        Assert.Equal(PlaybackStatus.Unknown, Animator.QueryPlayback(default));
    }

    [Fact]
    public void InvalidInputsFailBeforeNativeDispatch()
    {
        var animator = Animator;
        var owner = new PlaybackOwner(3);
        var handle = new PlaybackHandle(1);
        var speed = new AnimationFloat(new AnimationParameterId(1), "speed");
        var armed = new AnimationBool(new AnimationParameterId(2), "armed");
        var combo = new AnimationInt(new AnimationParameterId(3), "combo");
        var aim = new AnimationVector3(new AnimationParameterId(4), "aim");

        Assert.Throws<ArgumentNullException>(() => animator.PlayMontage(null!, SlotReplacement.Reject));
        Assert.Throws<ArgumentNullException>(() => animator.PlayMontage(null!));
        Assert.Throws<ArgumentException>(() => animator.StopPlayback(default));
        Assert.Throws<ArgumentOutOfRangeException>(() => animator.StopPlayback(handle, (PlaybackStop)9));
        Assert.Throws<ArgumentException>(() => animator.ReleasePlayback(default));
        Assert.Throws<ArgumentException>(() => animator.ReleaseOwner(PlaybackOwner.None));
        Assert.Throws<ArgumentException>(() => animator.JumpToMontageSection(default, MontageSection.From("Intro")));
        Assert.Throws<ArgumentException>(() => animator.Set(PlaybackOwner.None, speed, 1f));
        Assert.Throws<ArgumentException>(() => animator.Set(PlaybackOwner.None, armed, true));
        Assert.Throws<ArgumentException>(() => animator.Set(PlaybackOwner.None, combo, 1));
        Assert.Throws<ArgumentException>(() => animator.Set(PlaybackOwner.None, aim, Vector3.One));
        Assert.Throws<ArgumentException>(() => animator.Set(owner, default(AnimationFloat), 1f));
        Assert.Throws<ArgumentOutOfRangeException>(() => animator.Set(owner, speed, float.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() => animator.Set(owner, aim, new Vector3(float.NaN, 0f, 0f)));
    }

    [Fact]
    public void StatePlayEnumValuesMatchTheNativeContract()
    {
        Assert.Equal(
            new uint[] { 0, 4, 5, 6 },
            new[] { Ease.Linear, Ease.InQuad, Ease.OutQuad, Ease.InOutQuad }.Select(value => value.Wire.Tag)
        );
        Assert.Equal(
            new byte[] { 0, 1 },
            new[] { AnimationRestart.Restart, AnimationRestart.Continue }.Select(value => (byte)value)
        );
        Assert.Equal(
            new byte[] { 0, 1 },
            new[] { AnimationSync.None, AnimationSync.NormalizedTime }.Select(value => (byte)value)
        );
        Assert.Equal(
            new byte[] { 0, 1 },
            new[] { AnimationSeekEvents.Silent, AnimationSeekEvents.ResolveRanges }.Select(value => (byte)value)
        );
    }

    [Fact]
    public void AddStateNamesItsChannelAndIndexInAuthoringOrder()
    {
        var clip = AssetRef<AnimationClipAsset>.From(AssetId.FromStableName("clip:idle"));
        var graph = AnimationGraph.Create(
            "Played",
            AssetRef<SkeletonAsset>.From(AssetId.FromStableName("skeleton:hero"))
        );
        var pose = graph.Clip(clip);
        var builder = graph.PlaybackChannel();

        var idle = builder.AddState("Idle", pose);
        var jump = builder.AddState("Jump", pose, "Airborne");
        builder.State("Fall", pose);
        var land = builder.AddState("Land", pose);
        graph.Output(builder.Build());
        var channel = Assert.IsType<AnimationPlaybackChannelNodeDescriptor>(
            graph.Build().Nodes.Single(node => node.Kind == AnimationNodeKind.PlaybackChannel)
        );

        Assert.Equal(channel.Id, idle.Channel);
        Assert.Equal(channel.Id, land.Channel);
        Assert.Equal(new ushort[] { 0, 1, 3 }, new[] { idle.Index, jump.Index, land.Index });
        Assert.Equal(new[] { "Idle", "Jump", "Fall", "Land" }, channel.States.Select(state => state.Name));
        Assert.Equal("Jump", jump.Name);
    }

    [Fact]
    public void AChannelBuiltWithoutAddStateKeepsItsNodeIds()
    {
        AnimationGraphDescriptor Build(bool addState)
        {
            var clip = AssetRef<AnimationClipAsset>.From(AssetId.FromStableName("clip:idle"));
            var graph = AnimationGraph.Create(
                "Ids",
                AssetRef<SkeletonAsset>.From(AssetId.FromStableName("skeleton:hero"))
            );
            var pose = graph.Clip(clip);
            var builder = graph.PlaybackChannel();
            if (addState)
                builder.AddState("Idle", pose);
            else
                builder.State("Idle", pose);
            graph.Output(builder.Build());
            return graph.Build();
        }

        Assert.Equal(
            Build(addState: false).Nodes.Select(node => node.Id),
            Build(addState: true).Nodes.Select(node => node.Id)
        );
    }

    [Fact]
    public void AnEmptyPlaybackHasNothingToFollow()
    {
        var state = new AnimationState(new AnimationNodeId(3), 0, "Fall");
        Assert.Equal(default, default(AnimationPlayback).Then(state, Fade(0.15f)));
    }

    [Fact]
    public void InvalidStatePlayInputsFailBeforeNativeDispatch()
    {
        var animator = Animator;
        var empty = default(AnimationState);
        var state = new AnimationState(new AnimationNodeId(3), 0, "Jump");

        // The two calls a state-driven jump makes, with a state nobody built.
        Assert.Throws<ArgumentException>(() => animator.PlayState(empty, Fade(0.1f)).Then(empty, Fade(0.15f)));
        Assert.Throws<ArgumentOutOfRangeException>(() => animator.PlayState(state, Fade(-1f)));
        Assert.Throws<ArgumentOutOfRangeException>(() => animator.PlayState(state, Fade(float.NaN)));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            animator.PlayState(state, new AnimationFade(0f, new Ease(new FfiEase { Tag = 200 })))
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => animator.PlayState(state, restart: (AnimationRestart)9));
        Assert.Throws<ArgumentOutOfRangeException>(() => animator.PlayState(state, sync: (AnimationSync)9));
        Assert.Throws<ArgumentException>(() => animator.SeekState(empty, 0.5f));
        Assert.Throws<ArgumentOutOfRangeException>(() => animator.SeekState(state, float.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() => animator.SeekState(state, 0.5f, (AnimationSeekEvents)9));
    }
}
