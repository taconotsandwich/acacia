using System.Numerics;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Curves;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Clip extrapolation through <see cref="TimelinePlayer"/>: a value track keeps writing its
/// clip's mapped sample in the gap the clip extrapolates into, through the blend coordinator and
/// through direct binder dispatch, and seeking into that gap gives what playing into it gives.
/// </summary>
/// <remarks>
/// The recording binder's <c>Evaluate</c> does nothing, so a value only reaches it when the
/// player posted the sample to <see cref="TimelineBlendCoordinator"/>. Playback advances in
/// <see cref="Step"/> ticks and flushes after each, as a frame would.
/// </remarks>
public class TimelinePlayerExtrapolationTests
{
    private const float Tol = 1e-4f;
    private const float Step = 0.25f;

    private static readonly TrackTypeId FloatId = new(90201);
    private static readonly TrackTypeId Vec3Id = new(90202);
    private static readonly TrackTypeId ColorId = new(90203);
    private static readonly TrackTypeId DispatchId = new(90204);

    private sealed class RecordingBinder<T> : ITrackBinder<T>
        where T : struct
    {
        public T LastApplied;
        public int ApplyCount;

        public void Evaluate(Entity entity, TimelineClip clip, float localTime, float normalizedTime) { }

        public void Apply(Entity entity, T value)
        {
            LastApplied = value;
            ApplyCount++;
        }
    }

    /// <summary>An untyped binder: the player cannot blend it and dispatches the clip directly.</summary>
    private sealed class DispatchRecorder : ITrackBinder
    {
        public TimelineClip? Clip;
        public float LocalTime = float.NaN;
        public float NormalizedTime = float.NaN;

        public void Evaluate(Entity entity, TimelineClip clip, float localTime, float normalizedTime)
        {
            Clip = clip;
            LocalTime = localTime;
            NormalizedTime = normalizedTime;
        }
    }

    [Fact]
    public void PostHold_Vector3Track_KeepsTheLastKeyAfterTheClip()
    {
        var last = new Vector3(1f, 2f, 3f);
        var clip = CurveClip(
            "move",
            1f,
            2f,
            new Curve<Vector3>(
                new[] { new CurveKey<Vector3>(0f, Vector3.Zero), new CurveKey<Vector3>(2f, last) },
                CurveInterpolation.Linear
            )
        );
        clip.PostExtrapolation = ClipExtrapolation.Hold;
        var (player, binder) = Start<RecordingBinder<Vector3>>(Vec3Id, clip);

        PlayTo(player, 4.5f);
        AssertVec3(last, binder.LastApplied);
        int applied = binder.ApplyCount;

        PlayTo(player, 10f);
        AssertVec3(last, binder.LastApplied);
        Assert.True(binder.ApplyCount > applied, "the held value is written every frame");
    }

    /// <summary>The clip covers [1, 3) and reads 10 x its local time, so it repeats every 2 s.</summary>
    [Theory]
    [InlineData(ClipExtrapolation.Loop, 3f, 0f)]
    [InlineData(ClipExtrapolation.Loop, 3.5f, 5f)]
    [InlineData(ClipExtrapolation.Loop, 4.75f, 17.5f)]
    [InlineData(ClipExtrapolation.Loop, 5.5f, 5f)]
    [InlineData(ClipExtrapolation.Loop, 9.5f, 5f)]
    [InlineData(ClipExtrapolation.PingPong, 3f, 20f)]
    [InlineData(ClipExtrapolation.PingPong, 3.5f, 15f)]
    [InlineData(ClipExtrapolation.PingPong, 4.75f, 2.5f)]
    [InlineData(ClipExtrapolation.PingPong, 5.5f, 5f)]
    [InlineData(ClipExtrapolation.PingPong, 7.5f, 15f)]
    public void PostLoopAndPingPong_FloatTrack_RepeatTheClip(ClipExtrapolation mode, float time, float expected)
    {
        var (player, binder) = Start<RecordingBinder<float>>(
            FloatId,
            FloatClip("ramp", 1f, ClipExtrapolation.None, mode)
        );

        PlayTo(player, time);

        Assert.Equal(expected, binder.LastApplied, Tol);
    }

    [Fact]
    public void None_LeavesThePropertyUnwrittenOutsideTheClip()
    {
        var (player, binder) = Start<RecordingBinder<float>>(
            FloatId,
            FloatClip("ramp", 1f, ClipExtrapolation.None, ClipExtrapolation.None)
        );

        PlayTo(player, 0.75f);
        Assert.Equal(0, binder.ApplyCount);

        PlayTo(player, 2.75f);
        int applied = binder.ApplyCount;
        Assert.Equal(17.5f, binder.LastApplied, Tol);

        PlayTo(player, 6f);
        Assert.Equal(applied, binder.ApplyCount);
        Assert.Equal(17.5f, binder.LastApplied, Tol);
    }

    [Fact]
    public void GapWithoutPost_IsFilledByTheNextClipsPre()
    {
        var (player, binder) = Start<RecordingBinder<float>>(
            FloatId,
            FloatClip("first", 0f, ClipExtrapolation.None, ClipExtrapolation.None),
            FloatClip("second", 4f, ClipExtrapolation.Hold, ClipExtrapolation.None)
        );

        PlayTo(player, 1.5f);
        Assert.Equal(15f, binder.LastApplied, Tol);

        // Between the clips 'second' holds its first key; after it nothing is written.
        PlayTo(player, 3f);
        Assert.Equal(0f, binder.LastApplied, Tol);
        PlayTo(player, 5f);
        Assert.Equal(10f, binder.LastApplied, Tol);
        PlayTo(player, 6f);
        int applied = binder.ApplyCount;
        PlayTo(player, 7f);
        Assert.Equal(applied, binder.ApplyCount);
    }

    [Fact]
    public void PostLoop_ColorTrack_BlendsThroughTheCoordinatorAtFullClipWeight()
    {
        TimelineBlendCoordinator.ResetForTests();
        TimelineRegistry.Reset();
        TimelineRegistry.Register<RecordingBinder<Color>>(ColorId);

        // At t = 5 the looping clip is two periods past its start and samples its first key.
        var looping = CurveClip(
            "tint",
            1f,
            2f,
            new Curve<Color>(
                new[] { new CurveKey<Color>(0f, Color.Red), new CurveKey<Color>(2f, Color.Green) },
                CurveInterpolation.Linear
            )
        );
        looping.PostExtrapolation = ClipExtrapolation.Loop;
        var steady = CurveClip(
            "steady",
            0f,
            10f,
            new Curve<Color>(new[] { new CurveKey<Color>(0f, Color.Blue) }, CurveInterpolation.Linear)
        );
        var playerA = NewPlayer(ColorId, 0.7f, looping);
        var playerB = NewPlayer(ColorId, 0.3f, steady);

        playerA.Tick(5f);
        playerB.Tick(5f);
        ((ILateUpdate)playerA).LateUpdate();

        // Red at weight 0.7 and blue at 0.3 in linear light, as TimelineContinuousBlendTests
        // pins for two in-range clips.
        var first = (RecordingBinder<Color>)playerA.Binders[0]!;
        Assert.Equal(1, first.ApplyCount);
        AssertColor(new Color(0.854306f, 0f, 0.583831f, 1f), first.LastApplied);
    }

    [Fact]
    public void PostLoop_ColorTrack_RepeatsTheInRangeColor()
    {
        var curve = new Curve<Color>(
            new[] { new CurveKey<Color>(0f, Color.Red), new CurveKey<Color>(2f, Color.Green) },
            CurveInterpolation.Linear
        );
        var clip = CurveClip("tint", 1f, 2f, curve);
        clip.PostExtrapolation = ClipExtrapolation.Loop;
        var (player, binder) = Start<RecordingBinder<Color>>(ColorId, clip);

        PlayTo(player, 1.5f);
        AssertColor(curve.Sample(0.5f), binder.LastApplied);
        PlayTo(player, 3.5f);
        AssertColor(curve.Sample(0.5f), binder.LastApplied);
        PlayTo(player, 7.5f);
        AssertColor(curve.Sample(0.5f), binder.LastApplied);
    }

    /// <summary>
    /// Both sides extrapolate with <paramref name="mode"/>; rows before the clip, in the gap after
    /// it and at the timeline end, where once-mode playback stops.
    /// </summary>
    [Theory]
    [InlineData(ClipExtrapolation.Hold, 0.5f, 0f)]
    [InlineData(ClipExtrapolation.Hold, 6f, 20f)]
    [InlineData(ClipExtrapolation.Hold, 10f, 20f)]
    [InlineData(ClipExtrapolation.Loop, 0.5f, 15f)]
    [InlineData(ClipExtrapolation.Loop, 7.5f, 5f)]
    [InlineData(ClipExtrapolation.Loop, 10f, 10f)]
    [InlineData(ClipExtrapolation.PingPong, 0.5f, 5f)]
    [InlineData(ClipExtrapolation.PingPong, 7.5f, 15f)]
    [InlineData(ClipExtrapolation.PingPong, 10f, 10f)]
    public void SeekIntoAnExtrapolatedGap_EqualsPlayingIntoIt(ClipExtrapolation mode, float time, float expected)
    {
        var (played, playedBinder) = Start<RecordingBinder<float>>(FloatId, FloatClip("ramp", 1f, mode, mode));
        PlayTo(played, time);

        var (seeked, seekedBinder) = Start<RecordingBinder<float>>(FloatId, FloatClip("ramp", 1f, mode, mode));
        seeked.Seek(time);
        seeked.Tick(0f);
        ((ILateUpdate)seeked).LateUpdate();

        Assert.Equal(expected, playedBinder.LastApplied, Tol);
        Assert.Equal(expected, seekedBinder.LastApplied, Tol);
    }

    [Fact]
    public void DirectDispatch_ReceivesTheMappedLocalAndNormalizedTime()
    {
        // Speed 2 gives the clip a local length of 4. At t = 4 the ping-pong has run u = 6:
        // forward to 4, then back down to 2.
        var clip = FloatClip("ramp", 1f, ClipExtrapolation.Hold, ClipExtrapolation.PingPong);
        clip.SpeedMultiplier = 2f;
        var (player, binder) = Start<DispatchRecorder>(DispatchId, clip);

        PlayTo(player, 0.5f);
        Assert.Same(clip, binder.Clip);
        Assert.Equal(0f, binder.LocalTime, Tol);
        Assert.Equal(0f, binder.NormalizedTime, Tol);

        PlayTo(player, 4f);
        Assert.Equal(2f, binder.LocalTime, Tol);
        Assert.Equal(0.5f, binder.NormalizedTime, Tol);
    }

    // ---------------------------------------------------------------------
    // Helpers
    // ---------------------------------------------------------------------

    /// <summary>A 2 s clip from <paramref name="start"/> whose curve reads 10 x its local time.</summary>
    private static TimelineCurveClip<float> FloatClip(
        string id,
        float start,
        ClipExtrapolation pre,
        ClipExtrapolation post
    )
    {
        var clip = CurveClip(
            id,
            start,
            2f,
            new Curve<float>(
                new[] { new CurveKey<float>(0f, 0f), new CurveKey<float>(2f, 20f) },
                CurveInterpolation.Linear
            )
        );
        clip.PreExtrapolation = pre;
        clip.PostExtrapolation = post;
        return clip;
    }

    /// <summary>
    /// Reset the coordinator and registry, register <typeparamref name="TBinder"/> for
    /// <paramref name="id"/>, and play a timeline of <paramref name="clips"/> on one track.
    /// </summary>
    private static (TimelinePlayer Player, TBinder Binder) Start<TBinder>(TrackTypeId id, params TimelineClip[] clips)
        where TBinder : class, ITrackBinder, new()
    {
        TimelineBlendCoordinator.ResetForTests();
        TimelineRegistry.Reset();
        TimelineRegistry.Register<TBinder>(id);
        var player = NewPlayer(id, 1f, clips);
        return (player, (TBinder)player.Binders[0]!);
    }

    /// <summary>A playing player on a 10 s timeline holding <paramref name="clips"/> on one track.</summary>
    private static TimelinePlayer NewPlayer(TrackTypeId id, float weight, params TimelineClip[] clips)
    {
        var track = Track("Value", id);
        foreach (var clip in clips)
            track.AddClip(clip);
        var player = TimelineTestPlayers.Create(weight: weight);
        player.SetTimeline(Asset(10f, new[] { track }), RootBindings());
        player.Play();
        return player;
    }

    /// <summary>Tick to <paramref name="time"/> in <see cref="Step"/> ticks, flushing after each.</summary>
    private static void PlayTo(TimelinePlayer player, float time)
    {
        while (player.CurrentTime < time && player.State == PlaybackState.Playing)
        {
            player.Tick(Step);
            ((ILateUpdate)player).LateUpdate();
        }
        Assert.Equal(time, player.CurrentTime);
    }

    private static void AssertVec3(Vector3 expected, Vector3 actual)
    {
        Assert.Equal(expected.X, actual.X, Tol);
        Assert.Equal(expected.Y, actual.Y, Tol);
        Assert.Equal(expected.Z, actual.Z, Tol);
    }

    private static void AssertColor(Color expected, Color actual)
    {
        Assert.Equal(expected.R, actual.R, Tol);
        Assert.Equal(expected.G, actual.G, Tol);
        Assert.Equal(expected.B, actual.B, Tol);
        Assert.Equal(expected.A, actual.A, Tol);
    }
}
